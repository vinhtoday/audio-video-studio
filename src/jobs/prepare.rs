//! Bước chuẩn bị của job: nhận file, probe, kiểm tra đầu vào, ghi chữ/
//! watermark, lập kế hoạch chia phần/trim và tên file (pha 1–3 của
//! `run_job`), cùng các hàm ghép/trộn âm thanh dùng chung.


use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::ffmpeg::{self, build_audio_merge_args_with, probe};
use crate::naming::OutputNamePlan;
use crate::presets::{Registry, RenderTarget};
use crate::split::{self, Span};

use super::{
    AudioOptions,
    AudioTrim,
    ChildJob,
    ChildPart,
    JobOptions,
    JobStatus,
    JobStore,
    MixOptions,
    PresetError,
    Uploads,
    asr_render_opts,
    fail,
    fail_input,
    generate_srt_auto,
    job_dir_abs,
};
use crate::ffmpeg::MediaInfo;

/// Thông tin 1 clip sau khi validate (đường dẫn + metadata cần cho pipeline).
pub(crate) struct ClipInfo {
    pub(crate) path: PathBuf,
    pub(crate) duration: f64,
    pub(crate) width: Option<u32>,
    pub(crate) height: Option<u32>,
    pub(crate) rotation: i32,
}

/// Kết quả bước chuẩn bị của [run_job] (bước 1–3): mọi giá trị mà bước render
/// và các bước sau còn dùng tới. Các giá trị này vốn là biến cục bộ của một
/// `run_job` dài 830 dòng; khi tách thân cũ thành các pha, chúng đi qua struct này.
pub(super) struct PreparedJob {
    pub(super) store: JobStore,
    pub(super) registry: Registry,
    pub(super) job_id: Uuid,
    pub(super) options: JobOptions,
    pub(super) uploads: Arc<Uploads>,
    pub(super) job_dir: PathBuf,
    pub(super) intermediates: Vec<PathBuf>,
    pub(super) overlay_text_path: PathBuf,
    pub(super) wm_text_path: PathBuf,
    pub(super) audio_durations: Vec<f64>,
    pub(super) parent_token: CancellationToken,
    pub(super) audio_path: PathBuf,
    pub(super) audio_info: MediaInfo,
    pub(super) targets: Vec<RenderTarget>,
    pub(super) split_plans: HashMap<String, Vec<Span>>,
    pub(super) name_plan: OutputNamePlan,
    pub(super) clips: Arc<Vec<ClipInfo>>,
    /// Tham số `audio_paths` của `run_job`: bước render còn dùng `audio_paths.len()`
    /// (F4: audio thực sự dùng sau trim) nên đi kèm qua struct này.
    pub(super) audio_paths: Vec<PathBuf>,
}

