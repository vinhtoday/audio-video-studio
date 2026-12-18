//! Dựng filter_complex và tham số render theo preset: khung chung, chuỗi
//! ghép, preset giữ nguyên gốc, chữ/watermark/visualizer, tên file output.
//! Toàn bộ là hàm thuần (không gọi ffmpeg).


use std::path::PathBuf;

use uuid::Uuid;

use crate::ffmpeg::{
    self,
    build_final_args,
    build_final_args_with_segment,
    build_loop_unit_args,
    build_normalize_args,
    build_concat_args,
    build_xfade_args,
    concat_list_content,
    needs_loop,
    probe,
    validate_xfade,
    AudioSegment,
    FitMode,
};
use crate::naming::OutputNamePlan;
use crate::presets::{Registry, RenderTarget};

use crate::textover::{FrameCtx, TextOverlayOptions};
use crate::visuals;

use super::{
    AudioOptions,
    ChildJob,
    ChildPart,
    ClipInfo,
    JobOptions,
    JobStore,
    PreparedOriginal,
    PresetError,
    Uploads,
    part_out_duration,
    run_final_pass,
    run_step,
};

/// Khung chung cho chuỗi ghép dùng chung mọi preset cố định: cạnh ngắn =
/// cạnh ngắn lớn nhất trong nhóm; cạnh dài = theo tỉ lệ clip đầu, chặn 2.4×.
/// Làm chẵn 2 để yuv420p hợp lệ.
pub(super) fn common_frame(fixed: &[RenderTarget], clips: &[ClipInfo]) -> (u32, u32) {
    let short = fixed
        .iter()
        .filter_map(|t| t.width.zip(t.height))
        .map(|(w, h)| w.min(h))
        .max()
        .unwrap_or(1080);
    // Kích thước HIỂN THỊ của clip đầu (đã áp rotation 90/270 → đảo canh).
    let rotated = matches!(clips[0].rotation.rem_euclid(360), 90 | 270);
    let (cw0, ch0) = (clips[0].width.unwrap_or(1080), clips[0].height.unwrap_or(1920));
    let (cw, ch) = if rotated { (ch0, cw0) } else { (cw0, ch0) };
    let (cw, ch) = (cw as f64, ch as f64);
    let ratio = ch / cw.max(1.0);
    let long = ((short as f64 * ratio).round() as u32)
        .clamp(short, ((short as f64) * 2.4) as u32)
        & !1;
    if ratio >= 1.0 {
        (short, long.max(short))
    } else {
        (long.max(short), short)
    }
}

/// C3: tuỳ chọn của chuỗi ghép dùng chung — bản xuất dùng `default()` nên
/// hành vi không đổi; bản xem thử 10 giây truyền giá trị để chạy nhanh.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ChainOpts {
    /// `Some(L)` → mỗi clip chỉ chuẩn hoá L giây đầu (đủ cho cửa sổ 10 giây,
    /// không phải xử lý cả clip dài). `None` = cả clip.
    pub max_clip_len: Option<f64>,
    /// Đổi `-preset` libx264 của bước chuẩn hoá (bản xem thử: `ultrafast`).
    pub x264_preset: Option<&'static str>,
}

/// Chuỗi ghép dùng chung: chuẩn hoá từng clip ở khung chung → ghép (xfade hoặc
/// concat) MỘT lần → `chain_common.mp4`. Progress gán cho mọi preset cố định.
/// Lỗi trả về là Fatal cho job (mọi preset cố định đều phụ thuộc chuỗi này).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn build_common_chain(
    store: &JobStore,
    job_id: &Uuid,
    clips: &[ClipInfo],
    frame: (u32, u32),
    fps: u32,
    fit_mode: FitMode,
    options: &JobOptions,
    job_dir: &std::path::Path,
    preset_ids: &[String],
    intermediates: &mut Vec<PathBuf>,
    opts: ChainOpts,
) -> Result<PathBuf, PresetError> {
    // --- Chuẩn hoá từng clip ở khung chung ---
    let mut norm_paths: Vec<PathBuf> = Vec::new();
    for (i, clip) in clips.iter().enumerate() {
        let out = job_dir.join(format!("norm_common_{i:03}.mp4"));
        intermediates.push(out.clone());
        let mut args = build_normalize_args(&clip.path, &out, Some(frame.0), Some(frame.1), fps, fit_mode, clip.rotation);
        // Tiến độ theo độ dài thật của file chuẩn hoá (có thể bị chặn bởi max_clip_len).
        let norm_expected = opts.max_clip_len.map_or(clip.duration, |l| l.min(clip.duration));
        if let Some(l) = opts.max_clip_len {
            args = ffmpeg::limit_args_duration(args, l);
        }
        if let Some(p) = opts.x264_preset {
            args = ffmpeg::with_x264_preset(args, p);
        }
        run_step(store, job_id, preset_ids, &format!("chuẩn hoá chung clip {i}"), args,
                 |frac| 2.0 + frac * 18.0, // 2–20%
                 norm_expected,
        )
        .await?;
        norm_paths.push(out);
    }

    // Probe độ dài sau chuẩn hoá (fps làm tròn số frame → lệch nhẹ).
    let mut norm_durations: Vec<f64> = Vec::new();
    for p in &norm_paths {
        match probe(p).await {
            Ok(info) if info.duration > 0.0 => norm_durations.push(info.duration),
            // Huỷ job đúng lúc này: route huỷ đã xoá file vừa chuẩn hoá → không phải lỗi.
            _ if store.was_cancelled(job_id).await => return Err(PresetError::Cancelled),
            _ => return Err(PresetError::Fatal("Không đo được clip sau chuẩn hoá.".into())),
        }
    }

    // --- Ghép chuỗi MỘT lần ---
    let chain_path = job_dir.join("chain_common.mp4");
    intermediates.push(chain_path.clone());
    if options.xfade_duration > 0.0 && norm_paths.len() >= 2 {
        if let Err(msg) = validate_xfade(options.xfade_duration, norm_paths.len(), &norm_durations) {
            return Err(PresetError::Preset(msg));
        }
        let args = build_xfade_args(&norm_paths, &chain_path, &options.xfade_transition, options.xfade_duration, &norm_durations);
        run_step(store, job_id, preset_ids, "ghép xfade chung", args,
                 |frac| 20.0 + frac * 25.0, // 20–45%
                 norm_durations.iter().sum::<f64>() - options.xfade_duration * (norm_paths.len() - 1) as f64,
        )
        .await?;
    } else if norm_paths.len() >= 2 {
        let list_txt = job_dir.join("list_common.txt");
        intermediates.push(list_txt.clone());
        let content = concat_list_content(&norm_paths);
        if let Err(e) = tokio::fs::write(&list_txt, content).await {
            return Err(PresetError::Fatal(format!("Không ghi được list.txt: {e}")));
        }
        let args = build_concat_args(&list_txt, &chain_path);
        run_step(store, job_id, preset_ids, "ghép concat chung", args,
                 |frac| 20.0 + frac * 25.0,
                 norm_durations.iter().sum::<f64>(),
        )
        .await?;
    } else {
        // 1 clip duy nhất: chính clip chuẩn hoá là chuỗi (cả file này là
        // trung gian — cleanup cuối job xoá).
        return Ok(norm_paths[0].clone());
    }
    Ok(chain_path)
}

