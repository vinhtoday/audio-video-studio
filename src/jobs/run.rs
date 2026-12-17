//! Chạy job cha: điểm vào `run_job` và các pha render/zip/dọn dẹp, chạy
//! từng bước ffmpeg, tiến độ, huỷ và xử lý lỗi preset.


use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use uuid::Uuid;

use crate::ffmpeg::{self, build_loop_unit_args, needs_loop, probe};

use crate::presets::{Registry, RenderTarget};
use crate::split::{Span};
use crate::textover::{FrameCtx};

use super::{
    ChainOpts,
    JobErrorKind,
    JobOptions,
    JobStatus,
    JobStore,
    PartResult,
    PreparedJob,
    Uploads,
    build_common_chain,
    cleanup_job_dir,
    common_frame,
    drain_preset_results,
    generate_side_files,
    job_dir_abs,
    part_parallel,
    part_out_duration,
    parts_for,
    prepare_original_chain,
    prepare_job,
    registry_safe,
    render_audio_only,
    render_preset_from_chain,
    render_preset_original,
    write_outputs_zip,
};

// ---------------------------------------------------------------------------
// Chạy job cha
// ---------------------------------------------------------------------------

/// Chạy job cha: validate → render song song các preset (bounded) → zip.
pub async fn run_job(
    store: JobStore,
    registry: Registry,
    job_id: Uuid,
    options: JobOptions,
    uploads: Uploads,
    video_paths: Vec<PathBuf>,
    audio_paths: Vec<PathBuf>,
) {
    // K3: đo tốc độ render thực tế (byte output / s audio, s render / s audio)
    // để hộp ước tính của lần xuất sau có số (bỏ qua bản xem thử).
    let started = std::time::Instant::now();
    let Some(prepared) =
        prepare_job(store.clone(), registry, job_id, options, uploads, video_paths, audio_paths).await
    else {
        return;
    };
    let Some(done) = render_targets(prepared).await else {
        return;
    };
    let Some(done) = write_outputs_zip(done).await else {
        return;
    };
    let (audio_sec, out_bytes) = (
        done.audio_duration,
        done.ok_outputs
            .iter()
            .filter_map(|(_, p)| std::fs::metadata(p).ok())
            .map(|m| m.len())
            .sum::<u64>(),
    );
    let streams = done.targets.len() as u32;
    cleanup_job_dir(done).await;
    if audio_sec > 0.0 && out_bytes > 0 {
        let preview = store.get_status(&job_id).await.map(|s| s.preview).unwrap_or(false);
        if !preview {
            // record_job: load + record + save trong cùng khoá — hai job
            // song song không ghi đè mất mẫu của nhau.
            crate::renderstats::RenderStats::record_job(
                out_bytes as f64 / audio_sec,
                started.elapsed().as_secs_f64() / audio_sec,
                streams,
            );
        }
    }
}

/// Kết quả bước render: những giá trị mà bước zip và bước dọn dẹp còn dùng tới.
pub(super) struct RenderDone {
    pub(super) store: JobStore,
    pub(super) job_id: Uuid,
    pub(super) job_dir: PathBuf,
    pub(super) intermediates: Vec<PathBuf>,
    pub(super) split_plans: HashMap<String, Vec<Span>>,
    pub(super) targets: Vec<RenderTarget>,
    pub(super) ok_outputs: Vec<(String, PathBuf)>,
    /// K3: tổng độ dài audio (giây) — dùng ghi tốc độ render sau job.
    pub(super) audio_duration: f64,
}