/// Bước 1–3 của [run_job]: nhận file, probe, kiểm tra đầu vào, ghi chữ/
/// watermark, dựng danh sách preset, kế hoạch chia phần và tên file. Trả
/// `None` khi job đã bị đánh dấu lỗi/huỷ (thân hàm giữ nguyên văn từ `run_job`).
pub(super) async fn prepare_job(
    store: JobStore,
    registry: Registry,
    job_id: Uuid,
    options: JobOptions,
    uploads: Uploads,
    video_paths: Vec<PathBuf>,
    audio_paths: Vec<PathBuf>,
) -> Option<PreparedJob> {

    // Chia sẻ an toàn giữa các task song song: chỉ đọc trong lúc render.
    let mut uploads = Arc::new(uploads);
    // Absolute hoá ngay từ đầu (xem job_dir_abs).
    let job_dir = job_dir_abs(&job_id);

    // Danh sách file trung gian — dọn hết cuối job.
    let mut intermediates: Vec<PathBuf> = Vec::new();

    // Giai đoạn 3: ghi nội dung chữ overlay + watermark text vào file text
    // sạch (đường dẫn do app sinh) để drawtext dùng `textfile=`.
    let overlay_text_path = job_dir.join("overlay_text.txt");
    intermediates.push(overlay_text_path.clone());
    if options.text.active() {
        if let Err(e) = std::fs::write(&overlay_text_path, &options.text.content) {
            fail(&store, &job_id, &format!("Không ghi được file text overlay: {e}")).await;
            return None;
        }
    }
    let wm_text_path = job_dir.join("watermark_text.txt");
    intermediates.push(wm_text_path.clone());
    if options.watermark.active_text() {
        let name = options.watermark.channel_name.trim();
        if let Err(e) = std::fs::write(&wm_text_path, name) {
            fail(&store, &job_id, &format!("Không ghi được file text watermark: {e}")).await;
            return None;
        }
    }

    // 1. Validate TỪNG file audio bằng ffprobe (trước khi ghép) + ghi độ dài
    //    GỐC từng file (B4: cần để biết trim có sát mép file không).
    let mut audio_durations: Vec<f64> = Vec::with_capacity(audio_paths.len());
    let mut cached_info = None;
    for (i, p) in audio_paths.iter().enumerate() {
        match probe(p).await {
            Ok(info) if info.has_audio && info.duration > 0.0 => {
                audio_durations.push(info.duration);
                if audio_paths.len() == 1 && options.audio_trim.is_empty() {
                    cached_info = Some(info);
                }
            }
            Ok(_) => {
                fail_input(
                    &store,
                    &job_id,
                    &format!("File audio thứ {} không chứa stream audio hợp lệ.", i + 1),
                )
                .await;
                return None;
            }
            Err(e) => {
                fail_input(&store, &job_id, &format!("Không đọc được file audio thứ {}: {e:#}", i + 1)).await;
                return None;
            }
        }
    }

    // Bị cancel trước khi kịp chạy (token chưa đăng ký lúc này → xét cả trạng
    // thái: route huỷ đã dọn thư mục job, chạy tiếp chỉ sinh lỗi oan).
    if store.was_cancelled(&job_id).await {
        tracing::info!(target: "radio_video_merger::jobs", job = %job_id, "Job bị huỷ trước khi chạy");
        return None;
    }
    if let Some(token) = store.get_cancel_token(&job_id).await {
        if token.is_cancelled() {
            tracing::info!(target: "radio_video_merger::jobs", job = %job_id, "Job bị huỷ trước khi chạy");
            return None;
        }
    }

    // Token huỷ của job cha: đăng ký MỘT lần ở đây. Mỗi bước ffmpeg (trong
    // run_step) lấy token này từ store; các job con song song cùng dùng nó —
    // huỷ job cha = kill đồng loạt mọi ffmpeg đang chạy.
    let parent_token = CancellationToken::new();
    store
        .update(&job_id, |j| j.cancel = Some(parent_token.clone()))
        .await;
    // Cửa sổ hẹp: huỷ rơi vào khoảng giữa kiểm tra ở trên và dòng đăng ký
    // token này (token cũ chưa từng có → không có gì để kill) → kiểm tra lại
    // một lần nữa ngay sau khi đăng ký để không nuốt lệnh huỷ.
    if store.was_cancelled(&job_id).await {
        tracing::info!(target: "radio_video_merger::jobs", job = %job_id, "Job bị huỷ ngay trước khi chạy (cửa sổ đăng ký token)");
        return None;
    }

    // 1b. Nhiều file audio → ghép nối tiếp thành MỘT file chung bằng concat
    //     filter (chuẩn hoá sample-rate/channel để không lệch nhịp), rồi mọi
    //     pipeline phía sau dùng file chung này như audio duy nhất.
    //     B4: có trim (atrim + fade tại điểm trim) thì chạy bước này cả khi
    //     chỉ có 1 file — `audio_info.duration` bên dưới luôn là độ dài SAU trim.
    let has_trim = options.audio_trim.iter().any(|t| t.index < audio_paths.len());
    // C2: `audio_path` có thể được thay bằng bản đã trộn nhạc nền ở bước 2c.
    let merged_out = job_dir.join(ffmpeg::merge_output_name(&options.audio_intermediate));
    let mut audio_path: PathBuf = if audio_paths.len() > 1 || has_trim {
        // K3: job "Tiếp tục"/"Thử lại" chạy lại prepare — nếu bản ghép của lần
        // trước còn nguyên trong workspace (tên cố định) thì DÙNG LẠI, không
        // encode lại hàng phút audio chỉ để rồi bỏ qua mọi phần đã xong.
        let expected: f64 = (0..audio_paths.len())
            .map(|i| ffmpeg::trimmed_len(&options.audio_trim, i, audio_durations[i]))
            .sum();
        let reused = if merged_out.is_file() {
            match probe(&merged_out).await {
                Ok(info) if info.has_audio && info.duration > 0.0 && (info.duration - expected).abs() <= 0.5 => {
                    tracing::info!(target: "radio_video_merger::jobs", job = %job_id,
                        "Ghép audio: dùng lại {} của lần chạy trước", merged_out.display());
                    cached_info = Some(info);
                    Some(merged_out.clone())
                }
                _ => None, // file dở / lệch độ dài → ghép lại
            }
        } else {
            None
        };
        match reused {
            Some(p) => {
                intermediates.push(p.clone());
                p
            }
            None => {
                tracing::info!(target: "radio_video_merger::jobs", job = %job_id, count = audio_paths.len(), trimmed = has_trim, "Ghép {} file audio", audio_paths.len());
                match merge_audios(&audio_paths, &options.audio_trim, &audio_durations, &job_dir, &parent_token, &options.audio_intermediate).await {
                    Ok(p) => {
                        intermediates.push(p.clone());
                        p
                    }
                    Err(PresetError::Cancelled) => return None,
                    Err(e) => {
                        let msg = match e {
                            PresetError::Fatal(m) | PresetError::Preset(m) => m,
                            PresetError::Cancelled => String::new(),
                        };
                        fail(&store, &job_id, &msg).await;
                        return None;
                    }
                }
            }
        }
    } else {
        audio_paths[0].clone()
    };

    // Duration chuẩn của audio cuối (file ghép/trim hoặc file đơn) — MỌI phép
    // tính độ dài phía sau (lặp video, chia phần, giới hạn, -t) dùng số này.
    let info = match cached_info {
        Some(info) => Ok(info),
        None => probe(&audio_path).await,
    };
    let audio_info = match info {
        Ok(info) => info,
        Err(e) => {
            fail(&store, &job_id, &format!("Không đọc được file audio: {e:#}")).await;
            return None;
        }
    };
    if !audio_info.has_audio || audio_info.duration <= 0.0 {
        fail(
            &store,
            &job_id,
            "File audio không chứa stream audio hợp lệ (duration <= 0).",
        )
        .await;
        return None;
    }
    // B4: đối chiếu độ dài file đã ghép/trim với tổng độ dài SAU trim dự kiến
    //     (chênh > 0.5s → log cảnh báo; mọi tính toán vẫn dùng số đo thật).
    let expected_audio: f64 = (0..audio_paths.len())
        .map(|i| ffmpeg::trimmed_len(&options.audio_trim, i, audio_durations[i]))
        .sum();
    if has_trim && (audio_info.duration - expected_audio).abs() > 0.5 {
        tracing::warn!(target: "radio_video_merger::jobs", 
            job = %job_id,
            measured = audio_info.duration,
            expected = expected_audio,
            "Độ dài audio sau trim lệch nhiều so với dự kiến"
        );
    }

    // 1c. Phụ đề Tự động: sinh .srt bằng ASR từ audio (viết vào uploads.subtitle
    //     để mọi pass cuối dùng như file upload). Lỗi không làm chết job —
    //     chỉ bỏ phụ đề và báo qua store.
    // uploads đang là Arc — giai đoạn này (trước khi spawn job con) vẫn độc
    // quyền nên get_mut an toàn; mượn mutable rồi trả lại Arc.
    if options.subtitle.active() && options.subtitle.auto
        && uploads.subtitle.is_none()
    {
        if let Some(u) = Arc::get_mut(&mut uploads) {
        tracing::info!(target: "radio_video_merger::jobs", job = %job_id, "Sinh phụ đề tự động bằng ASR…");
        let asr_opts = asr_render_opts(&options.subtitle);
        match generate_srt_auto(&audio_path, audio_info.duration, &asr_opts, &parent_token).await {
            Ok(srt_path) => {
                tracing::info!(target: "radio_video_merger::jobs", job = %job_id, "ASR sinh phụ đề: {}", srt_path.display());
                intermediates.push(srt_path.clone());
                u.subtitle = Some(srt_path);
                // F3: karaoke yêu cầu mốc từ (engine local + cờ -ojf). Không có
                // → quay về phụ đề thường và báo rõ qua ghi chú job.
                if options.subtitle.karaoke {
                    let has_words = tokio::fs::try_exists(
                        &job_dir_abs(&job_id).join("auto_subtitle_words.json"),
                    )
                    .await
                    .unwrap_or(false);
                    if !has_words {
                        let why = if asr_opts.engine == "local" {
                            "model/bản whisper-cli không trả mốc từng từ"
                        } else {
                            "engine online không có mốc từng từ"
                        };
                        store
                            .update(&job_id, |j| {
                                j.notes.push(format!(
                                    "Karaoke tắt: {why} — xuất phụ đề thường."
                                ));
                            })
                            .await;
                    }
                }
            }
            Err(msg) => {
                tracing::warn!(target: "radio_video_merger::jobs", job = %job_id, "ASR phụ đề lỗi: {msg}");
                store.update(&job_id, |j| {
                    let note = format!(
                        "Phụ đề tự động lỗi ({msg}) — đã xuất không kèm phụ đề."
                    );
                    if !j.notes.contains(&note) {
                        j.notes.push(note);
                    }
                })
                .await;
            }
            }
        }
    }

    // 2. Giải quyết các preset thành đích render (sớm để lỗi cú pháp hiện ngay).
    let mut targets: Vec<RenderTarget> = Vec::new();
    for choice in &options.presets {
        match registry
            .resolve_with_limit(&choice.id, choice.custom_width, choice.custom_height, choice.max_duration_sec)
        {
            Ok(t) => {
                // Tránh trùng preset_id (2 lựa chọn giống nhau).
                if targets.iter().any(|t2| t2.preset_id == t.preset_id) {
                    fail_input(&store, &job_id, &format!("Preset \"{}\" được chọn 2 lần.", t.preset_id)).await;
                    return None;
                }
                targets.push(t);
            }
            Err(e) => {
                fail_input(&store, &job_id, &e).await;
                return None;
            }
        }
    }

    // Chỉ chuyển Queued → Running (như acquire_job_slot/recompute_parent).
    // KHÔNG ghi đè "cancelled": huỷ trong lúc chuẩn bị/ASR mà ở đây ghi lại
    // Running thì token đã huỷ khiến pipeline dừng ở bước sau nhưng job cha
    // không bao giờ được tính lại → kẹt ở "đang chạy", pill/hàng đợi vẫn báo 1.
    store.update(&job_id, |j| {
        if j.status == JobStatus::Queued {
            j.status = JobStatus::Running;
        }
    })
    .await;
    // C3: encoder thật sự dùng cho mọi pass cuối của job (đã chọn ở create_job).
    tracing::info!(target: "radio_video_merger::jobs", job = %job_id, encoder = %options.audio().video_encoder().name(), "Encoder video của job");

    // K3: audio quá ngắn — nhiều nền tảng chỉ nhận video tối thiểu 3 giây;
    // chỉ cảnh báo (không chặn) để người dùng tự quyết định.
    if audio_info.duration > 0.0 && audio_info.duration < crate::split::MIN_PLATFORM_AUDIO_SEC {
        store
            .add_note(
                &job_id,
                format!(
                    "Audio chỉ {:.1} giây — nhiều nền tảng (TikTok / Reels / Shorts) yêu cầu video tối thiểu 3 giây.",
                    audio_info.duration
                ),
            )
            .await;
    }

    // 2b. B2 — chia phần: chế độ "split" + audio dài hơn giới hạn preset →
    //     dò im lặng một lần, tính kế hoạch từng preset, rồi mở rộng job con
    //     (mỗi phần = 1 job con, khoá `<preset>.phan<N>`). create_job đã tạo
    //     job con theo preset từ trước (chưa biết độ dài audio) nên phải
    //     mở rộng ở đây.
    let split_plans = plan_splits_for_job(
        &store,
        &job_id,
        &options,
        &targets,
        &audio_path,
        audio_info.duration,
        &parent_token,
    )
    .await;
    if parent_token.is_cancelled() {
        return None;
    }
    if !split_plans.is_empty() {
        store.expand_children(&job_id, &split_plans).await;
        // K5: job tạo sẵn phần đã xong (batch --resume sau khi tắt máy) — các
        // phần `.phanN` vừa mở rộng nhận lại Done + tên file đã xuất.
        store.apply_resume_seed(&job_id).await;
        // K3: manifest parts.json — ghi danh sách phần + vân tay input để
        // "Tiếp tục các phần chưa xong" sau khi huỷ / lỗi. TÁI DỤNG manifest
        // cũ khi vân tay + khoá không đổi: cờ `done` của các phần đã xong phải
        // sống sót qua các lần "Tiếp tục" nối tiếp nhau, nếu không chúng bị
        // render lại và kho sinh bản trùng tên.
        let keys = store.child_keys(&job_id).await;
        // Vân tay gồm MỌI file đầu vào (nhạc nền, phụ đề, logo, font, ảnh thẻ
        // kể cả) — đổi file nào là không cho "Tiếp tục" với phần đã xong cũ.
        let fp = crate::jobs::PartsManifest::fingerprint_request(
            &serde_json::to_string(&options).unwrap_or_default(),
            &video_paths,
            &audio_paths,
            &uploads,
        );
        let old = crate::jobs::PartsManifest::load(&job_id);
        let manifest = crate::jobs::PartsManifest::reuse_or_new(&job_id, old, fp, &keys);
        if let Err(e) = manifest.save(&job_id) {
            tracing::warn!(target: "radio_video_merger::jobs", job = %job_id, "Không ghi parts.json: {e}");
        }
    }

    // 2c. C2 — trộn nhạc nền (lặp/cắt, fade 1s/2s, ducking) + loudnorm (1
    //     lượt hoặc 2 lượt "chính xác") MỘT lần cho cả job → audio_mix.wav.
    //     Đặt SAU ghép/trim và SAU ASR/dò im lặng/chia phần (các bước đó phải
    //     nghe đúng audio radio gốc, không nghe nhạc nền), TRƯỚC mọi pass
    //     cuối (video preset và cả preset MP3 đều đọc `audio_path`). Radio
    //     volume đã áp trong bản trộn → pass cuối nhận volume 100 để không
    //     nhân đôi; fade-out cuối vẫn do pass cuối làm (đúng thứ tự yêu cầu).
    let mut options = options;
    if options.mix.needed(uploads.bgm.is_some()) {
        let radio_volume = options.audio().volume;
        // K3: bản trộn của lần chạy trước còn nguyên (tên cố định audio_mix.wav)
        // và đúng độ dài radio → DÙNG LẠI, không trộn lại khi "Tiếp tục".
        let mix_out = job_dir.join("audio_mix.wav");
        let reused_mix = if mix_out.is_file() {
            match probe(&mix_out).await {
                Ok(info) if info.has_audio
                    && info.duration > 0.0
                    && (info.duration - audio_info.duration).abs() <= 0.5 =>
                {
                    tracing::info!(target: "radio_video_merger::jobs", job = %job_id,
                        "Trộn nhạc nền: dùng lại {} của lần chạy trước", mix_out.display());
                    Some((mix_out, info))
                }
                _ => None,
            }
        } else {
            None
        };
        let mixed: Result<(PathBuf, Option<MediaInfo>), PresetError> = match reused_mix {
            Some((p, info)) => Ok((p, Some(info))),
            None => {
                mix_audio(
                    &store,
                    &job_id,
                    &audio_path,
                    uploads.bgm.as_deref(),
                    audio_info.duration,
                    &options.mix,
                    radio_volume,
                    &job_dir,
                    &parent_token,
                    None,
                )
                .await
                .map(|path| (path, None))
            }
        };
        match mixed {
            Ok((p, cached)) => {
                // Bản trộn phải đúng độ dài radio (±0.5s) — lệch là lỗi của
                // ffmpeg/bản ghi, không âm thầm cắt mất nội dung.
                let probe_result = match cached {
                    Some(info) => Ok(info),
                    None => probe(&p).await,
                };
                match probe_result {
                    Ok(info) if info.has_audio && (info.duration - audio_info.duration).abs() <= 0.5 => {}
                    Ok(info) => {
                        fail(
                            &store,
                            &job_id,
                            &format!(
                                "Bản trộn nhạc nền có độ dài {:.2}s khác với radio {:.2}s.",
                                info.duration, audio_info.duration
                            ),
                        )
                        .await;
                        return None;
                    }
                    Err(e) => {
                        fail(&store, &job_id, &format!("Không đọc được bản trộn nhạc nền: {e:#}")).await;
                        return None;
                    }
                }
                intermediates.push(p.clone());
                audio_path = p;
                options.audio = Some(AudioOptions { volume: 100.0, ..options.audio() });
            }
            Err(PresetError::Cancelled) => return None,
            Err(e) => {
                let msg = match e {
                    PresetError::Fatal(m) | PresetError::Preset(m) => m,
                    PresetError::Cancelled => String::new(),
                };
                fail(&store, &job_id, &msg).await;
                return None;
            }
        }
    }

    // A2/C2: kế hoạch đặt tên dùng chung cho mọi output của job — "Tên sản
    // phẩm" đã làm sạch + mẫu `{ten}{preset}{ngay}{phan}` + ngày tạo job.
    let name_plan = options.name_plan();

    // 3. Validate + probe từng video clip MỘT LẦN (dùng chung cho mọi preset).
    //    (Job chỉ-audio không gửi video — routes đã cho phép; khối này bỏ qua.)
    let mut clips: Vec<ClipInfo> = Vec::new();
    for (i, path) in video_paths.iter().enumerate() {
        match probe(path).await {
            Ok(info) if info.has_video => clips.push(ClipInfo {
                path: path.clone(),
                duration: info.duration,
                width: info.width,
                height: info.height,
                rotation: info.rotation,
            }),
            Ok(_) => {
                fail_input(&store, &job_id, &format!("File video thứ {} không chứa stream video.", i + 1)).await;
                return None;
            }
            Err(e) => {
                fail_input(&store, &job_id, &format!("Không đọc được file video thứ {}: {e:#}", i + 1)).await;
                return None;
            }
        }
    }
    // Với preset "giữ nguyên gốc", các clip phải cùng kích thước thì concat
    // mới hoạt động — báo lỗi rõ thay vì để ffmpeg lỗi mơ hồ.
    // (audio_only cũng width=None nhưng không cần clip, loại khỏi kiểm tra.)
    if let Some(msg) = original_size_mismatch(&targets, &clips) {
        fail_input(&store, &job_id, &msg).await;
        return None;
    }

    let clips = Arc::new(clips);

    Some(PreparedJob {
        store,
        registry,
        job_id,
        options,
        uploads,
        job_dir,
        intermediates,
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
    })
}