/// Pass cuối cho 1 preset cố định từ chuỗi dùng chung: khớp khung đích
/// (chèn ĐẦU filter_complex) + overlay + audio — decode/encode đúng 1 lần.
/// B2: `part = Some` → render một phần của audio (đoạn `[start, end)`, fade
/// ở điểm cắt, tên file `_phanN`, nhãn "Phần i/n" nếu bật).
/// M2: `chain_seek` = pha video nền của phần (giây trong chu kỳ lặp U) khi
/// bật "video nền nối tiếp" — 0 = nền lặp từ đầu (hành vi cũ, phần 1).
#[allow(clippy::too_many_arguments)]
pub(super) async fn render_preset_from_chain(
    store: &JobStore,
    job_id: &Uuid,
    target: &RenderTarget,
    chain: &std::path::Path,
    audio_path: &std::path::Path,
    uploads: &Uploads,
    frame: &FrameCtx,
    _overlay_text_path: &std::path::Path,
    wm_text_path: &std::path::Path,
    audio_duration: f64,
    options: &JobOptions,
    job_dir: &std::path::Path,
    // A2/C2: kế hoạch đặt tên (tên sản phẩm + mẫu {ten}{preset}{ngay}{phan}).
    name_plan: &OutputNamePlan,
    // Job có nhiều preset → tên file kèm hậu tố preset_id.
    multi: bool,
    part: Option<&ChildPart>,
    // B4: pass cuối bắt đầu từ % này (45 = bình thường; 49 khi bước dựng đơn
    // vị lặp crossfade đã chiếm 45–49% của phần này).
    final_base: f64,
    // M2: pha video nền của phần (0 = từ đầu chuỗi).
    chain_seek: f64,
) -> Result<PathBuf, PresetError> {
    let sub = match part {
        Some(p) => format!("preset {} phần {}/{}", target.preset_id, p.index, p.total),
        None => format!("preset {}", target.preset_id),
    };
    let tid = part.map(|p| ChildJob::part_key(&target.preset_id, p.index)).unwrap_or_else(|| target.preset_id.clone());

    // --- Overlay spec theo FrameCtx của preset + filter khớp khung đích ---
    // (tag = khoá job con: các phần render song song không ghi đè file nhau)
    let base = format!("fit_{}", tid.replace(['-', '.'], "_"));
    let out_duration = part_out_duration(part, audio_duration, target.max_duration_sec);
    let mut overlay =
        build_overlay_spec(options, uploads, frame, wm_text_path, job_dir, &base, out_duration, audio_duration, part)
            .await
            .map_err(PresetError::Fatal)?;
    overlay.pre_scale = Some(crate::ffmpeg::build_fit_filter(
        target.width.unwrap_or(1080),
        target.height.unwrap_or(1920),
        options.fit_mode,
        &base,
    ));

    // --- Pass cuối ---
    let out_final = job_dir.join(output_filename(target, name_plan, multi, part));
    let segment = part
        .map(|p| AudioSegment::new(p.start, p.end, p.index == 1, p.index == p.total).with_video_seek(chain_seek));
    // M3: ảnh nền thẻ tiêu đề (nếu thẻ của phần này dùng ảnh).
    let card_image = overlay.part_card.as_ref().and_then(|c| c.image.as_deref()).map(|img| (img, out_duration));
    // C3: pass cuối dùng encoder đã chọn cho job; encoder GPU lỗi → tự thử lại
    // bằng libx264 + ghi cảnh báo vào job (run_final_pass).
    let audio_opts = options.audio();
    run_final_pass(
        store,
        job_id,
        &tid,
        &format!("{sub}: hoàn thiện"),
        audio_opts.video_encoder(),
        final_base,
        out_duration,
        |enc| {
            let ao = AudioOptions { encoder: enc.name().into(), ..audio_opts.clone() };
            final_args(
                chain,
                audio_path,
                &out_final,
                audio_duration,
                target.max_duration_sec,
                &ao,
                &overlay,
                uploads.logo.as_deref(),
                segment,
                card_image,
            )
        },
    )
    .await
    .map(|_| out_final)
}