/// Bước 4 của [run_job]: render các preset song song (có giới hạn) và thu
/// kết quả về job cha (thân hàm giữ nguyên văn từ `run_job`).
pub(super) async fn render_targets(prepared: PreparedJob) -> Option<RenderDone> {
    let PreparedJob {
        store,
        registry,
        job_id,
        options,
        uploads,
        job_dir,
        mut intermediates,
        overlay_text_path,
        wm_text_path,
        audio_durations,
        parent_token,
        audio_path,
        audio_info,
        targets,
        split_plans,
        name_plan,
        clips,
        audio_paths,
    } = prepared;

    // 4. Tách preset: kích thước cố định (dùng chung chuỗi ghép) vs giữ nguyên gốc.
    //    A1: preset "audio_only" đi nhánh riêng (xuất MP3, không đụng video).
    // K3: job "Tiếp tục" — phần đã xong hợp lệ từ lần trước KHÔNG render lại:
    // file (đã hardlink về workspace ở route) nạp thẳng vào bộ output để vào
    // zip như bình thường; các vòng render bỏ qua khoá của chúng.
    let resume_skip: std::collections::HashSet<String> = store.resume_skip_keys(&job_id).await;
    let mut ok_outputs: Vec<(String, PathBuf)> = store.take_resume_outputs(&job_id).await;
    let audio_only_targets: Vec<RenderTarget> = targets
        .iter()
        .filter(|t| crate::presets::is_audio_only(&t.preset_id))
        .cloned()
        .collect();
    let fixed: Vec<RenderTarget> = targets
        .iter()
        .filter(|t| {
            t.width.is_some() && t.height.is_some() && !crate::presets::is_audio_only(&t.preset_id)
        })
        .cloned()
        .collect();
    let originals: Vec<RenderTarget> = targets
        .iter()
        .filter(|t| {
            (t.width.is_none() || t.height.is_none())
                && !crate::presets::is_audio_only(&t.preset_id)
        })
        .cloned()
        .collect();
    // K3: các khoá còn PHẢI render ở lần "Tiếp tục" này (bỏ qua phần đã xong).
    let pending_keys = |targets: &[RenderTarget]| -> Vec<String> {
        targets
            .iter()
            .flat_map(|t| parts_for(t, &split_plans))
            .map(|p| p.key)
            .filter(|k| !resume_skip.contains(k))
            .collect::<Vec<_>>()
    };
    let fixed_pending = pending_keys(&fixed);
    let original_pending = pending_keys(&originals);
    // Preset MP3 (khoá = preset_id) cũng phải được bỏ qua khi đã xong —
    // nếu không job resume render lại MP3, ghi đè bản hardlink trong kho
    // và zip nhận được hai bản cùng nội dung.
    let audio_pending: Vec<String> = audio_only_targets
        .iter()
        .map(|t| t.preset_id.clone())
        .filter(|k| !resume_skip.contains(k))
        .collect();
    // Không còn gì phải render (mọi phần đã xong, chỉ cần đóng lại zip):
    // bỏ hẳn bước dựng chuỗi/đơn vị lặp — tiết kiệm hàng chục phút encode.
    let nothing_to_render =
        fixed_pending.is_empty() && original_pending.is_empty() && audio_pending.is_empty();
    // B2: tiến độ bước dựng chuỗi chung cộng dồn cho MỌI job con của các
    // preset cố định — kể cả các phần của preset được chia (khoá `.phanN`).
    // Chỉ tính các phần THẬT SỰ render (phần skip đã Done).
    let fixed_keys: Vec<String> = fixed_pending.clone();

    // (intermediates đã khai báo ở Giai đoạn 3.)

    // 4a. Chuỗi ghép chung cho mọi preset cố định: chuẩn hoá + ghép MỘT lần
    //     ở khung lớn nhất của nhóm (thay vì lặp N lần cho từng preset).
    //     K3: mọi phần đã xong → không dựng lại (chỉ cần đóng zip).
    let fps_common = fixed.iter().map(|t| t.fps).max().unwrap_or(30);
    let chain_common: Option<PathBuf> = if fixed.is_empty() || nothing_to_render {
        None
    } else {
        let (gw, gh) = common_frame(&fixed, &clips);
        match build_common_chain(
            &store, &job_id, &clips, (gw, gh), fps_common, options.fit_mode, &options,
            &job_dir, &fixed_keys, &mut intermediates, ChainOpts::default(),
        )
        .await
        {
            Ok(p) => Some(p),
            Err(PresetError::Cancelled) => return None,
            Err(PresetError::Fatal(msg)) => {
                fail(&store, &job_id, &msg).await;
                return None;
            }
            Err(PresetError::Preset(msg)) => {
                // Lỗi chuỗi chung đánh chết mọi preset cố định → fail cả job.
                fail(&store, &job_id, &msg).await;
                return None;
            }
        }
    };

    // 4a-bis. B4 loop mượt: output nào DÀI HƠN chuỗi (phải lặp) mới cần
    //     crossfade điểm nối. Có ít nhất một phần như vậy và tuỳ chọn bật →
    //     dựng "đơn vị lặp" U = xfade(C[f:D], C[0:f]) MỘT lần từ chuỗi chung
    //     (tiến độ 45–49% chỉ cộng cho những phần dùng U); các phần phải lặp
    //     dùng U, phần không lặp vẫn dùng C. Pass cuối giữ `-stream_loop -1`
    //     nên chữ/watermark/visualizer vẫn vẽ SAU khi lặp, mỗi phần chia vẫn
    //     lặp từ đầu U. Chuỗi quá ngắn → tắt và ghi chú báo UI.
    let chain_common_duration = match &chain_common {
        Some(p) => probe(p).await.map(|i| i.duration).unwrap_or(0.0),
        None => 0.0,
    };
    let loop_keys: Vec<String> = fixed
        .iter()
        .flat_map(|t| parts_for(t, &split_plans).into_iter().map(move |p| (t.max_duration_sec, p)))
        .filter(|(max, p)| needs_loop(chain_common_duration, part_out_duration(p.part.as_ref(), audio_info.duration, *max)))
        // K3: phần đã xong (job "Tiếp tục") không cần đơn vị lặp — không dựng.
        .filter(|(_, p)| !resume_skip.contains(&p.key))
        .map(|(_, p)| p.key)
        .collect();
    let loop_unit: Option<(PathBuf, f64)> = if loop_keys.is_empty() {
        None
    } else {
        match ffmpeg::loop_crossfade_sec(chain_common_duration, options.loop_crossfade_sec) {
            Some(f) => {
                let unit_path = job_dir.join("loop_unit.mp4");
                intermediates.push(unit_path.clone());
                let args = build_loop_unit_args(
                    chain_common.as_deref().expect("chuỗi chung có khi có phần cần lặp"),
                    &unit_path,
                    chain_common_duration,
                    f,
                    fps_common,
                );
                // run_job trả () → xử lý lỗi tường minh như các bước khác.
                if let Err(e) = run_step(&store, &job_id, &loop_keys, "đơn vị lặp crossfade", args,
                                         |frac| 45.0 + frac * 4.0, // 45–49%
                                         chain_common_duration - f)
                    .await
                {
                    match e {
                        PresetError::Cancelled => return None,
                        PresetError::Fatal(m) | PresetError::Preset(m) => {
                            fail(&store, &job_id, &m).await;
                            return None;
                        }
                    }
                }
                if f + 0.01 < options.loop_crossfade_sec {
                    store
                        .add_note(
                            &job_id,
                            format!(
                                "Crossfade điểm nối giảm còn {f:.2}s (yêu cầu {:.2}s) vì chuỗi video chỉ dài {chain_common_duration:.1}s (cần ≥ 2f + 0.5s).",
                                options.loop_crossfade_sec
                            ),
                        )
                        .await;
                }
                Some((unit_path, f))
            }
            None => {
                if options.loop_crossfade_sec > 0.0 {
                    store
                        .add_note(
                            &job_id,
                            format!(
                                "Crossfade điểm nối đã TẮT: chuỗi video chỉ dài {chain_common_duration:.2}s (cần ≥ 1s) — lặp cắt cứng.",
                            ),
                        )
                        .await;
                }
                None
            }
        }
    };

    // M2: đơn vị lặp U của video nền (giây) — chuỗi chung trừ crossfade điểm
    // nối KHI tuỳ chọn áp dụng (`loop_crossfade_sec` trả Some), không phụ
    // thuộc phần nào đang dở → CHUẨN XÁC GIỐNG NHAU giữa lần chạy thẳng và
    // lần "Tiếp tục". Mọi preset cố định dùng chung U nên phần k của MỌI
    // preset có cùng pha φ_k = s_k mod U (tách dòng thời gian audio).
    let unit_len_common =
        ffmpeg::loop_crossfade_sec(chain_common_duration, options.loop_crossfade_sec)
            .map_or(chain_common_duration, |f| chain_common_duration - f);
    // M2: độ dài nhạc nền — ghi pha bgm_k = s_k mod bgm_len vào manifest
    // để "Tiếp tục" đối chiếu (bản trộn audio_mix.wav vốn đã trộn nhạc nền
    // trên toàn bộ timeline rồi từng phần cắt đúng đoạn).
    let bgm_len = if options.mix.needed(uploads.bgm.is_some()) {
        match uploads.bgm.as_deref() {
            Some(b) => probe(b).await.map(|i| i.duration).unwrap_or(0.0),
            None => 0.0,
        }
    } else {
        0.0
    };

    // F4: audio thực sự dùng sau trim — cho caption/ghi công theo từng phần.
    let audio_usage = crate::caption::AudioUsage {
        lengths: (0..audio_paths.len())
            .map(|i| ffmpeg::trimmed_len(&options.audio_trim, i, audio_durations[i]))
            .collect(),
        bgm_used: uploads.bgm.is_some() && options.mix.bgm_volume > 0.0,
    };

    // M2: ghi pha video nền φ_k, pha nhạc nền bgm_k và cờ "nền nối tiếp" vào
    // manifest parts.json NGAY khi U đã biết (TRƯỚC khi render) — job bị huỷ
    // giữa chừng vẫn có manifest đủ để "Tiếp tục" đối chiếu (route đã từ chối
    // khi vân tay input đổi, trong đó có cả tuỳ chọn này).
    if !split_plans.is_empty() {
        crate::jobs::PartsManifest::update(&job_id, |m| {
            m.set_continuous_background(options.split.continuous_background);
            for target in &fixed {
                for part in parts_for(target, &split_plans) {
                    let Some(p) = part.part.as_ref() else { continue };
                    let phi = if options.split.continuous_background {
                        ffmpeg::video_phase(p.start, unit_len_common, target.fps)
                    } else {
                        0.0
                    };
                    m.set_part_phases(&part.key, phi, crate::preview::bgm_phase(bgm_len, p.start));
                }
            }
        });
    }

    // 4b. Render từng preset cố định SONG SONG từ chuỗi dùng chung — giới
    //     hạn đồng thời bằng Semaphore (mặc định ncpu/2, tối đa 4; ép bằng
    //     biến môi trường RVM_PART_PARALLEL). Mỗi ffmpeg x264 tự dùng nhiều
    //     luồng CPU nên K quá lớn chỉ giành CPU nhau, không nhanh hơn.
    //     B2: preset được chia thì MỖI PHẦN là một task riêng (job con riêng,
    //     cùng semaphore) — video lặp từ đầu chuỗi, audio lấy đúng đoạn.
    {
        // K3: số phần chạy song song — RVM_PART_PARALLEL (mặc định
        // max(1, số lõi / 4), tối đa 4; RAM tăng theo số tiến trình).
        let sem = Arc::new(tokio::sync::Semaphore::new(part_parallel()));
        let mut set: tokio::task::JoinSet<Vec<PartResult>> = tokio::task::JoinSet::new();
        for target in &fixed {
            // Ngữ cảnh khung cho overlay: kích thước preset + safe-zone của preset.
            let frame = FrameCtx::new(
                target.width.unwrap_or(1080),
                target.height.unwrap_or(1920),
                registry_safe(&registry, &target.preset_id),
            );
            // M3: danh sách "Phần n/N — tiêu đề" của preset này — tính MỘT
            // lần (đúng cả khi resume bỏ qua phần đã xong).
            let danh_sach = {
                let cps: Vec<crate::jobs::ChildPart> =
                    parts_for(target, &split_plans).into_iter().filter_map(|p| p.part).collect();
                crate::jobs::danh_sach_phan(&options, &uploads, &cps)
            };
            for part in parts_for(target, &split_plans) {
                // K3: phần đã xong hợp lệ (job tiếp tục) bỏ qua.
                if resume_skip.contains(&part.key) {
                    continue;
                }
                let store = store.clone();
                    let target = target.clone();
                // B4: phần phải lặp (dài hơn chuỗi) và đã có đơn vị lặp U →
                // dùng U (pass cuối bắt đầu 49% vì bước dựng U đã ăn 45–49%);
                // phần không lặp dùng chuỗi C như cũ.
                let part_out = part_out_duration(part.part.as_ref(), audio_info.duration, target.max_duration_sec);
                let (chain, final_base) = match &loop_unit {
                    Some((unit, _)) if needs_loop(chain_common_duration, part_out) => (unit.clone(), 49.0),
                    _ => (chain_common.clone().unwrap_or_else(|| clips[0].path.clone()), 45.0),
                };
                // M2: pha video nền của phần khi bật "nền nối tiếp" — phần k
                // đọc chuỗi/lặp từ φ_k rồi lặp tiếp (0 = phần 1 / tuỳ chọn tắt
                // → lệnh ffmpeg giữ nguyên hệt cũ).
                let chain_seek = match (part.part.as_ref(), options.split.continuous_background) {
                    (Some(p), true) => ffmpeg::video_phase(p.start, unit_len_common, target.fps),
                    _ => 0.0,
                };
                let audio_path = audio_path.clone();
                let uploads = Arc::clone(&uploads);
                let overlay_text_path = overlay_text_path.clone();
                let wm_text_path = wm_text_path.clone();
                let options = options.clone();
                let job_dir = job_dir.clone();
                let sem = Arc::clone(&sem);
                let name_plan = name_plan.clone();
                let audio_usage = audio_usage.clone();
                let multi = targets.len() > 1;
                let key = part.key.clone();
                let danh_sach = danh_sach.clone();
                set.spawn(async move {
                    // Chưa tới lượt hoặc job đã huỷ → thoát sớm, không chiếm slot.
                    if is_cancelled(&store, &job_id).await {
                        return vec![(key, Err(PresetError::Cancelled))];
                    }
                    let _permit = match sem.acquire_owned().await {
                        Ok(p) => p,
                        Err(_) => return vec![(key, Err(PresetError::Cancelled))],
                    };
                    // Có slot → job con này bắt đầu chạy thật (queued → running).
                    store.mark_child_running(&job_id, &key).await;
                    let res = render_preset_from_chain(
                        &store, &job_id, &target, &chain, &audio_path, &uploads, &frame,
                        &overlay_text_path, &wm_text_path, audio_info.duration, &options,
                        &job_dir, &name_plan, multi, part.part.as_ref(), final_base, chain_seek,
                    )
                    .await;
                    // F4: file đi kèm (ảnh bìa/caption/ghi công) cạnh output.
                    if let Ok(out) = &res {
                        generate_side_files(
                            &store, &job_id, &options, &uploads, &target, part.part.as_ref(),
                            &name_plan, &audio_usage, out, &danh_sach,
                        )
                        .await;
                    }
                    vec![(key, res)]
                });
            }
        }
        match drain_preset_results(&store, &job_id, &parent_token, set).await {
            Ok(Some(outputs)) => ok_outputs.extend(outputs),
            Ok(None) => {
                store.update(&job_id, |j| j.status = JobStatus::Cancelled).await;
                return None;
            }
            Err(msg) => {
                fail(&store, &job_id, &msg).await;
                return None;
            }
        }
    }



    // 4c. Render preset "giữ nguyên gốc" — pipeline riêng (không scale),
    //     song song như 4b. B2: chuỗi (chuẩn hoá + ghép) dựng MỘT lần cho
    //     preset rồi pass cuối chạy cho từng phần trong cùng task (tránh
    //     chuẩn hoá lại clip cho mỗi phần); mỗi phần vẫn là job con riêng.
    {
        // K3: số phần chạy song song — RVM_PART_PARALLEL (mặc định
        // max(1, số lõi / 4), tối đa 4; RAM tăng theo số tiến trình).
        let sem = Arc::new(tokio::sync::Semaphore::new(part_parallel()));
        let mut set: tokio::task::JoinSet<Vec<PartResult>> = tokio::task::JoinSet::new();
        for target in &originals {
            let (w0, h0) = (clips[0].width.unwrap_or(1080), clips[0].height.unwrap_or(1920));
            let rotated = matches!(clips[0].rotation.rem_euclid(360), 90 | 270);
            let frame = FrameCtx::new(if rotated { h0 } else { w0 }, if rotated { w0 } else { h0 }, None);
            let store = store.clone();
            let target = target.clone();
            let clips = Arc::clone(&clips);
            let audio_path = audio_path.clone();
            let uploads = Arc::clone(&uploads);
            let overlay_text_path = overlay_text_path.clone();
            let wm_text_path = wm_text_path.clone();
            let options = options.clone();
            let job_dir = job_dir.clone();
            let sem = Arc::clone(&sem);
            let name_plan = name_plan.clone();
            let audio_usage = audio_usage.clone();
            let multi = targets.len() > 1;
            let parts = parts_for(&target, &split_plans);
            // M3: danh sách "Phần n/N — tiêu đề" tính trên MỌI phần (kể cả
            // phần đã xong bị bỏ qua dưới đây).
            let danh_sach = {
                let cps: Vec<crate::jobs::ChildPart> = parts.iter().filter_map(|p| p.part).collect();
                crate::jobs::danh_sach_phan(&options, &uploads, &cps)
            };
            // K3: phần đã xong hợp lệ bỏ qua; keys còn lại dùng đánh dấu huỷ.
            let parts: Vec<_> =
                parts.into_iter().filter(|p| !resume_skip.contains(&p.key)).collect();
            set.spawn(async move {
                let keys: Vec<String> = parts.iter().map(|p| p.key.clone()).collect();
                if is_cancelled(&store, &job_id).await {
                    return keys.into_iter().map(|k| (k, Err(PresetError::Cancelled))).collect();
                }
                let _permit = match sem.acquire_owned().await {
                    Ok(p) => p,
                    Err(_) => return keys.into_iter().map(|k| (k, Err(PresetError::Cancelled))).collect(),
                };
                let mut results: Vec<PartResult> = Vec::new();
                // M2: dựng chuỗi của preset TRƯỚC khi render (tách khỏi
                // render_preset_original) — cần độ dài chuỗi để tính pha video
                // nền ngay từ phần dở đầu tiên, kể cả khi "Tiếp tục" bỏ qua
                // phần đã xong (phần dở có thể là phần k ≥ 2). Tiến độ các
                // bước dựng vẫn cộng cho mọi phần của preset như cũ.
                let first_sub = match parts.first().and_then(|p| p.part.as_ref()) {
                    Some(p) => format!("preset {} phần {}/{}", target.preset_id, p.index, p.total),
                    None => format!("preset {}", target.preset_id),
                };
                let mut prep = match prepare_original_chain(
                    &store, &job_id, &target, &clips, &options, &job_dir, &keys, &first_sub,
                )
                .await
                {
                    Ok(p) => p,
                    Err(e) => return keys.into_iter().map(|k| (k, Err(e.clone()))).collect(),
                };
                // M2: U của chuỗi riêng preset này — độ dài chuỗi trừ crossfade
                // điểm nối khi tuỳ chọn áp dụng (cùng quy tắc mọi preset).
                let unit_len_orig =
                    ffmpeg::loop_crossfade_sec(prep.chain_duration, options.loop_crossfade_sec)
                        .map_or(prep.chain_duration, |f| prep.chain_duration - f);
                // Ghi pha của mọi phần preset này vào manifest NGAY khi U biết
                // (trước khi render — job huỷ giữa chừng vẫn có manifest đủ).
                crate::jobs::PartsManifest::update(&job_id, |m| {
                    m.set_continuous_background(options.split.continuous_background);
                    for part in &parts {
                        let Some(p) = part.part.as_ref() else { continue };
                        let phi = if options.split.continuous_background {
                            ffmpeg::video_phase(p.start, unit_len_orig, target.fps)
                        } else {
                            0.0
                        };
                        m.set_part_phases(&part.key, phi, crate::preview::bgm_phase(bgm_len, p.start));
                    }
                });
                for (i, part) in parts.into_iter().enumerate() {
                    let keys_left: Vec<String> = keys.iter().skip(i + 1).cloned().collect();
                    let key = part.key.clone();
                    // M2: pha video nền của phần khi bật "nền nối tiếp" — phần k
                    // đọc chuỗi/lặp từ φ_k rồi lặp tiếp (0 = hành vi cũ).
                    let chain_seek = match (part.part.as_ref(), options.split.continuous_background) {
                        (Some(p), true) => ffmpeg::video_phase(p.start, unit_len_orig, target.fps),
                        _ => 0.0,
                    };
                    // Có slot → job con này bắt đầu chạy thật (queued → running).
                    store.mark_child_running(&job_id, &key).await;
                    let res = render_preset_original(
                        &store, &job_id, &target, &clips, &audio_path, &uploads, &frame,
                        &overlay_text_path, &wm_text_path, audio_info.duration, &options,
                        &job_dir, &name_plan, multi, part.part.as_ref(), &mut prep, chain_seek,
                    )
                    .await;
                    // F4: file đi kèm (ảnh bìa/caption/ghi công) cạnh output.
                    if let Ok(out) = &res {
                        generate_side_files(
                            &store, &job_id, &options, &uploads, &target, part.part.as_ref(),
                            &name_plan, &audio_usage, out, &danh_sach,
                        )
                        .await;
                    }
                    let stop = matches!(res, Err(PresetError::Cancelled) | Err(PresetError::Fatal(_)));
                    results.push((key, res));
                    if stop {
                        // Phần còn lại của preset này không chạy nữa → đánh dấu huỷ.
                        results.extend(keys_left.into_iter().map(|k| (k, Err(PresetError::Cancelled))));
                        break;
                    }
                }
                results
            });
        }
        match drain_preset_results(&store, &job_id, &parent_token, set).await {
            Ok(Some(outputs)) => ok_outputs.extend(outputs),
            Ok(None) => {
                store.update(&job_id, |j| j.status = JobStatus::Cancelled).await;
                return None;
            }
            Err(msg) => {
                fail(&store, &job_id, &msg).await;
                return None;
            }
        }
    }

    // 4c. A1 — preset "Tách âm thanh": xuất MP3 trực tiếp từ audio đã ghép.
    //     Chạy song song với các preset video ở trên (chỉ 1 ffmpeg nhẹ, không
    //     qua semaphore vì gần như không ăn CPU/IO như encode x264).
    if !audio_only_targets.is_empty() {
        let mut set: tokio::task::JoinSet<Vec<PartResult>> = tokio::task::JoinSet::new();
        for target in &audio_only_targets {
            // K3: preset MP3 đã xong ở lần trước (job "Tiếp tục") bỏ qua —
            // render lại sẽ ghi đè bản hardlink trong kho và sinh bản trùng.
            if resume_skip.contains(&target.preset_id) {
                continue;
            }
            let store = store.clone();
            let target = target.clone();
            let audio_path = audio_path.clone();
            let options = options.clone();
            let job_dir = job_dir.clone();
            let name_plan = name_plan.clone();
            let multi = targets.len() > 1;
            let audio_duration = audio_info.duration;
            let key = target.preset_id.clone();
            let audio_usage = audio_usage.clone();
            let uploads = Arc::clone(&uploads);
            set.spawn(async move {
                if is_cancelled(&store, &job_id).await {
                    return vec![(key, Err(PresetError::Cancelled))];
                }
                store.mark_child_running(&job_id, &key).await;
                let res = render_audio_only(
                    &store, &job_id, &target, &audio_path, audio_duration, &options,
                    &job_dir, &name_plan, multi,
                )
                .await;
                // F4: caption/ghi công cho MP3 (không ảnh bìa — không video).
                if let Ok(out) = &res {
                    generate_side_files(
                        &store, &job_id, &options, &uploads, &target, None,
                        &name_plan, &audio_usage, out, "",
                    )
                    .await;
                }
                vec![(key, res)]
            });
        }
        match drain_preset_results(&store, &job_id, &parent_token, set).await {
            Ok(Some(outputs)) => ok_outputs.extend(outputs),
            Ok(None) => {
                store.update(&job_id, |j| j.status = JobStatus::Cancelled).await;
                return None;
            }
            Err(msg) => {
                fail(&store, &job_id, &msg).await;
                return None;
            }
        }
    }

    Some(RenderDone {
        store,
        job_id,
        job_dir,
        intermediates,
        split_plans,
        targets,
        ok_outputs,
        audio_duration: audio_info.duration,
    })
}