// ---------------------------------------------------------------------------
// B2 — chia phần
// ---------------------------------------------------------------------------

/// Một đầu việc render: cả preset (không chia) hoặc một phần của preset.
#[derive(Debug, Clone)]
pub(super) struct PartRender {
    /// Khoá job con tương ứng.
    pub(super) key: String,
    /// None = toàn audio trong một file; Some = một phần khi chia.
    pub(super) part: Option<ChildPart>,
}

/// Độ dài output của một phần (hoặc của cả preset khi không chia): dùng để
/// biết chuỗi video có phải lặp không (B4) và để vẽ thanh tiến độ.
pub(super) fn part_out_duration(part: Option<&ChildPart>, audio_duration: f64, max_duration_sec: Option<u64>) -> f64 {
    part
        .map(|p| p.end - p.start)
        .unwrap_or_else(|| ffmpeg::out_duration(audio_duration, max_duration_sec))
}

/// Các phần cần render của một preset theo kế hoạch chia (1 phần khi không chia).
pub(super) fn parts_for(target: &RenderTarget, plans: &HashMap<String, Vec<Span>>) -> Vec<PartRender> {
    match plans.get(&target.preset_id) {
        Some(spans) if spans.len() > 1 => {
            let total = spans.len();
            spans
                .iter()
                .enumerate()
                .map(|(i, (start, end))| PartRender {
                    key: ChildJob::part_key(&target.preset_id, i + 1),
                    part: Some(ChildPart { index: i + 1, total, start: *start, end: *end }),
                })
                .collect()
        }
        _ => vec![PartRender { key: target.preset_id.clone(), part: None }],
    }
}