/// Pipeline riêng cho preset "giữ nguyên gốc": chuẩn hoá fps-only từng clip
/// (kích thước nguồn) → ghép → pass cuối. File trung gian tự dọn khi xong.
/// B2: `prepared` giữ chuỗi đã dựng (dùng chung cho mọi phần của preset —
/// caller truyền `&mut None` cho phần đầu); `part = Some` → pass cuối chỉ cho
/// đoạn đó, dọn chuỗi sau khi phần cuối xong.
/// M2: `chain_seek` = pha video nền của phần khi bật "video nền nối tiếp".
#[allow(clippy::too_many_arguments)]
pub(super) async fn render_preset_original(
    store: &JobStore,
    job_id: &Uuid,
    target: &RenderTarget,
    _clips: &[ClipInfo],
    audio_path: &std::path::Path,
    uploads: &Uploads,
    frame: &FrameCtx,
    _overlay_text_path: &std::path::Path,
    wm_text_path: &std::path::Path,
    audio_duration: f64,
    options: &JobOptions,
    job_dir: &std::path::Path,
    // A2/C2: kế hoạch đặt tên (tên sản phẩm + mẫu {ten}{preset}{ngay}{phan}).
    name_plan: &OutputNamePlan,
    // Job có nhiều preset → tên file kèm hậu tố preset_id.
    multi: bool,
    part: Option<&ChildPart>,
    prepared: &mut PreparedOriginal,
    // M2: pha video nền của phần (0 = từ đầu chuỗi).
    chain_seek: f64,
) -> Result<PathBuf, PresetError> {
    let tid = part.map(|p| ChildJob::part_key(&target.preset_id, p.index)).unwrap_or_else(|| target.preset_id.clone());
    let sub = match part {
        Some(p) => format!("preset {} phần {}/{}", target.preset_id, p.index, p.total),
        None => format!("preset {}", target.preset_id),
    };

    // --- Bước 1–2 (một lần cho cả preset): chuẩn hoá từng clip + ghép chuỗi —
    // đã dựng sẵn ở caller (prepare_original_chain) để biết độ dài chuỗi TRƯỚC
    // khi render phần đầu tiên (M2: tính pha video nền cần U ngay từ phần
    // đầu còn dở, kể cả khi "Tiếp tục" bỏ qua phần đã xong). ---
    let prep = prepared;

    // --- Bước 3: dựng overlay spec (theo FrameCtx của preset này) ---
    let out_duration = part_out_duration(part, audio_duration, target.max_duration_sec);
    let tag = tid.replace(['-', '.'], "_");
    let overlay = build_overlay_spec(
        options,
        uploads,
        frame,
        wm_text_path,
        job_dir,
        &tag,
        out_duration,
        audio_duration,
        part,
    )
    .await
    .map_err(PresetError::Fatal)?;

    // --- Bước 3b (B4 loop mượt): phần này dài hơn chuỗi → phải lặp; crossfade
    //     bật thì dựng đơn vị lặp U từ chuỗi (một lần cho cả preset) và dùng U
    //     cho pass cuối. Chuỗi quá ngắn → ghi chú báo UI, lặp cắt cứng. ---
    let mut final_base = 45.0;
    let mut chain: std::path::PathBuf = prep.chain().to_path_buf();
    if needs_loop(prep.chain_duration, out_duration) {
        match ffmpeg::loop_crossfade_sec(prep.chain_duration, options.loop_crossfade_sec) {
            Some(f) => {
                if prep.loop_unit.is_none() {
                    let unit_path = job_dir.join(format!("loop_unit_{tid}.mp4"));
                    let args = build_loop_unit_args(prep.chain(), &unit_path, prep.chain_duration, f, target.fps);
                    run_step(store, job_id, std::slice::from_ref(&tid), &format!("{sub}: đơn vị lặp crossfade"), args,
                             |frac| 45.0 + frac * 4.0, // 45–49%
                             prep.chain_duration - f,
                    )
                    .await?;
                    prep.loop_unit = Some(unit_path);
                    if f + 0.01 < options.loop_crossfade_sec {
                        store
                            .add_note(
                                job_id,
                                format!(
                                    "Crossfade điểm nối giảm còn {f:.2}s (yêu cầu {:.2}s) vì chuỗi video chỉ dài {:.1}s (cần ≥ 2f + 0.5s).",
                                    options.loop_crossfade_sec, prep.chain_duration
                                ),
                            )
                            .await;
                    }
                }
                chain = prep.loop_unit.clone().expect("đơn vị lặp vừa dựng ở trên");
                final_base = 49.0;
            }
            None => {
                if options.loop_crossfade_sec > 0.0 {
                    store
                        .add_note(
                            job_id,
                            format!(
                                "Crossfade điểm nối đã TẮT: chuỗi video chỉ dài {:.2}s (cần ≥ 1s) — lặp cắt cứng.",
                                prep.chain_duration
                            ),
                        )
                        .await;
                }
            }
        }
    }

    // --- Bước 4: pass cuối ---
    let out_final = job_dir.join(output_filename(target, name_plan, multi, part));
    let segment = part
        .map(|p| AudioSegment::new(p.start, p.end, p.index == 1, p.index == p.total).with_video_seek(chain_seek));
    // M3: ảnh nền thẻ tiêu đề (nếu thẻ của phần này dùng ảnh).
    let card_image = overlay.part_card.as_ref().and_then(|c| c.image.as_deref()).map(|img| (img, out_duration));
    // C3: pass cuối với tự thử lại libx264 khi encoder GPU lỗi (run_final_pass).
    let audio_opts = options.audio();
    let result = run_final_pass(
        store, job_id, &tid, &format!("{sub}: hoàn thiện"), audio_opts.video_encoder(), final_base, out_duration,
        |enc| {
            let ao = AudioOptions { encoder: enc.name().into(), ..audio_opts.clone() };
            final_args(
                &chain,
                audio_path,
                &out_final,
                audio_duration,
                target.max_duration_sec,
                &ao,
                &overlay,
                uploads.logo.as_deref(),
                segment,
                card_image,
            )
        },
    )
    .await
    .map(|_| out_final);

    // Dọn file trung gian của preset này khi phần CUỐI cùng xong (kể cả khi
    // lỗi, tốt nhất là gì còn).
    let is_last = part.map_or(true, |p| p.index == p.total);
    if is_last {
        for p in &prep.norm_paths {
            let _ = tokio::fs::remove_file(p).await;
        }
        let _ = tokio::fs::remove_file(&prep.chain_path).await;
        if let Some(l) = &prep.list_path {
            let _ = tokio::fs::remove_file(l).await;
        }
        if let Some(u) = &prep.loop_unit {
            let _ = tokio::fs::remove_file(u).await;
        }
    }
    result
}