/// C3: pass cuối với TỰ THỬ LẠI — chạy bằng `first` (encoder đã chọn); nếu
/// encoder GPU lỗi giữa chừng (driver, hết bộ nhớ, SDK không khớp) thì chạy
/// lại bằng libx264 và ghi cảnh báo vào job thay vì báo lỗi cho người dùng.
/// Lỗi huỷ / lỗi hệ thống (không chạy được ffmpeg) vẫn trả nguyên.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_final_pass<F>(
    store: &JobStore,
    job_id: &Uuid,
    tid: &str,
    label: &str,
    first: crate::encoder::VideoEncoder,
    final_base: f64,
    out_duration: f64,
    build_args: F,
) -> Result<(), PresetError>
where
    F: Fn(crate::encoder::VideoEncoder) -> Vec<String>,
{
    let attempts = crate::encoder::fallback_chain(first);
    let last = attempts.len() - 1;
    for (i, enc) in attempts.into_iter().enumerate() {
        tracing::info!(target: "radio_video_merger::jobs", job = %job_id, preset = %tid, encoder = %enc.name(), "Pass cuối bắt đầu");
        let args = build_args(enc);
        let base = final_base;
        let tid = tid.to_string();
        let res = run_step(store, job_id, std::slice::from_ref(&tid), label, args,
                           move |frac| base + frac * (100.0 - base), out_duration)
            .await;
        match res {
            Err(PresetError::Preset(msg)) if i < last => {
                // Dòng đầu của msg là "ffmpeg lỗi:" — lấy dòng stderr đầu để ghi chú ngắn.
                let detail: String = msg.lines().nth(1).unwrap_or("").chars().take(160).collect();
                let note = format!(
                    "Encoder {} lỗi khi render — đã tự thử lại bằng CPU (libx264).{}",
                    enc.display(),
                    if detail.is_empty() { String::new() } else { format!(" ({detail})") }
                );
                tracing::warn!(target: "radio_video_merger::jobs", job = %job_id, preset = %tid, "{note}");
                store.add_note(job_id, note).await;
            }
            other => return other,
        }
    }
    Err(PresetError::Preset("Không có encoder video nào để render.".into()))
}