/// Preset có cần chia không: có giới hạn, audio dài hơn giới hạn (cộng dung
/// sai — cùng hằng số với [`split::plan_splits`], nên cảnh báo UI, số phần và
/// job luôn cùng quy tắc), và không phải preset "chỉ audio" (MP3 không có
/// video để chia theo yêu cầu này).
pub(super) fn needs_split(target: &RenderTarget, audio_duration: f64, limit_sec: f64) -> bool {
    !crate::presets::is_audio_only(&target.preset_id)
        && limit_sec > 0.0
        && audio_duration > limit_sec + crate::split::SPLIT_TOLERANCE_SEC
}

/// Lập kế hoạch chia cho mọi preset vượt giới hạn (chế độ "split"): trả về
/// `preset_id → [(start, end), …]` (chỉ chứa preset CÓ kế hoạch chia). Dò im
/// lặng đúng MỘT lần cho cả audio, chỉ khi có preset chưa có điểm cắt tay.
/// Điểm cắt tay không hợp lệ (tạo phần vượt giới hạn) → quay về chia tự động
/// và báo qua `job.error` (không làm chết job).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn plan_splits_for_job(
    store: &JobStore,
    job_id: &Uuid,
    options: &JobOptions,
    targets: &[RenderTarget],
    audio_path: &std::path::Path,
    audio_duration: f64,
    parent_token: &CancellationToken,
) -> HashMap<String, Vec<Span>> {
    let mut plans: HashMap<String, Vec<Span>> = HashMap::new();
    if !options.split.enabled() {
        return plans;
    }
    // K3: "none" — người dùng chọn không chia (UI đã hỏi xác nhận khi vượt).
    if options.split.strategy_none() {
        return plans;
    }
    // K3: giới hạn lập kế hoạch theo chiến lược — recommended / target_minutes
    // có thể NHỎ hơn giới hạn nền tảng (cùng một công thức với UI, xem
    // splitStrategyLimit trong static/js/auto.js).
    let limit_of = |t: &RenderTarget| -> f64 {
        let rec = options
            .presets
            .iter()
            .find(|c| c.id == t.preset_id || t.preset_id.starts_with(&format!("{}_", c.id)))
            .and_then(|c| c.recommended_sec);
        options.split.plan_limit_sec(rec, t.max_duration_sec)
    };
    let over: Vec<&RenderTarget> = targets
        .iter()
        .filter(|t| needs_split(t, audio_duration, limit_of(t)))
        .collect();
    if over.is_empty() {
        return plans;
    }
    let needs_silences = over.iter().any(|t| options.split.cuts.get(&t.preset_id).map_or(true, |c| c.is_empty()));
    let silences: Vec<Span> = if needs_silences {
        tracing::info!(target: "radio_video_merger::jobs", job = %job_id, "Chia phần: dò im lặng trên audio…");
        // K3: qua cache theo hash nội dung — audio vài giờ chỉ dò một lần.
        match split::detect_silences_cached(audio_path, split::SILENCE_FILTER, parent_token).await {
            Ok(s) => {
                tracing::info!(target: "radio_video_merger::jobs", job = %job_id, count = s.len(), "Dò được {} đoạn im lặng", s.len());
                s
            }
            Err(e) => {
                if !parent_token.is_cancelled() {
                    tracing::warn!(target: "radio_video_merger::jobs", job = %job_id, "Dò im lặng lỗi ({e}) — chia đúng mốc đều.");
                }
                Vec::new()
            }
        }
    } else {
        Vec::new()
    };
    for t in over {
        let max = limit_of(t);
        let manual = options.split.cuts.get(&t.preset_id).filter(|c| !c.is_empty());
        let plan = match manual {
            Some(cuts) => match split::plan_from_cuts(audio_duration, max, cuts) {
                Ok(p) if p.len() >= 2 => p,
                Ok(_) => split::plan_splits(audio_duration, max, &silences),
                Err(msg) => {
                    tracing::warn!(target: "radio_video_merger::jobs", job = %job_id, preset = %t.preset_id, "Điểm cắt tay không dùng được: {msg}");
                    store
                        .update(job_id, |j| {
                            let note = format!(
                                "Điểm cắt tay của \"{}\" không hợp lệ ({msg}) — đã chia tự động.",
                                t.label
                            );
                            if !j.notes.contains(&note) {
                                j.notes.push(note);
                            }
                        })
                        .await;
                    split::plan_splits(audio_duration, max, &silences)
                }
            },
            None => split::plan_splits(audio_duration, max, &silences),
        };
        if plan.len() > 1 {
            // K3 (chống lạm dụng): audio cực dài + giới hạn cực nhỏ có thể tạo
            // hàng chục nghìn job con (CPU/đĩa/kho). Trần 500 phần ≈ 25 giờ
            // video với các phần 3 phút — đủ cho mọi nhu cầu thật.
            if plan.len() > split::MAX_SPLIT_PARTS {
                let msg = format!(
                    "Chia phần cho \"{}\" tạo {} phần — vượt trần {} phần mỗi job. Hãy chọn chiến lược \"Không chia\", dùng preset giới hạn dài hơn (hoặc số phút mục tiêu lớn hơn), hoặc cắt audio ngắn hơn.",
                    t.label,
                    plan.len(),
                    split::MAX_SPLIT_PARTS
                );
                tracing::warn!(target: "radio_video_merger::jobs", job = %job_id, "{msg}");
                fail(store, job_id, &msg).await;
                parent_token.cancel();
                return plans;
            }
            tracing::info!(target: "radio_video_merger::jobs",
                job = %job_id,
                preset = %t.preset_id,
                parts = plan.len(),
                "Chia phần: {} phần",
                plan.iter().map(|(s, e)| format!("{}-{}", split::fmt_secs(*s), split::fmt_secs(*e))).collect::<Vec<_>>().join(", ")
            );
            plans.insert(t.preset_id.clone(), plan);
        }
    }
    plans
}