/// M2 (tách khỏi `render_preset_original`): chuẩn hoá + ghép chuỗi của một
/// preset "giữ nguyên gốc" MỘT lần cho cả preset — dựng TRƯỚC khi render
/// phần đầu tiên còn dở để biết độ dài chuỗi (U của chu kỳ lặp) ngay, kể cả
/// khi "Tiếp tục" bỏ qua các phần đã xong (phần đầu dở có thể là phần k ≥ 2).
/// Tiến độ các bước này cộng cho MỌI phần của preset (cùng thanh 0–45%).
#[allow(clippy::too_many_arguments)]
pub(super) async fn prepare_original_chain(
    store: &JobStore,
    job_id: &Uuid,
    target: &RenderTarget,
    clips: &[ClipInfo],
    options: &JobOptions,
    job_dir: &std::path::Path,
    part_keys: &[String],
    sub: &str,
) -> Result<PreparedOriginal, PresetError> {
    let tid = part_keys
        .first()
        .map(|k| k.split_once(".phan").map_or(k.as_str(), |(b, _)| b))
        .unwrap_or(&target.preset_id)
        .to_string();
    let mut norm_paths: Vec<PathBuf> = Vec::new();
    for (i, clip) in clips.iter().enumerate() {
        let out = job_dir.join(format!("norm_{tid}_{i:03}.mp4"));
        let args = build_normalize_args(&clip.path, &out, target.width, target.height, target.fps, options.fit_mode, clip.rotation);
        run_step(store, job_id, part_keys, &format!("{sub}: chuẩn hoá clip {i}"), args,
                 |frac| 5.0 + frac * 15.0, // bước này chiếm 5–20%
                 clip.duration,
        )
        .await?;
        norm_paths.push(out);
    }

    // Probe lại độ dài clip sau chuẩn hoá (fps mới làm tròn số frame → lệch nhẹ).
    let mut norm_durations: Vec<f64> = Vec::new();
    for p in &norm_paths {
        match probe(p).await {
            Ok(info) if info.duration > 0.0 => norm_durations.push(info.duration),
            // Huỷ job đúng lúc này: route huỷ đã xoá file vừa chuẩn hoá → không phải lỗi.
            _ if store.was_cancelled(job_id).await => return Err(PresetError::Cancelled),
            _ => return Err(PresetError::Preset("Không đo được clip sau chuẩn hoá.".into())),
        }
    }

    // --- Ghép chuỗi ---
    let chain_path = job_dir.join(format!("chain_{tid}.mp4"));
    let mut list_path: Option<PathBuf> = None;
    let single_source: Option<PathBuf> = if options.xfade_duration > 0.0 && norm_paths.len() >= 2 {
        if let Err(msg) = validate_xfade(options.xfade_duration, norm_paths.len(), &norm_durations) {
            return Err(PresetError::Preset(msg));
        }
        let args = build_xfade_args(&norm_paths, &chain_path, &options.xfade_transition, options.xfade_duration, &norm_durations);
        run_step(store, job_id, part_keys, &format!("{sub}: ghép xfade"), args,
                 |frac| 20.0 + frac * 25.0, // 20–45%
                 norm_durations.iter().sum::<f64>() - options.xfade_duration * (norm_paths.len() - 1) as f64,
        )
        .await?;
        None
    } else if norm_paths.len() >= 2 {
        let list_txt = job_dir.join(format!("list_{tid}.txt"));
        let content = concat_list_content(&norm_paths);
        if let Err(e) = tokio::fs::write(&list_txt, content).await {
            return Err(PresetError::Fatal(format!("Không ghi được list.txt: {e}")));
        }
        list_path = Some(list_txt.clone());
        let args = build_concat_args(&list_txt, &chain_path);
        run_step(store, job_id, part_keys, &format!("{sub}: ghép concat"), args,
                 |frac| 20.0 + frac * 25.0,
                 norm_durations.iter().sum::<f64>(),
        )
        .await?;
        None
    } else {
        // 1 clip duy nhất: chính nó là chuỗi.
        Some(norm_paths[0].clone())
    };
    let built = PreparedOriginal { norm_paths, chain_path, list_path, single_source, chain_duration: 0.0, loop_unit: None };
    let chain_duration = probe(built.chain()).await.map(|i| i.duration).unwrap_or(0.0);
    Ok(PreparedOriginal { chain_duration, ..built })
}

/// M3: tiêu đề của một phần — theo thứ tự ưu tiên: tiêu đề riêng
/// (`part_title.per_part`) → câu phụ đề đầu của phần (`auto_titles =
/// "first_cue"`) → None (dùng mẫu). Dùng cho thẻ, caption và ảnh bìa.
pub(crate) fn part_title_of(options: &JobOptions, uploads: &Uploads, part: &ChildPart) -> Option<String> {
    options
        .part_title
        .per_part
        .iter()
        .find(|x| x.index == part.index)
        .and_then(|x| x.title.clone())
        .or_else(|| (options.part_title.auto_titles == "first_cue").then(|| first_cue_of_part(uploads, part)).flatten())
        .filter(|s| !s.trim().is_empty())
}