/// Chạy 1 bước ffmpeg của job con, cập nhật tiến độ theo trọng số.
pub(crate) async fn run_step(
    store: &JobStore,
    job_id: &Uuid,
    preset_ids: &[String],
    label: &str,
    args: Vec<String>,
    weight: impl Fn(f64) -> f64 + Send + Sync + 'static,
    expected_duration: f64,
) -> Result<(), PresetError> {
    // Token huỷ do job cha đăng ký (một lần, xem run_job) — các bước và các
    // job con song song đều dùng chung, huỷ một nơi kill mọi ffmpeg.
    let cancel = store
        .get_cancel_token(job_id)
        .await
        .unwrap_or_default();

    let progress_store = store.clone();
    let progress_job = *job_id;
    let progress_presets: Vec<String> = preset_ids.to_vec();
    let on_progress = move |out_time_secs: f64| {
        let frac = if expected_duration > 0.0 {
            (out_time_secs / expected_duration).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let pct = weight(frac);
        let store = progress_store.clone();
        for preset in &progress_presets {
            let store = store.clone();
            let preset = preset.clone();
            tokio::spawn(async move {
                store.set_child_progress(&progress_job, &preset, pct).await;
            });
        }
    };

    tracing::debug!(target: "radio_video_merger::jobs", job = %job_id, step = label, n_args = args.len(), "Chạy ffmpeg");
    let outcome = ffmpeg::run_ffmpeg(&args, cancel, on_progress).await;

    match outcome {
        Ok(o) if o.success => Ok(()),
        Ok(o) if o.cancelled => Err(PresetError::Cancelled),
        Ok(o) => {
            let tail = o.stderr_tail.join("\n");
            let msg = if tail.is_empty() {
                "ffmpeg lỗi (không có thông tin chi tiết).".to_string()
            } else {
                format!("ffmpeg lỗi:\n{tail}")
            };
            Err(PresetError::Preset(msg))
        }
        Err(e) => Err(PresetError::Fatal(format!("Không chạy được ffmpeg: {e:#}"))),
    }
}

pub(crate) async fn fail(store: &JobStore, id: &Uuid, msg: &str) {
    fail_with(store, id, msg, JobErrorKind::Render).await
}

/// Như [`fail`] nhưng đánh dấu lỗi là do ĐẦU VÀO (file hỏng, preset không giải
/// được…) — CLI headless thoát mã 1 thay vì 2.
pub(crate) async fn fail_input(store: &JobStore, id: &Uuid, msg: &str) {
    fail_with(store, id, msg, JobErrorKind::Input).await
}

async fn fail_with(store: &JobStore, id: &Uuid, msg: &str, kind: JobErrorKind) {
    // Job đã bị huỷ rồi: route huỷ xoá thư mục job ngay, trong khi pipeline
    // còn đang chạy bước cuối (ffprobe sau chuẩn hoá, ghép chuỗi…) nên bước
    // đó báo lỗi. Đó là hệ quả của việc huỷ — giữ "đã huỷ", không thành "lỗi".
    if store.was_cancelled(id).await {
        tracing::info!(target: "radio_video_merger::jobs", job = %id, "Bỏ qua lỗi phát sinh sau khi huỷ job: {msg}");
        return;
    }
    tracing::warn!(target: "radio_video_merger::jobs", job = %id, "Job lỗi: {msg}");
    store
        .update(id, |j| {
            j.status = JobStatus::Error;
            j.error = Some(msg.to_string());
            j.cancel = None;
            j.error_kind = kind;
        })
        .await;
    // B6: job fail → dọn sạch file input/trung gian trong workspace để
    // không phình đĩa khi upload nhiều lần hỏng (output tốt đã nằm trong
    // library, không mất).
    // C4: job có "thử lại" → GIỮ nguyên input trong job dir để chạy lại
    // được; dir được dọn khi xoá job (DELETE /api/jobs/{id}) hoặc tắt app.
    {
        let jobs = store.jobs.read().await;
        if jobs.get(id).map(|j| j.retry.is_some()).unwrap_or(false) {
            tracing::info!(target: "radio_video_merger::jobs", job = %id, "Giữ input để thử lại job (Thử lại trong hàng đợi).");
            return;
        }
    }
    let dir = job_dir_abs(id);
    if let Err(e) = tokio::fs::remove_dir_all(&dir).await {
        if e.kind() != std::io::ErrorKind::NotFound {
            tracing::warn!(target: "radio_video_merger::jobs", job = %id, "Không dọn được job dir sau lỗi: {e}");
        }
    }
}

pub(crate) async fn is_cancelled(store: &JobStore, id: &Uuid) -> bool {
    store
        .get_cancel_token(id)
        .await
        .map(|t| t.is_cancelled())
        .unwrap_or(false)
}

/// Lỗi khi render 1 preset.
#[derive(Clone)]
pub(crate) enum PresetError {
    /// Người dùng huỷ.
    Cancelled,
    /// Lỗi hệ thống nặng — dừng cả job cha.
    Fatal(String),
    /// Lỗi riêng preset này — preset khác vẫn chạy.
    Preset(String),
}