/// Chuỗi "giữ nguyên gốc" đã dựng sẵn cho preset — dùng chung cho mọi phần của
/// preset đó (B2), dọn sau khi phần cuối xong.
pub(super) struct PreparedOriginal {
    pub(super) norm_paths: Vec<PathBuf>,
    pub(super) chain_path: PathBuf,
    pub(super) list_path: Option<PathBuf>,
    pub(super) single_source: Option<PathBuf>,
    /// Độ dài chuỗi đã ghép (ffprobe) — biết output có phải lặp không (B4).
    pub(super) chain_duration: f64,
    /// B4: đơn vị lặp có crossfade (dựng lười khi có phần cần lặp).
    pub(super) loop_unit: Option<PathBuf>,
}

impl PreparedOriginal {
    pub(super) fn chain(&self) -> &std::path::Path {
        self.single_source.as_deref().unwrap_or(&self.chain_path)
    }
}

// ---------------------------------------------------------------------------
// Ghép nhiều audio (hoặc trim 1 audio) — lệnh do hàm thuần
// `ffmpeg::build_audio_merge_args_with` dựng (concat filter + atrim/afade, xem
// unit test ở đó). File ra: `audio_merged.<flac|wav|m4a>` theo tuỳ chọn
// `audio_intermediate` (FLAC mặc định: không thêm thế hệ nén AAC nào trước pass
// cuối).
// ---------------------------------------------------------------------------
pub(crate) async fn merge_audios(
    audio_paths: &[PathBuf],
    trims: &[AudioTrim],
    durations: &[f64],
    job_dir: &std::path::Path,
    parent_token: &CancellationToken,
    intermediate: &str,
) -> Result<PathBuf, PresetError> {
    use crate::ffmpeg::run_ffmpeg;

    let out = job_dir.join(ffmpeg::merge_output_name(intermediate));
    let expected: f64 = (0..audio_paths.len()).map(|i| ffmpeg::trimmed_len(trims, i, durations[i])).sum();
    let args = build_audio_merge_args_with(audio_paths, trims, durations, &out, intermediate, expected);

    // Dùng cùng token với mọi bước sau, tránh mất lệnh huỷ giữa hai lần đổi token.
    let outcome = run_ffmpeg(&args, parent_token.clone(), |_| {}).await;
    match outcome {
        Ok(o) if o.success => Ok(out),
        Ok(o) if o.cancelled => Err(PresetError::Cancelled),
        Ok(o) => Err(PresetError::Fatal(format!(
            "Ghép audio lỗi: {}",
            o.stderr_tail.join("\n")
        ))),
        Err(e) => Err(PresetError::Fatal(format!(
            "Không chạy được ffmpeg ghép audio: {e:#}"
        ))),
    }
}