/// 0.10: tiêu đề "đầy đủ" của một phần cho caption `.txt` — LUÔN có giá trị,
/// theo đúng 3 mức ưu tiên:
/// 1. tiêu đề riêng của phần (`part_title.per_part`);
/// 2. tiêu đề tự động — câu phụ đề đầu của phần (`auto_titles = "first_cue"`);
/// 3. chuỗi `part_title.text_template` của thẻ tiêu đề đã thay biến
///    (mặc định `"{ten} — Phần {phan}/{tong_phan}"`) — đúng như chữ sẽ hiện
///    trên thẻ khi không có tiêu đề nào. Mẫu thay xong ra rỗng (mẫu chỉ toàn
///    `{tieu_de_phan}`) → dùng mẫu mặc định để không bao giờ rỗng.
///
/// Dùng cho biến `{tieu_de_phan}` của caption và mọi dòng `{danh_sach_phan}`.
pub(crate) fn part_title_full(options: &JobOptions, uploads: &Uploads, part: &ChildPart) -> String {
    if let Some(t) = part_title_of(options, uploads, part) {
        return t;
    }
    let ten = options
        .output_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| options.watermark.channel_name.trim())
        .trim();
    let ten = if ten.is_empty() { "Radio" } else { ten };
    let filled =
        crate::textover::fill_title_vars(&options.part_title.text_template, ten, part.index, part.total, "", "");
    if filled.trim().is_empty() {
        crate::textover::fill_title_vars("{ten} — Phần {phan}/{tong_phan}", ten, part.index, part.total, "", "")
    } else {
        filled
    }
}