// ---------------------------------------------------------------------------
// C2: trộn nhạc nền + ducking + loudnorm — MỘT lần cho cả job (bước 2c).
// Lệnh do các hàm thuần `ffmpeg::build_audio_mix_args` /
// `ffmpeg::build_audio_mix_measure_args` dựng (unit test tổ hợp ở đó).
// File ra: audio_mix.wav (PCM 16-bit stereo 44,1k — không thêm thế hệ nén).
// Thứ tự: radio volume → trộn nhạc nền (lặp/cắt, fade, ducking) → loudnorm.
// Fade-out cuối vẫn do pass cuối làm.
// ---------------------------------------------------------------------------
/// `window = Some` (C3 bản xem thử): chỉ trộn đoạn `[start, start+len)` của
/// radio (nhạc nền dời đúng pha, fade-in/out nhạc nền vẫn tính theo mốc tuyệt
/// đối của bài) — không phải xử lý cả bài dài chỉ để xem 10 giây.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn mix_audio(
    store: &JobStore,
    job_id: &Uuid,
    radio: &std::path::Path,
    bgm: Option<&std::path::Path>,
    duration: f64,
    mix: &MixOptions,
    radio_volume_pct: f64,
    job_dir: &std::path::Path,
    parent_token: &CancellationToken,
    window: Option<crate::ffmpeg::MixWindow>,
) -> Result<PathBuf, PresetError> {
    use crate::ffmpeg::{build_audio_mix_args, build_audio_mix_measure_args, parse_loudnorm_measure};

    let has_bgm = bgm.is_some();
    let out = job_dir.join("audio_mix.wav");

    // Chế độ "chính xác": lượt 1 đo loudnorm trên CÙNG chuỗi filter (không
    // xuất file, JSON đo in ở stderr mức INFO) → lượt 2 áp dụng tuyến tính.
    // Đo không được (file im hoàn toàn → -inf, ffmpeg lỗi) → vẫn chạy 1 lượt
    // (loudnorm động) và báo người dùng qua ghi chú của job.
    let mut measured: Option<crate::ffmpeg::LoudnormMeasured> = None;
    if mix.loudnorm && mix.loudnorm_precise {
        let spec = crate::ffmpeg::AudioMixSpec { window, ..mix.mix_spec(has_bgm, radio_volume_pct, duration, None) };
        let args = build_audio_mix_measure_args(radio, bgm, &spec);
        let (o, stderr) = ffmpeg::run_ffmpeg_capture_stderr(&args, parent_token.clone())
            .await
            .map_err(|e| PresetError::Fatal(format!("Không chạy được ffmpeg đo loudnorm: {e:#}")))?;
        if o.cancelled {
            return Err(PresetError::Cancelled);
        }
        if o.success {
            measured = parse_loudnorm_measure(&stderr);
        }
        if measured.is_none() {
            tracing::warn!(target: "radio_video_merger::jobs", job = %job_id, success = o.success, "loudnorm chính xác: không có kết quả đo → chuẩn hoá 1 lượt");
            store
                .add_note(job_id, "Chuẩn hoá âm lượng: không đo được ở lượt 1 (audio im lặng hoặc ffmpeg không in kết quả) — đã dùng chế độ 1 lượt.".to_string())
                .await;
        }
    }

    let spec = crate::ffmpeg::AudioMixSpec { window, ..mix.mix_spec(has_bgm, radio_volume_pct, duration, measured) };
    let args = build_audio_mix_args(radio, bgm, &out, &spec);
    let outcome = ffmpeg::run_ffmpeg(&args, parent_token.clone(), |_| {}).await;
    match outcome {
        Ok(o) if o.success => Ok(out),
        Ok(o) if o.cancelled => Err(PresetError::Cancelled),
        Ok(o) => Err(PresetError::Fatal(format!(
            "Trộn nhạc nền / chuẩn hoá âm lượng lỗi:\n{}",
            o.stderr_tail.join("\n")
        ))),
        Err(e) => Err(PresetError::Fatal(format!(
            "Không chạy được ffmpeg trộn audio: {e:#}"
        ))),
    }
}