/// M3: danh sách "Phần n/N — tiêu đề" của các phần (mỗi dòng 1 phần, dán vào
/// bình luận ghim được). 0.10: mọi dòng đều có tiêu đề (3 mức ưu tiên của
/// [`part_title_full`]) — không còn dòng trơ "Phần n/N" khi phần đó không có
/// tiêu đề riêng. Không chia phần → chuỗi rỗng.
pub(crate) fn danh_sach_phan(options: &JobOptions, uploads: &Uploads, parts: &[ChildPart]) -> String {
    parts
        .iter()
        .map(|p| {
            let tieu_de = part_title_full(options, uploads, p);
            let n = crate::textover::pad_part(p.index, p.total);
            if tieu_de.is_empty() {
                format!("Phần {n}/{}", p.total)
            } else {
                format!("Phần {n}/{} — {tieu_de}", p.total)
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// M3: tiêu đề đề xuất từ câu phụ đề ĐẦU của phần (SRT/ASR — mốc toàn cục
/// trên audio), cắt ≤ 60 ký tự. Không có phụ đề / không có câu trong phần →
/// None (caller dùng mẫu). Thuần (đọc file ở caller).
fn first_cue_of_part(uploads: &Uploads, part: &ChildPart) -> Option<String> {
    let srt = uploads.subtitle.as_deref()?;
    let text = std::fs::read_to_string(srt).ok()?;
    let cues = crate::cues::cues_from_srt(&text).ok()?;
    cues.iter()
        .find(|c| c.end > part.start && c.start < part.end)
        .map(|c| crate::textover::cue_title(&c.text))
        .filter(|s| !s.is_empty())
}

/// Dựng [`OverlaySpec`] từ options + uploads cho 1 khung `frame`. Mỗi lớp chữ
/// ghi vào file riêng trong `job_dir` (drawtext đọc `textfile=` nên nội dung
/// không bao giờ lọt vào filtergraph); `tag` = id preset để các preset render
/// song song không ghi đè file của nhau. `out_duration` = độ dài thật của file
/// ra sau giới hạn nền tảng — thanh tiến độ chạy 0→100% theo đúng nó.
///
/// `Err` chỉ đến từ việc đọc/ghi file (SRT hỏng, đĩa đầy) — mang tính hệ thống.
///
/// B2: `part = Some` khi render một phần của audio — phụ đề và chữ overlay
/// có mốc thời gian được dời về timeline audio gốc (trừ `start`), câu nằm
/// ngoài phần bị bỏ; nếu bật `split.label_enabled`, thêm lớp chữ "Phần i/n"
/// (dùng lại đúng cơ chế drawtext của chữ overlay: vị trí/cỡ/màu chọn được).
/// `timeline_total` = độ dài toàn bộ audio sau trim/nối — thanh tiến độ phạm
/// vi "overall" (M2) chạy theo mốc này.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn build_overlay_spec(
    options: &JobOptions,
    uploads: &Uploads,
    frame: &FrameCtx,
    wm_text_path: &std::path::Path,
    job_dir: &std::path::Path,
    tag: &str,
    out_duration: f64,
    timeline_total: f64,
    part: Option<&ChildPart>,
) -> Result<crate::textover::OverlaySpec, String> {
    use crate::textover::{
        build_subtitle_filter, build_text_filter, build_watermark_logo,
        build_watermark_text_filter, OverlaySpec, ProgressSpec, TextLayout,
    };
    use crate::subtitle;

    let text_font = options.text.font.resolve(&uploads.fonts);
    let sub_font = options.subtitle.font.resolve(&uploads.fonts);
    let wm_font = options.watermark.font.resolve(&uploads.fonts);

    // Visualizer dùng chính audio của output (`[1:a]`); vùng nó chiếm làm
    // phụ đề/chữ/watermark phải né.
    let viz = visuals::viz_reserves(&options.visuals, frame);
    let (inset_top, inset_bottom, _, _) = frame.insets();
    // Visualizer nằm trên mép vùng an toàn, nên vùng nó chiếm (tính từ mép
    // khung) = phần lùi an toàn + khoảng hở + chiều cao. Phụ đề/chữ/watermark
    // phải né hết phần đó, nếu không sẽ đè lên visualizer ở preset có safe-zone.
    let viz_reserve = crate::textover::Reserves { top: viz.top + inset_top, bottom: viz.bottom + inset_bottom };
    let (viz_graph, viz_overlay) = visuals::build_visualizer(&options.visuals, frame);
    let mut spec = OverlaySpec { viz_graph, viz_overlay, ..Default::default() };
    if options.visuals.progress_bar {
        // M2: phạm vi thanh tiến độ khi chia phần — "part" (mặc định, hành
        // vi cũ: mỗi phần thanh chạy 0→100% theo độ dài phần) hoặc "overall"
        // (thanh chạy theo vị trí trên toàn bộ audio: bắt đầu từ s_k của phần).
        let (bar_dur, bar_off) = match part {
            Some(p) if options.visuals.progress_scope == "overall" => (timeline_total, p.start),
            _ => (out_duration, 0.0),
        };
        spec.progress = Some(
            ProgressSpec::new(frame, bar_dur, &options.visuals.progress_color).with_offset(bar_off),
        );
    }
    // M2: chia phần nối tiếp nền → hiệu ứng theo thời gian chạy theo đồng hồ
    // TOÀN BỘ audio (t + s_k), không chạy lại từ 0 mỗi phần: nhịp đổi góc của
    // watermark di chuyển. Phụ đề đã dời về 0 theo từng phần — giữ nguyên.
    let wm_offset = match (part, options.split.continuous_background) {
        (Some(p), true) => p.start,
        _ => 0.0,
    };

    // 1. Phụ đề (chạy trước để chữ overlay/watermark vẽ ĐÈ lên phụ đề):
    //    SRT → ASS do app sinh, cỡ chữ tính theo px THẬT của khung (PlayRes =
    //    khung). Bản 0.3 giao libass scale theo PlayRes mặc định 384×288 nên
    //    cùng giá trị "28" lúc thành 105px, lúc 187px tuỳ preset.
    if options.subtitle.active() {
        if let Some(srt) = uploads.subtitle.as_deref() {
            let raw = tokio::fs::read_to_string(srt)
                .await
                .map_err(|e| format!("Không đọc được file phụ đề: {e}"))?;
            let style =
                crate::textover::subtitle_style(&options.subtitle, &sub_font, frame, viz_reserve);
            // Mỗi câu tối đa ~2 hàng chữ (rộng ký tự ≈ 0.52 × cỡ chữ); câu dài
            // hơn bị tách theo câu/dấu câu, mỗi mảnh ≤ 7s.
            let per_line = ((frame.width.saturating_sub(style.margin_l + style.margin_r) as f64)
                / (style.fontsize.max(1) as f64 * 0.52))
                .floor()
                .max(8.0) as usize;
            // F3: karaoke theo từ — dựng từ file mốc từ của bước ASR local; chia
            // phần thì cắt theo phần và dời mốc về 0. Không có mốc từ thì đường
            // SRT thường bên dưới tự chạy (đã có ghi chú từ bước ASR).
            let mut karaoke_done = false;
            if options.subtitle.karaoke {
                let words_path = job_dir.join("auto_subtitle_words.json");
                if tokio::fs::try_exists(&words_path).await.unwrap_or(false) {
                    if let Ok(raw) = tokio::fs::read_to_string(&words_path).await {
                        if let Ok(segs) = serde_json::from_str::<Vec<crate::cues::AsrSegment>>(&raw) {
                            let cue_opts = crate::cues::CueOpts {
                                max_chars_per_line: per_line,
                                ..Default::default()
                            };
                            let (word_cues, _) = crate::cues::build_word_cues(&segs, &cue_opts);
                            let word_cues = match part {
                                Some(p) => crate::cues::shift_word_cues(&word_cues, p.start, out_duration),
                                None => word_cues,
                            };
                            if !word_cues.is_empty() {
                                let kopts = crate::cues::KaraokeOpts {
                                    read_color: options.subtitle.karaoke_read_color.clone(),
                                    unread_color: options.subtitle.karaoke_unread_color.clone(),
                                };
                                let ass = crate::cues::karaoke_ass(&word_cues, &kopts, &style);
                                let ass_path = job_dir.join(format!("sub_{tag}.ass"));
                                tokio::fs::write(&ass_path, ass)
                                    .await
                                    .map_err(|e| format!("Không ghi được file phụ đề ASS: {e}"))?;
                                spec.chain.push(build_subtitle_filter(&ass_path, sub_font.fonts_dir.as_deref()));
                                karaoke_done = true;
                            }
                        }
                    }
                }
            }
            if !karaoke_done {
                let cues =
                    subtitle::parse_srt(&raw).map_err(|e| format!("File SRT không hợp lệ: {e}"))?;
                let cues = subtitle::split_long_cues(cues, per_line * 2, 7.0);
                // B2: phụ đề dời về timeline của phần (câu ngoài phần bị bỏ).
                let cues = match part {
                    Some(p) => crate::split::shift_cues(cues, p.start, out_duration),
                    None => cues,
                };
                let ass_path = job_dir.join(format!("sub_{tag}.ass"));
                tokio::fs::write(&ass_path, subtitle::render_ass(&cues, &style))
                    .await
                    .map_err(|e| format!("Không ghi được file phụ đề ASS: {e}"))?;
                spec.chain.push(build_subtitle_filter(&ass_path, sub_font.fonts_dir.as_deref()));
            }
        }
    }

    // 2. Chữ overlay: kịch bản nhiều cảnh → nhiều lớp, mỗi lớp 1 file text.
    // B2: timeline audio gốc = t + start của phần; "hết phần" tính trên đó.
    let offset = part.map_or(0.0, |p| p.start);
    let layout = TextLayout { offset, duration: Some(out_duration + offset), reserve: viz_reserve };
    if options.text.active() {
        for (i, item) in
            crate::textover::text_items(&options.text, &text_font, frame).into_iter().enumerate()
        {
            let path = job_dir.join(format!("text_{tag}_{i:02}.txt"));
            tokio::fs::write(&path, &item.content)
                .await
                .map_err(|e| format!("Không ghi được file chữ overlay: {e}"))?;
            if let Some(f) =
                build_text_filter(&item, &options.text, &path, &text_font, frame, &layout)
            {
                spec.chain.push(f);
            }
        }
    }

    // 3. Watermark chữ.
    if options.watermark.active_text() {
        if let Some(f) = build_watermark_text_filter(
            &options.watermark,
            wm_text_path,
            &wm_font,
            frame,
            viz_reserve,
            wm_offset,
        ) {
            spec.chain.push(f);
        }
    }

    // 3b. B2 — nhãn "Phần i/n": một lớp drawtext dùng lại cơ chế chữ overlay
    // (font chữ overlay, cỡ/màu/vị trí riêng, viền mặc định để đọc được).
    if let Some(p) = part.filter(|_| options.split.label_enabled) {
        let label_opts = TextOverlayOptions {
            enabled: true,
            font: options.text.font.clone(),
            size_px: options.split.label_size_clamped(),
            color: options.split.label_color_safe(),
            position: options.split.label_position,
            ..Default::default()
        };
        let label_item = crate::textover::TextItem {
            content: format!("Phần {}/{}", p.index, p.total),
            start_sec: None,
            end_sec: None,
            position: options.split.label_position,
        };
        let path = job_dir.join(format!("label_{tag}.txt"));
        tokio::fs::write(&path, &label_item.content)
            .await
            .map_err(|e| format!("Không ghi được file nhãn phần: {e}"))?;
        if let Some(f) = build_text_filter(&label_item, &label_opts, &path, &text_font, frame, &layout) {
            spec.chain.push(f);
        }
    }

    // 3c. M3 — thẻ tiêu đề từng phần (≥ 2 phần, bật tuỳ chọn): thẻ đầu ở
    //     `seconds` giây đầu của phần + thẻ kết ở cuối (trừ phần cuối).
    //     Dựng bằng filter trong pass cuối (ảnh nền = input riêng khi kind =
    //     image — index sau logo); chữ dùng đúng bộ kiểu chữ overlay, nằm
    //     TRƯỚC chữ overlay/phụ đề/watermark (compose chèn sau pre_scale)
    //     nên không che watermark.
    if let Some(p) = part.filter(|p| options.part_title.active(p.total)) {
        let pt = &options.part_title;
        let part_len = (p.end - p.start).max(0.0);
        let per = pt.per_part.iter().find(|x| x.index == p.index);
        // Nền: ảnh riêng của phần → ảnh dùng chung → blur_frame / color.
        let img_path = per
            .and_then(|x| x.image_ref.as_deref())
            .and_then(|r| r.strip_prefix("part_image_").and_then(|n| n.parse::<usize>().ok()))
            .and_then(|i| uploads.part_images.get(&i))
            .or(uploads.part_title_image.as_ref());
        let logo_on = options.watermark.active_logo() && uploads.logo.is_some();
        let hex = pt.bg.color.trim().trim_start_matches('#').to_ascii_uppercase();
        let base = match pt.bg.kind.as_str() {
            "blur_frame" => Some(crate::textover::CardBase::BlurFrame),
            "color" => Some(crate::textover::CardBase::Color(hex)),
            _ => img_path.map(|_| crate::textover::CardBase::Image(2 + usize::from(logo_on))),
        };
        // kind = image mà không có ảnh nào (bản xem thử thiếu upload…) → nền
        // màu tối thay vì bỏ thẻ.
        let base = base.or_else(|| {
            (pt.bg.kind == "image").then(|| crate::textover::CardBase::Color("101010".into()))
        });
        if let Some(base) = base {
            let end_seconds =
                if pt.end_card.enabled && p.index < p.total { pt.end_card.seconds } else { 0.0 };
            let mut card = crate::textover::build_part_card_full(
                base, frame.width, frame.height, frame.fps,
                pt.seconds, pt.fade, end_seconds, part_len,
            );
            // Tiêu đề: riêng của phần → câu phụ đề đầu (first_cue) → mẫu.
            let tieu_de = crate::jobs::part_title_of(options, uploads, p);
            let ten = options
                .output_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| options.watermark.channel_name.trim())
                .trim();
            let ten = if ten.is_empty() { "Radio" } else { ten };
            let title_text = if pt.text_template.contains("{tieu_de_phan}") {
                crate::textover::fill_title_vars(
                    &pt.text_template, ten, p.index, p.total, tieu_de.as_deref().unwrap_or(""), "",
                )
            } else if let Some(td) = &tieu_de {
                td.clone()
            } else {
                crate::textover::fill_title_vars(&pt.text_template, ten, p.index, p.total, "", "")
            };
            let mut texts: Vec<String> = Vec::new();
            let wrapped = crate::textover::wrap_card_text(&title_text);
            let tpath = job_dir.join(format!("pt_title_{tag}.txt"));
            tokio::fs::write(&tpath, &wrapped)
                .await
                .map_err(|e| format!("Không ghi được file chữ thẻ tiêu đề: {e}"))?;
            if let Some(f) = crate::textover::card_text_filter(
                &wrapped, &options.text, &tpath, &text_font, frame, pt.position, 0.0, pt.seconds, pt.fade,
            ) {
                texts.push(f);
            }
            if end_seconds > 0.0 {
                let end_text = crate::textover::fill_title_vars(
                    &pt.end_card.text, ten, p.index, p.total, tieu_de.as_deref().unwrap_or(""), "",
                );
                let ewrapped = crate::textover::wrap_card_text(&end_text);
                let epath = job_dir.join(format!("pt_end_{tag}.txt"));
                tokio::fs::write(&epath, &ewrapped)
                    .await
                    .map_err(|e| format!("Không ghi được file chữ thẻ kết: {e}"))?;
                if let Some(f) = crate::textover::card_text_filter(
                    &ewrapped, &options.text, &epath, &text_font, frame, pt.position,
                    part_len - end_seconds, end_seconds, pt.fade,
                ) {
                    texts.push(f);
                }
            }
            card.texts = texts.join(",");
            card.image = img_path.cloned();
            spec.part_card = Some(card);
        }
    }

    // 4. Watermark logo — cần input logo (index 2: chain, audio, logo).
    if options.watermark.active_logo() && uploads.logo.is_some() {
        let logo = build_watermark_logo(&options.watermark, frame, 2, viz_reserve, wm_offset);
        spec.logo_prep = Some(logo.prep);
        spec.logo_xy = Some((logo.x, logo.y));
    }

    Ok(spec)
}

/// Args pass cuối: cả audio (không chia) hoặc một đoạn của audio (B2).
#[allow(clippy::too_many_arguments)]
fn final_args(
    chain: &std::path::Path,
    audio: &std::path::Path,
    output: &std::path::Path,
    audio_duration: f64,
    max_duration_sec: Option<u64>,
    options: &AudioOptions,
    overlay: &crate::textover::OverlaySpec,
    logo: Option<&std::path::Path>,
    segment: Option<AudioSegment>,
    // M3: ảnh nền thẻ tiêu đề của phần (đường dẫn + độ dài phần cho -t).
    card_image: Option<(&std::path::Path, f64)>,
) -> Vec<String> {
    match segment {
        Some(seg) => build_final_args_with_segment(
            chain, audio, output, audio_duration, max_duration_sec, options, overlay, logo, Some(seg), card_image,
        ),
        None => build_final_args(
            chain, audio, output, audio_duration, max_duration_sec, options, overlay, logo,
        ),
    }
}

/// Tên file output của 1 preset theo kế hoạch đặt tên (A2/C2):
/// - có "Tên sản phẩm" (hoặc mẫu tuỳ chọn) → `OutputNamePlan::render`:
///   `<tên>.mp4` (1 preset) / `<tên>_<preset_id>.mp4` (nhiều preset), mẫu
///   `{ten}{preset}{ngay}{phan}` thay thẻ tương ứng; `_phan<n>` khi chia phần;
/// - không có tên + mẫu mặc định → cách đặt tên mặc định cũ
///   `radio_<preset>_<WxH>.mp4` (`_phan<n>` khi chia phần).
///
/// A1: preset audio_only dùng đuôi `.mp3`.
pub(super) fn output_filename(
    target: &RenderTarget,
    plan: &OutputNamePlan,
    multi: bool,
    part: Option<&ChildPart>,
) -> String {
    let ext = if crate::presets::is_audio_only(&target.preset_id) { "mp3" } else { "mp4" };
    match plan.render(&target.preset_id, multi, part.map(|p| p.index), part.map(|p| p.total).unwrap_or(0)) {
        Some(stem) => format!("{stem}.{ext}"),
        None => {
            let base = match (target.width, target.height) {
                (Some(w), Some(h)) => format!("radio_{}_{w}x{h}.{ext}", target.preset_id),
                _ => format!("radio_{}.{ext}", target.preset_id),
            };
            // K3: đệm số 0 theo tổng số phần (≥ 10 phần) để sắp xếp đúng.
            match part {
                Some(p) => crate::naming::part_filename(&base, p.index, p.total),
                None => base,
            }
        }
    }
}

/// A1 — render preset "Tách âm thanh": 1 ffmpeg duy nhất, input là audio
/// đã ghép (nhiều file đã concat từ bước 1; C2: đã trộn nhạc nền/chuẩn hoá
/// nếu bật), output MP3 320 kbps. Tiến độ 0→100 theo out_time /
/// audio_duration. Không đụng clip video, không overlay/watermark (không có
/// khung hình để đặt lên).
#[allow(clippy::too_many_arguments)]
pub(super) async fn render_audio_only(
    store: &JobStore,
    job_id: &Uuid,
    target: &RenderTarget,
    audio_path: &std::path::Path,
    audio_duration: f64,
    options: &JobOptions,
    job_dir: &std::path::Path,
    name_plan: &OutputNamePlan,
    multi: bool,
) -> Result<PathBuf, PresetError> {
    let tid = target.preset_id.clone();
    let target_label = target.preset_id.clone();
    let out_final = job_dir.join(output_filename(target, name_plan, multi, None));
    let args = crate::ffmpeg::build_mp3_args(
        audio_path,
        &out_final,
        audio_duration,
        target.max_duration_sec,
        &options.audio(),
    );
    run_step(
        store,
        job_id,
        &[tid],
        &format!("preset {target_label}: xuất MP3"),
        args,
        |frac| frac * 100.0,
        audio_duration,
    )
    .await?;
    Ok(out_final)
}

/// Safe-zone của preset theo id (original/custom → None).
pub(crate) fn registry_safe(registry: &Registry, preset_id: &str) -> Option<crate::presets::SafeZone> {
    // preset_id của custom là "custom_WxH" — không có trong registry.
    registry.get(preset_id).and_then(|p| p.safe_zone)
}