/// Với preset "giữ nguyên gốc", các clip phải cùng kích thước thì concat mới
/// hoạt động — trả về thông báo lỗi rõ (thay vì để ffmpeg lỗi mơ hồ), `None`
/// khi không có gì trái. (audio_only cũng width=None nhưng không cần clip,
/// loại khỏi kiểm tra.) Bản xuất và bản xem thử (C3) dùng chung một kiểm tra.
pub(crate) fn original_size_mismatch(targets: &[RenderTarget], clips: &[ClipInfo]) -> Option<String> {
    let has_original = targets
        .iter()
        .any(|t| t.width.is_none() && !crate::presets::is_audio_only(&t.preset_id));
    if !has_original || clips.len() < 2 {
        return None;
    }
    let first = (clips[0].width, clips[0].height);
    let (idx, c) = clips.iter().enumerate().find(|(_, c)| {
        c.width.is_none() || c.height.is_none() || (c.width, c.height) != first
    })?;
    let (w0, h0) = (first.0.unwrap_or(0), first.1.unwrap_or(0));
    Some(format!(
        "Preset \"Giữ nguyên gốc\" yêu cầu các clip cùng độ phân giải, \
         nhưng clip thứ {idx} là {}×{} trong khi clip đầu là {w0}×{h0}. \
         Hãy chọn một preset có kích thước cố định hoặc bỏ clip lệch.",
        c.width.unwrap_or(0),
        c.height.unwrap_or(0)
    ))
}
