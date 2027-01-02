//! C3: bản xem thử 10 giây (`POST /api/preview`).
//!
//! Render ĐÚNG chuỗi filter của bản xuất (khung khớp preset, chữ, phụ đề,
//! watermark, visualizer, thanh tiến độ, nhạc nền + ducking + loudnorm, loop
//! mượt) cho MỘT preset nhưng chỉ 10 giây, ở độ phân giải thấp (cạnh dài 540,
//! libx264 `ultrafast`) để có kết quả sau vài giây:
//!
//! - **Cửa sổ** ([`preview_window`]): `[start_sec, start_sec + 10)` trên
//!   timeline audio gốc (gần cuối bài thì lùi lại cho đủ 10 giây; bài ngắn hơn
//!   10 giây thì cả bài). Video của cửa sổ lấy từ ĐẦU chuỗi đã ghép như một
//!   phần chia (B2); mọi mốc thời gian của chữ / phụ đề / thanh tiến độ đều
//!   dời đúng theo `start_sec` nên xem thử đoạn giữa bài vẫn thấy đúng vị trí.
//! - **Chuỗi video** dựng lại bằng đúng `jobs::build_common_chain`, nhưng mỗi
//!   clip chỉ chuẩn hoá 11 giây đầu (vật liệu sau mốc đó không thể xuất hiện
//!   trong 10 giây đầu chuỗi) ở khung xem thử; pass cuối `pre_scale` khớp lại
//!   ĐÚNG khung preset trước khi vẽ overlay → overlay giống hệt bản xuất, chỉ
//!   co lại một lần ở bước cuối (`PassTweaks::out_size`).
//! - **Audio**: nhiều file / trim → `merge_audios`; phụ đề tự động → ASR chỉ
//!   trên đoạn cửa sổ rồi dời mốc về timeline bài; nhạc nền → `mix_audio` với
//!   `MixWindow` (nhạc nền dời đúng pha của bài).
//! - **Không vào kho video**: file nằm trong thư mục job, tự xoá sau
//!   [`PREVIEW_TTL_SECS`] giây hoặc khi UI đóng hộp xem (`DELETE /api/jobs/{id}`).
//!   Theo dõi / huỷ dùng lại job hiện có (`/api/jobs/{id}`, `/cancel`).
//!
//! Hàm thuần có unit test; phần chạy ffmpeg chỉ nối các hàm của pipeline xuất.

use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::encoder::VideoEncoder;
use crate::ffmpeg::{self, AudioSegment, MixWindow, PassTweaks};
use crate::jobs::{
    self, AudioOptions, ChainOpts, ChildPart, ClipInfo, JobOptions, JobStatus, JobStore, PresetError, Uploads,
};
use crate::presets::{Registry, RenderTarget};
use crate::subtitle::Cue;
use crate::textover::{FrameCtx, OverlaySpec};

/// Độ dài bản xem thử (giây).
pub const PREVIEW_SECONDS: f64 = 10.0;
/// Cạnh dài khung hình bản xem thử (px); cạnh kia theo tỉ lệ preset.
pub const PREVIEW_LONG_EDGE: u32 = 540;
/// File tạm tự xoá sau bao lâu (giây) — kể cả khi UI không đóng hộp xem.
pub const PREVIEW_TTL_SECS: u64 = 600;
/// Mỗi clip chỉ chuẩn hoá bấy nhiêu giây đầu: cửa sổ + 1 giây dư.
pub const PREVIEW_CLIP_HEAD: f64 = PREVIEW_SECONDS + 1.0;
/// Nhãn của job con bản xem thử (UI hiện trong hộp xem).
pub const PREVIEW_LABEL: &str = "Bản xem thử 10 giây";
/// Dưới mốc này (giây) không render — audio quá ngắn.
const PREVIEW_MIN_LEN: f64 = 0.5;

// ---------------------------------------------------------------------------
// Hàm thuần (có unit test)
// ---------------------------------------------------------------------------

/// Khung hình bản xem thử: giữ tỉ lệ `width:height`, cạnh dài = `long_edge`,
/// hai cạnh chẵn (yuv420p). Thuần.
pub fn preview_frame(width: u32, height: u32, long_edge: u32) -> (u32, u32) {
    let w = width.max(2) as f64;
    let h = height.max(2) as f64;
    let k = long_edge.max(2) as f64 / w.max(h);
    let even = |v: f64| -> u32 {
        let n = (v.round() as i64).max(2);
        (n - n % 2) as u32
    };
    (even(w * k), even(h * k))
}

/// Cửa sổ xem thử `(start, len)` trên timeline audio gốc: từ `start_sec`
/// (kẹp ≥ 0), dài tối đa `len`; gần cuối bài thì lùi cửa sổ lại cho đủ `len`
/// (xem thử cuối bài); bài ngắn hơn `len` thì cả bài từ đầu. Thuần.
pub fn preview_window(start_sec: f64, duration: f64, len: f64) -> (f64, f64) {
    let dur = if duration.is_finite() { duration.max(0.0) } else { 0.0 };
    let len = if len.is_finite() { len.max(0.0) } else { 0.0 };
    if dur <= len {
        return (0.0, dur);
    }
    let start = if start_sec.is_finite() { start_sec.max(0.0) } else { 0.0 };
    (start.min(dur - len), len)
}

/// Cửa sổ có chạm cuối bài không (để giữ fade-out cuối bài thay vì fade cắt).
pub fn window_reaches_end(start: f64, len: f64, duration: f64) -> bool {
    start + len >= duration - 0.05
}

/// Kích thước HIỂN THỊ của clip (rotation 90/270 → đảo cạnh); không đo được
/// → 1080×1920.
pub fn display_size(width: Option<u32>, height: Option<u32>, rotation: i32) -> (u32, u32) {
    let (w, h) = match (width, height) {
        (Some(w), Some(h)) if w > 0 && h > 0 => (w, h),
        _ => (1080, 1920),
    };
    if matches!(rotation.rem_euclid(360), 90 | 270) {
        (h, w)
    } else {
        (w, h)
    }
}

/// Tên file tạm: `xem_thu_<preset_id>.mp4` — id được làm sạch (chỉ giữ
/// `[A-Za-z0-9_-]`, khác → `_`) để không lọt ký tự lạ vào tên file.
pub fn preview_filename(preset_id: &str) -> String {
    let clean: String = preset_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .collect();
    let stem = clean.trim_matches('_');
    format!("xem_thu_{}.mp4", if stem.is_empty() { "preset" } else { stem })
}

/// Pha nhạc nền tại giây `start` của bài: nhạc nền lặp vô hạn từ đầu bài nên
/// lúc đó nó đang phát vị trí `start % bgm_len`. Không biết độ dài → từ đầu.
pub fn bgm_phase(bgm_len: f64, start: f64) -> f64 {
    if !(bgm_len.is_finite() && bgm_len > 0.0 && start.is_finite()) {
        return 0.0;
    }
    let p = start.max(0.0) % bgm_len;
    // Lỗi làm tròn: 60.0 % 60.0 có thể ra 59.999… — coi là 0.
    if p + 1e-6 >= bgm_len {
        0.0
    } else {
        p
    }
}

/// Args cắt đoạn `[start, start+len)` của audio ra WAV 16k mono — input cho
/// ASR phụ đề tự động của bản xem thử (chỉ nhận diện đúng đoạn cần xem).
pub fn window_audio_args(audio: &Path, out: &Path, start: f64, len: f64) -> Vec<String> {
    vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-ss".into(),
        format!("{:.3}", start.max(0.0)),
        "-t".into(),
        format!("{:.3}", len.max(0.0)),
        "-i".into(),
        audio.to_string_lossy().into_owned(),
        "-vn".into(),
        "-ac".into(),
        "1".into(),
        "-ar".into(),
        "16000".into(),
        "-c:a".into(),
        "pcm_s16le".into(),
        "-y".into(),
        out.to_string_lossy().into_owned(),
    ]
}

/// Danh sách câu → văn bản SRT (số thứ tự + `HH:MM:SS,mmm`), thuần.
pub fn cues_to_srt(cues: &[Cue]) -> String {
    let mut s = String::new();
    for (i, c) in cues.iter().enumerate() {
        s.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            i + 1,
            crate::subtitle::srt_time(c.start),
            crate::subtitle::srt_time(c.end),
            c.text.trim()
        ));
    }
    s
}

/// Kế hoạch render một bản xem thử — hàm thuần để test riêng.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PreviewPlan {
    /// Mốc bắt đầu trên timeline audio gốc (giây).
    pub start: f64,
    /// Độ dài bản xem thử (≤ 10 giây; ngắn hơn khi bài ngắn).
    pub len: f64,
    /// Độ dài output của BẢN XUẤT (min(audio, giới hạn preset)) — thanh tiến
    /// độ và mốc kết thúc chữ tính theo đúng số này.
    pub out_duration: f64,
    /// Mốc đọc trên file audio của pass cuối: = `start`, hoặc 0 khi audio đã
    /// được trộn riêng cho cửa sổ (bản trộn bắt đầu từ `start`).
    pub audio_start: f64,
    /// M2: pha video nền của cửa sổ (giây trong chu kỳ lặp của chuỗi bản xem
    /// thử) khi xem thử từ một phần chia với "nền nối tiếp". 0 = từ đầu chuỗi.
    pub video_seek: f64,
    /// Cửa sổ chạm cuối bài → giữ fade-out cuối bài, không fade cắt.
    pub reaches_end: bool,
    /// Khung hình bản xem thử (hai cạnh chẵn).
    pub width: u32,
    pub height: u32,
}

impl PreviewPlan {
    pub fn new(start_sec: f64, audio_duration: f64, max_duration_sec: Option<u64>, frame: (u32, u32)) -> Self {
        let out_duration = ffmpeg::out_duration(audio_duration, max_duration_sec);
        let (start, len) = preview_window(start_sec, out_duration, PREVIEW_SECONDS);
        let (width, height) = preview_frame(frame.0, frame.1, PREVIEW_LONG_EDGE);
        Self {
            start,
            len,
            out_duration,
            audio_start: start,
            video_seek: 0.0,
            reaches_end: window_reaches_end(start, len, out_duration),
            width,
            height,
        }
    }

    /// Cửa sổ dùng bản trộn riêng (nhạc nền) → pass cuối đọc từ đầu file trộn.
    pub fn with_window_mix(mut self) -> Self {
        self.audio_start = 0.0;
        self
    }

    /// M2: cửa sổ đặt tại đầu phần chia N (video nền đọc từ pha φ của phần).
    pub fn with_video_seek(mut self, seek: f64) -> Self {
        self.video_seek = seek.max(0.0);
        self
    }
}

/// Args pass cuối của bản xem thử — thuần, test đối chiếu với bản xuất:
/// cùng `-ss`/`-t` như một phần chia (B2), cùng `overlay` (chuỗi filter của
/// bản xuất), chỉ khác encoder (`ultrafast`, crf mức "fast"), bước co khung
/// hình cuối cùng và fade (chỉ cửa sổ chạm cuối bài mới fade-out cuối bài).
#[allow(clippy::too_many_arguments)]
pub fn preview_final_args(
    chain: &Path,
    audio: &Path,
    output: &Path,
    audio_duration: f64,
    max_duration_sec: Option<u64>,
    base: &AudioOptions,
    overlay: &OverlaySpec,
    logo: Option<&Path>,
    plan: PreviewPlan,
    encoder: VideoEncoder,
) -> Vec<String> {
    let opts = AudioOptions {
        encoder: encoder.name().into(),
        quality: "fast".into(),
        // Co khung hình buộc re-encode nên fast_mode không có tác dụng — tắt hẳn.
        fast_mode: false,
        fade_out: if plan.reaches_end { base.fade_out } else { 0.0 },
        volume: base.volume,
    };
    let segment = AudioSegment::new(
        plan.audio_start,
        plan.audio_start + plan.len,
        plan.start <= 0.0,
        plan.reaches_end,
    )
    .with_video_seek(plan.video_seek);
    let tweaks = PassTweaks { x264_preset: Some("ultrafast"), out_size: Some((plan.width, plan.height)) };
    // M3: ảnh nền thẻ tiêu đề của phần đang xem thử (đúng thiết kế bản xuất).
    let card_image = overlay.part_card.as_ref().and_then(|c| c.image.as_deref()).map(|img| (img, plan.len));
    ffmpeg::build_final_args_tweaked(
        chain,
        audio,
        output,
        audio_duration,
        max_duration_sec,
        &opts,
        overlay,
        logo,
        Some(segment),
        tweaks,
        card_image,
    )
}

fn preset_msg(e: PresetError) -> String {
    match e {
        PresetError::Fatal(m) | PresetError::Preset(m) => m,
        PresetError::Cancelled => String::new(),
    }
}

/// Nhãn tag của các file phụ (ASS/text) — không trùng với file của bản xuất.
fn preview_tag(preset_id: &str) -> String {
    format!("fit_xemthu_{}", preset_id.replace(['-', '.'], "_"))
}

// ---------------------------------------------------------------------------
// Chạy bản xem thử (task nền, gọi từ route POST /api/preview)
// ---------------------------------------------------------------------------

/// Render bản xem thử 10 giây cho một preset. `start_sec` = mốc bắt đầu trên
/// audio gốc (người dùng nhập); `target` = preset đang chọn. Job đã có một job
/// con (khoá = preset_id) từ route — ở đây chỉ chạy pipeline rồi đánh dấu xong.
/// Không lưu vào kho video (`drain_preset_results` không được gọi).
#[allow(clippy::too_many_arguments)]
pub async fn run_preview(
    store: JobStore,
    registry: Registry,
    job_id: Uuid,
    options: JobOptions,
    mut uploads: Uploads,
    video_paths: Vec<PathBuf>,
    audio_paths: Vec<PathBuf>,
    start_sec: f64,
    target: RenderTarget,
) {
    let job_dir = jobs::job_dir_abs(&job_id);
    let tid = target.preset_id.clone();
    let keys: Vec<String> = vec![tid.clone()];
    // Chỉ để dùng chung chữ ký `build_common_chain` — bước 9 dọn theo thư mục.
    let mut intermediates: Vec<PathBuf> = Vec::new();
    let encoder = options.audio().video_encoder();

    // Tự xoá sau TTL: job còn chạy thì huỷ (kill ffmpeg) rồi gỡ khỏi store + dọn.
    {
        let store = store.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(PREVIEW_TTL_SECS)).await;
            store.cancel(&job_id).await;
            if let Some(dir) = store.remove(&job_id).await {
                tracing::info!(job = %job_id, "Bản xem thử hết hạn {} giây — đã xoá file tạm", PREVIEW_TTL_SECS);
                let _ = tokio::fs::remove_dir_all(dir).await;
            }
        });
    }
    tracing::info!(job = %job_id, preset = %tid, start_sec, encoder = %encoder.name(), "Bản xem thử 10 giây bắt đầu");

    // Chữ overlay + watermark text → file text sạch cho drawtext (`textfile=`).
    let overlay_text_path = job_dir.join("overlay_text.txt");
    if options.text.active() {
        if let Err(e) = std::fs::write(&overlay_text_path, &options.text.content) {
            jobs::fail(&store, &job_id, &format!("Không ghi được file text overlay: {e}")).await;
            return;
        }
    }
    let wm_text_path = job_dir.join("watermark_text.txt");
    if options.watermark.active_text() {
        if let Err(e) = std::fs::write(&wm_text_path, options.watermark.channel_name.trim()) {
            jobs::fail(&store, &job_id, &format!("Không ghi được file text watermark: {e}")).await;
            return;
        }
    }

    // 1. Probe từng file audio (như run_job) → độ dài GỐC cho trim.
    let mut audio_durations: Vec<f64> = Vec::with_capacity(audio_paths.len());
    let mut cached_info = None;
    for (i, p) in audio_paths.iter().enumerate() {
        match ffmpeg::probe(p).await {
            Ok(info) if info.has_audio && info.duration > 0.0 => {
                audio_durations.push(info.duration);
                if audio_paths.len() == 1 && options.audio_trim.is_empty() {
                    cached_info = Some(info);
                }
            }
            Ok(_) => {
                jobs::fail(&store, &job_id, &format!("File audio thứ {} không chứa stream audio hợp lệ.", i + 1)).await;
                return;
            }
            Err(e) => {
                jobs::fail(&store, &job_id, &format!("Không đọc được file audio thứ {}: {e:#}", i + 1)).await;
                return;
            }
        }
    }
    if store.was_cancelled(&job_id).await {
        return;
    }
    let parent_token = CancellationToken::new();
    store.update(&job_id, |j| {
        if j.status != JobStatus::Cancelled {
            j.cancel = Some(parent_token.clone());
            j.status = JobStatus::Running;
        }
    }).await;
    if store.was_cancelled(&job_id).await {
        return;
    }
    store.mark_child_running(&job_id, &tid).await;

    // 1b. Nhiều file / có trim → ghép thành MỘT file (đúng timeline của bản xuất).
    let has_trim = options.audio_trim.iter().any(|t| t.index < audio_paths.len());
    let mut audio_path: PathBuf = if audio_paths.len() > 1 || has_trim {
        match jobs::merge_audios(&audio_paths, &options.audio_trim, &audio_durations, &job_dir, &parent_token, &options.audio_intermediate).await {
            Ok(p) => p,
            Err(PresetError::Cancelled) => return,
            Err(e) => {
                jobs::fail(&store, &job_id, &preset_msg(e)).await;
                return;
            }
        }
    } else {
        audio_paths[0].clone()
    };
    let info = match cached_info {
        Some(info) => Ok(info),
        None => ffmpeg::probe(&audio_path).await,
    };
    let audio_info = match info {
        Ok(info) => info,
        Err(e) => {
            jobs::fail(&store, &job_id, &format!("Không đọc được file audio: {e:#}")).await;
            return;
        }
    };
    if !audio_info.has_audio || audio_info.duration <= 0.0 {
        jobs::fail(&store, &job_id, "File audio không chứa stream audio hợp lệ (duration <= 0).").await;
        return;
    }
    let audio_duration = audio_info.duration;

    // 2. Probe clip video (route đã loại preset audio_only).
    let mut clips: Vec<ClipInfo> = Vec::new();
    for (i, path) in video_paths.iter().enumerate() {
        match ffmpeg::probe(path).await {
            Ok(info) if info.has_video => clips.push(ClipInfo {
                path: path.clone(),
                duration: info.duration,
                width: info.width,
                height: info.height,
                rotation: info.rotation,
            }),
            Ok(_) => {
                jobs::fail(&store, &job_id, &format!("File video thứ {} không chứa stream video.", i + 1)).await;
                return;
            }
            Err(e) => {
                jobs::fail(&store, &job_id, &format!("Không đọc được file video thứ {}: {e:#}", i + 1)).await;
                return;
            }
        }
    }
    if let Some(msg) = jobs::original_size_mismatch(std::slice::from_ref(&target), &clips) {
        jobs::fail(&store, &job_id, &msg).await;
        return;
    }

    // 3. Khung preset + kế hoạch cửa sổ.
    //    Preset "giữ nguyên gốc" → khung = kích thước hiển thị của clip đầu.
    let (fw, fh) = match (target.width, target.height) {
        (Some(w), Some(h)) if w > 0 && h > 0 => (w, h),
        _ => display_size(clips[0].width, clips[0].height, clips[0].rotation),
    };
    let frame = FrameCtx::new(fw, fh, jobs::registry_safe(&registry, &tid));
    // Bản xem thử không phải "phần i/n" → tắt nhãn chia phần.
    let mut popts = options.clone();
    popts.split.label_enabled = false;

    // M2: "Xem thử từ phần N" — đặt cửa sổ vào ĐẦU phần N theo đúng kế hoạch
    // chia của bản xuất (cùng plan_splits + dò im lặng + điểm kéo tay). Phần
    // không tồn tại → lỗi rõ ràng, không lùi về 0 âm thầm.
    let mut pv_part: Option<(usize, usize)> = None;
    let start_sec = match options.preview.part.filter(|n| *n >= 1) {
        Some(n) => {
            let plans = jobs::plan_splits_for_job(
                &store,
                &job_id,
                &options,
                std::slice::from_ref(&target),
                &audio_path,
                audio_duration,
                &parent_token,
            )
            .await;
            // M3: xem thử phần N → thẻ tiêu đề của ĐÚNG phần N (index/total thật).
            let spans = plans.get(&target.preset_id).cloned().unwrap_or_default();
            pv_part = Some((n.min(spans.len().max(1)), spans.len().max(n)));
            match spans.get(n - 1) {
                Some((s, _e)) => *s,
                None => {
                    jobs::fail(
                        &store,
                        &job_id,
                        &format!(
                            "Không xem thử được phần {n}: preset \"{}\" không chia phần (audio chưa vượt giới hạn hoặc ít hơn {n} phần).",
                            target.preset_id
                        ),
                    )
                    .await;
                    return;
                }
            }
        }
        None => start_sec,
    };
    // M2: xem thử TỪ MỘT PHẦN — mốc cửa sổ nằm giữa bài nên tham chiếu là TOÀN
    // BỘ audio (không kẹp theo min(audio, giới hạn) vì phần k nằm giữa bài,
    // kẹp theo giới hạn sẽ kéo start về 0 và mất đúng pha nền/nhạc).
    let mut plan = if options.preview.part.is_some() {
        PreviewPlan::new(start_sec, audio_duration, None, (fw, fh))
    } else {
        PreviewPlan::new(start_sec, audio_duration, target.max_duration_sec, (fw, fh))
    };
    if plan.len < PREVIEW_MIN_LEN {
        jobs::fail(
            &store,
            &job_id,
            &format!("Audio chỉ dài {audio_duration:.1}s — quá ngắn để xem thử (cần ≥ {PREVIEW_MIN_LEN}s)."),
        )
        .await;
        return;
    }

    // 4. Phụ đề tự động: ASR chỉ trên đoạn cửa sổ (nhanh), rồi dời mốc câu về
    //    timeline bài — build_overlay_spec (part.start) dời ngược lại đúng như
    //    một phần chia. Lỗi không làm chết bản xem thử — chỉ bỏ phụ đề.
    if options.subtitle.active() && options.subtitle.auto && uploads.subtitle.is_none() {
        if parent_token.is_cancelled() {
            return;
        }
        tracing::info!(job = %job_id, "Bản xem thử: sinh phụ đề tự động trên đoạn {:?}s", plan.len);
        let win_wav = job_dir.join("radio_xem_thu.wav");
        let args = window_audio_args(&audio_path, &win_wav, plan.start, plan.len);
        let cut = match ffmpeg::run_ffmpeg(&args, parent_token.clone(), |_| {}).await {
            Ok(o) if o.success => Ok(()),
            Ok(o) if o.cancelled => Err(String::new()),
            Ok(o) => Err(o.stderr_tail.join("\n")),
            Err(e) => Err(format!("{e:#}")),
        };
        match cut {
            Err(_) if store.was_cancelled(&job_id).await => return,
            Err(e) => tracing::warn!(job = %job_id, "Bản xem thử: cắt đoạn audio cho ASR lỗi: {e}"),
            Ok(()) => match jobs::generate_srt_auto(&win_wav, plan.len, &jobs::asr_render_opts(&options.subtitle), &parent_token).await {
                Ok(srt) => {
                    match shift_srt_file(&srt, plan.start).await {
                        Ok(p) => uploads.subtitle = Some(p),
                        Err(e) => tracing::warn!(job = %job_id, "Bản xem thử: dời mốc phụ đề lỗi: {e}"),
                    }
                }
                Err(msg) => {
                    tracing::warn!(job = %job_id, "Bản xem thử: ASR phụ đề lỗi: {msg}");
                    if !store.was_cancelled(&job_id).await {
                        store
                            .update(&job_id, |j| {
                                let note = format!("Phụ đề tự động lỗi ({msg}) — bản xem thử không kèm phụ đề.");
                                if !j.notes.contains(&note) {
                                    j.notes.push(note);
                                }
                            })
                            .await;
                    }
                }
            },
        }
        let _ = tokio::fs::remove_file(&win_wav).await;
        if parent_token.is_cancelled() {
            return;
        }
    }

    // 5. Nhạc nền / ducking / loudnorm: chỉ trộn cửa sổ (nhạc nền dời đúng pha).
    let mut mixed = false;
    if options.mix.needed(uploads.bgm.is_some()) {
        let bgm_len = match uploads.bgm.as_deref().filter(|_| options.mix.bgm_volume > 0.0) {
            Some(b) => ffmpeg::probe(b).await.map(|i| i.duration).unwrap_or(0.0),
            None => 0.0,
        };
        let window = MixWindow { start: plan.start, len: plan.len, bgm_offset: Some(bgm_phase(bgm_len, plan.start)) };
        match jobs::mix_audio(
            &store,
            &job_id,
            &audio_path,
            uploads.bgm.as_deref(),
            audio_duration,
            &options.mix,
            options.audio().volume,
            &job_dir,
            &parent_token,
            Some(window),
        )
        .await
        {
            Ok(p) => {
                // Bản trộn phải đúng độ dài cửa sổ (±0.5s) — lệch là lỗi, không âm thầm cắt.
                match ffmpeg::probe(&p).await {
                    Ok(info) if info.has_audio && (info.duration - plan.len).abs() <= 0.5 => {}
                    Ok(info) => {
                        jobs::fail(
                            &store,
                            &job_id,
                            &format!("Bản trộn nhạc nền có độ dài {:.2}s khác với cửa sổ xem thử {:.2}s.", info.duration, plan.len),
                        )
                        .await;
                        return;
                    }
                    Err(e) => {
                        jobs::fail(&store, &job_id, &format!("Không đọc được bản trộn nhạc nền: {e:#}")).await;
                        return;
                    }
                }
                audio_path = p;
                mixed = true;
                plan = plan.with_window_mix();
            }
            Err(PresetError::Cancelled) => return,
            Err(e) => {
                jobs::fail(&store, &job_id, &preset_msg(e)).await;
                return;
            }
        }
    }

    // 6. Chuỗi video: đúng build_common_chain của bản xuất, nhưng chỉ 11 giây
    //    đầu mỗi clip + libx264 ultrafast, ở khung xem thử.
    let chain_path = match jobs::build_common_chain(
        &store,
        &job_id,
        &clips,
        (plan.width, plan.height),
        target.fps,
        options.fit_mode,
        &popts,
        &job_dir,
        &keys,
        &mut intermediates,
        ChainOpts { max_clip_len: Some(PREVIEW_CLIP_HEAD), x264_preset: Some("ultrafast") },
    )
    .await
    {
        Ok(p) => p,
        Err(PresetError::Cancelled) => return,
        Err(e) => {
            jobs::fail(&store, &job_id, &preset_msg(e)).await;
            return;
        }
    };
    let chain_dur = ffmpeg::probe(&chain_path).await.map(|i| i.duration).unwrap_or(0.0);

    // 6b. Loop mượt (B4): bản xuất phải lặp chuỗi → dựng đúng "đơn vị lặp" U
    //     như bản xuất (video bắt đầu từ đầu U, trùng khớp với bản xuất).
    let (chain_path, final_base) = if ffmpeg::needs_loop(chain_dur, plan.out_duration) {
        match ffmpeg::loop_crossfade_sec(chain_dur, options.loop_crossfade_sec) {
            Some(f) => {
                let unit = job_dir.join("loop_unit_xem_thu.mp4");
                let args = ffmpeg::build_loop_unit_args(&chain_path, &unit, chain_dur, f, target.fps);
                if let Err(e) = jobs::run_step(
                    &store,
                    &job_id,
                    &keys,
                    "bản xem thử: đơn vị lặp crossfade",
                    args,
                    |frac| 45.0 + frac * 4.0, // 45–49%
                    chain_dur - f,
                )
                .await
                {
                    match e {
                        PresetError::Cancelled => return,
                        other => {
                            jobs::fail(&store, &job_id, &preset_msg(other)).await;
                            return;
                        }
                    }
                }
                (unit, 49.0)
            }
            None => (chain_path, 45.0),
        }
    } else {
        (chain_path, 45.0)
    };

    // M2: nền nối tiếp — cửa sổ xem thử đọc chuỗi/đơn vị lặp từ pha φ = mốc
    // cửa sổ mod U (U = chuỗi bản xem thử trừ crossfade khi áp dụng), đúng
    // vị trí trong chu kỳ như bản xuất tại điểm đó. Tắt tuỳ chọn → từ đầu.
    if options.split.continuous_background {
        let unit_len = ffmpeg::loop_crossfade_sec(chain_dur, options.loop_crossfade_sec)
            .map_or(chain_dur, |f| chain_dur - f);
        plan = plan.with_video_seek(ffmpeg::video_phase(plan.start, unit_len, target.fps));
    }

    // 7. Overlay ĐÚNG như bản xuất (cùng FrameCtx khung preset, cùng filter
    //    khớp khung, timeline = audio gốc dời theo mốc cửa sổ) → chỉ khác: thanh
    //    tiến độ tính trên độ dài bản xuất và bắt đầu từ mốc cửa sổ.
    let tag = preview_tag(&tid);
    let (pi, pt) = pv_part.unwrap_or((1, 1));
    let part = ChildPart { index: pi, total: pt, start: plan.start, end: plan.start + plan.len };
    let mut overlay = match jobs::build_overlay_spec(
        &popts,
        &uploads,
        &frame,
        &wm_text_path,
        &job_dir,
        &tag,
        plan.out_duration - plan.start,
        plan.out_duration,
        Some(&part),
    )
    .await
    {
        Ok(o) => o,
        Err(e) => {
            jobs::fail(&store, &job_id, &e).await;
            return;
        }
    };
    overlay.pre_scale = Some(ffmpeg::build_fit_filter(fw, fh, options.fit_mode, &tag));
    if let Some(p) = overlay.progress.as_mut() {
        p.duration = plan.out_duration;
        p.offset = plan.start;
    }

    // 8. Pass cuối (có tự thử lại libx264 nếu encoder GPU lỗi — run_final_pass).
    let out_final = job_dir.join(preview_filename(&tid));
    let base_opts = AudioOptions { volume: if mixed { 100.0 } else { options.audio().volume }, ..options.audio() };
    tracing::info!(job = %job_id, preset = %tid, encoder = %encoder.name(), "Bản xem thử: pass cuối bắt đầu");
    let res = jobs::run_final_pass(
        &store,
        &job_id,
        &tid,
        "bản xem thử: hoàn thiện",
        encoder,
        final_base,
        plan.len,
        |enc| {
            preview_final_args(
                &chain_path,
                &audio_path,
                &out_final,
                audio_duration,
                target.max_duration_sec,
                &base_opts,
                &overlay,
                uploads.logo.as_deref(),
                plan,
                enc,
            )
        },
    )
    .await;
    match res {
        Ok(()) => {}
        Err(PresetError::Cancelled) => return,
        Err(e) => {
            jobs::fail(&store, &job_id, &preset_msg(e)).await;
            return;
        }
    }
    match ffmpeg::probe(&out_final).await {
        Ok(info) if info.has_video && info.duration > 0.0 => {}
        _ if store.was_cancelled(&job_id).await => return,
        _ => {
            jobs::fail(&store, &job_id, "Bản xem thử lỗi: file kết quả không hợp lệ.").await;
            return;
        }
    }

    // 9. Dọn mọi file khác trong thư mục job (input, file trung gian) — chỉ
    //    giữ file xem thử đến khi hết hạn (TTL) hoặc UI đóng hộp xem.
    if let Ok(mut rd) = tokio::fs::read_dir(&job_dir).await {
        while let Ok(Some(e)) = rd.next_entry().await {
            let p = e.path();
            if p != out_final {
                let _ = tokio::fs::remove_file(&p).await;
            }
        }
    }
    let filename = out_final.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    store
        .update_child(&job_id, &tid, |c| {
            c.status = JobStatus::Done;
            c.progress = 100.0;
            c.filename = Some(filename.clone());
        })
        .await;
    store.finish(&job_id).await;
    tracing::info!(job = %job_id, preset = %tid, "Bản xem thử xong (tự xoá sau {} giây)", PREVIEW_TTL_SECS);
}

/// Dời mọi câu của file SRT thêm `offset` giây (của cửa sổ → của bài), ghi đè
/// lại chính file đó. Trả về đường dẫn file.
async fn shift_srt_file(path: &Path, offset: f64) -> Result<PathBuf, String> {
    let raw = tokio::fs::read_to_string(path).await.map_err(|e| format!("không đọc được SRT: {e}"))?;
    let mut cues = crate::subtitle::parse_srt(&raw).map_err(|e| format!("SRT không hợp lệ: {e}"))?;
    for c in &mut cues {
        c.start += offset;
        c.end += offset;
    }
    tokio::fs::write(path, cues_to_srt(&cues)).await.map_err(|e| format!("không ghi được SRT: {e}"))?;
    Ok(path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame() -> FrameCtx {
        FrameCtx::new(1080, 1920, None)
    }

    /// Cạnh dài đúng 540, giữ tỉ lệ, hai cạnh chẵn.
    #[test]
    fn preview_frame_theo_ti_le_preset() {
        assert_eq!(preview_frame(1080, 1920, 540), (304, 540));
        assert_eq!(preview_frame(1920, 1080, 540), (540, 304));
        assert_eq!(preview_frame(1080, 1350, 540), (432, 540));
        assert_eq!(preview_frame(720, 1280, 540), (304, 540));
        assert_eq!(preview_frame(1080, 1080, 540), (540, 540));
        for (w, h) in [preview_frame(1001, 2003, 540), preview_frame(333, 777, 540)] {
            assert_eq!(w % 2, 0, "{w} lẻ");
            assert_eq!(h % 2, 0, "{h} lẻ");
            assert_eq!(w.max(h), 540);
        }
    }

    /// Cửa sổ: từ mốc nhập, lùi lại khi gần cuối bài, cả bài khi bài ngắn.
    #[test]
    fn preview_window_kemp_va_lui_cuoi_bai() {
        assert_eq!(preview_window(0.0, 120.0, 10.0), (0.0, 10.0));
        assert_eq!(preview_window(45.0, 120.0, 10.0), (45.0, 10.0));
        assert_eq!(preview_window(118.0, 120.0, 10.0), (110.0, 10.0));
        assert_eq!(preview_window(500.0, 120.0, 10.0), (110.0, 10.0));
        assert_eq!(preview_window(-5.0, 120.0, 10.0), (0.0, 10.0));
        assert_eq!(preview_window(f64::NAN, 120.0, 10.0), (0.0, 10.0));
        assert_eq!(preview_window(30.0, 6.0, 10.0), (0.0, 6.0));
        assert_eq!(preview_window(30.0, 10.0, 10.0), (0.0, 10.0));
        assert!(!window_reaches_end(45.0, 10.0, 120.0));
        assert!(window_reaches_end(110.0, 10.0, 120.0));
        assert!(window_reaches_end(0.0, 6.0, 6.0));
    }

    #[test]
    fn preview_filename_lam_sach_id_va_kich_thuoc_hien_thi() {
        assert_eq!(preview_filename("tiktok"), "xem_thu_tiktok.mp4");
        assert_eq!(preview_filename("fb feed/4x5"), "xem_thu_fb_feed_4x5.mp4");
        assert_eq!(preview_filename("cp:2592x2592"), "xem_thu_cp_2592x2592.mp4");
        assert_eq!(preview_filename(""), "xem_thu_preset.mp4");
        assert_eq!(display_size(Some(1920), Some(1080), 90), (1080, 1920));
        assert_eq!(display_size(Some(1920), Some(1080), 0), (1920, 1080));
        assert_eq!(display_size(None, None, 0), (1080, 1920));
    }

    /// Nhạc nền lặp vô hạn: tại giây `start` của bài nó đang ở pha start % len.
    #[test]
    fn bgm_phase_theo_vong_lap() {
        assert_eq!(bgm_phase(180.0, 65.0), 65.0);
        assert!((bgm_phase(60.0, 125.0) - 5.0).abs() < 1e-9);
        assert_eq!(bgm_phase(60.0, 60.0), 0.0, "sai số dấu phẩy động không được thành 59.99");
        assert_eq!(bgm_phase(60.0, 0.0), 0.0);
        assert_eq!(bgm_phase(0.0, 125.0), 0.0, "không biết độ dài → từ đầu");
    }

    #[test]
    fn window_audio_args_doc_dung_doan_cho_asr() {
        let s = window_audio_args(Path::new("/job/radio.wav"), Path::new("/job/win.wav"), 45.0, 10.0).join(" ");
        assert_eq!(
            s,
            "-hide_banner -loglevel error -ss 45.000 -t 10.000 -i /job/radio.wav -vn -ac 1 -ar 16000 -c:a pcm_s16le -y /job/win.wav"
        );
    }

    /// Kế hoạch: cửa sổ theo mốc nhập / giới hạn preset / fade cuối bài.
    #[test]
    fn plan_ban_xem_thu() {
        let p = PreviewPlan::new(45.0, 120.0, Some(180), (1080, 1920));
        assert_eq!((p.start, p.len, p.out_duration, p.audio_start), (45.0, 10.0, 120.0, 45.0));
        assert!(!p.reaches_end);
        assert_eq!((p.width, p.height), (304, 540));
        // Bài 7 giây → cả bài, chạm cuối bài.
        let p = PreviewPlan::new(3.0, 7.0, None, (1080, 1920));
        assert_eq!((p.start, p.len), (0.0, 7.0));
        assert!(p.reaches_end);
        // Giới hạn preset 180s < audio 200s → thanh tiến độ theo 180s, cuối bài = 170s.
        let p = PreviewPlan::new(175.0, 200.0, Some(180), (1080, 1920));
        assert_eq!((p.start, p.len, p.out_duration), (170.0, 10.0, 180.0));
        assert!(p.reaches_end);
        // Có bản trộn cửa sổ → pass cuối đọc từ đầu file trộn.
        let p = PreviewPlan::new(45.0, 120.0, None, (1080, 1920)).with_window_mix();
        assert_eq!((p.start, p.audio_start), (45.0, 0.0));
    }

    /// Pass cuối của bản xem thử = pass cuối của bản xuất (cùng `-ss`/`-t`,
    /// cùng chuỗi filter) chỉ khác: co khung ở bước cuối + libx264 ultrafast.
    #[test]
    fn final_args_ban_xem_thu_giong_ban_xuat() {
        let overlay = OverlaySpec {
            chain: vec!["drawtext=textfile='/job/t.txt':fontsize=28".into()],
            pre_scale: Some("scale=1080:1920".into()),
            progress: Some(crate::textover::ProgressSpec::new(&frame(), 120.0, "#39FF14")),
            ..Default::default()
        };
        let base = AudioOptions { volume: 100.0, fade_out: 2.0, fast_mode: false, quality: "balanced".into(), encoder: Default::default() };
        let plan = PreviewPlan::new(45.0, 120.0, Some(180), (1080, 1920));
        let export = ffmpeg::build_final_args_with_segment(
            Path::new("/job/chain.mp4"),
            Path::new("/job/radio.wav"),
            Path::new("/job/out.mp4"),
            120.0,
            Some(180),
            &base,
            &overlay,
            None,
            Some(AudioSegment::new(45.0, 55.0, true, true)),
            None,
        );
        let preview = preview_final_args(
            Path::new("/job/chain.mp4"),
            Path::new("/job/radio.wav"),
            Path::new("/job/xem_thu_tiktok.mp4"),
            120.0,
            Some(180),
            &base,
            &overlay,
            None,
            plan,
            VideoEncoder::Libx264,
        );
        let fc = |a: &[String]| a.iter().position(|x| x == "-filter_complex").map(|i| a[i + 1].clone()).unwrap_or_default();
        let (e_fc, p_fc) = (fc(&export), fc(&preview));
        // Nhãn [vout] được giữ nguyên rồi mới nối bước co khung (ffmpeg cần vậy).
        assert_eq!(p_fc, format!("{e_fc};[vout]scale=304:540[vprev]"), "filter_complex của bản xem thử = bản xuất + co khung");
        // Thanh tiến trình vẽ đúng vị trí preset 1080×1920 (y=1910) theo đúng thời lượng bài (t/120).
        assert!(p_fc.contains("overlay=x='-1080+1080*t/120':y=1910"), "{p_fc}");
        assert!(preview.windows(2).any(|w| w[0] == "-map" && w[1] == "[vprev]"));
        let ps = preview.join(" ");
        assert!(ps.contains("-ss 45.000 -i /job/radio.wav"), "{ps}");
        assert!(ps.contains("-c:v libx264 -preset ultrafast -crf 26 -pix_fmt yuv420p"), "{ps}");
        assert!(!ps.contains("-c:v copy"));
        assert!(ps.ends_with("-t 10.000000 -movflags +faststart -y /job/xem_thu_tiktok.mp4"), "{ps}");
        // Giữa bài: fade-in đầu cửa sổ + fade cắt cuối cửa sổ, KHÔNG fade-out cuối bài (2s).
        let af = |a: &[String]| a.iter().position(|x| x == "-af").map(|i| a[i + 1].clone()).unwrap_or_default();
        assert!(af(&preview).contains("afade=t=in:st=0:d=0.150"), "{}", af(&preview));
        assert!(af(&preview).contains("afade=t=out:st=9.700:d=0.300"), "{}", af(&preview));
        assert!(!af(&preview).contains("d=2.000"), "giữa bài không được fade-out 2s cuối bài: {}", af(&preview));
        // Cửa sổ chạm cuối bài → giữ đúng fade-out cuối bài như bản xuất, không fade cắt.
        let plan = PreviewPlan::new(0.0, 7.0, None, (1080, 1920));
        let preview = preview_final_args(
            Path::new("/job/chain.mp4"),
            Path::new("/job/radio.wav"),
            Path::new("/job/xem_thu.mp4"),
            7.0,
            None,
            &base,
            &overlay,
            None,
            plan,
            VideoEncoder::Libx264,
        );
        let a = af(&preview);
        assert!(a.contains("afade=t=out:st=5.000:d=2.000"), "{a}");
        assert!(!a.contains("d=0.300") && !a.contains("afade=t=in"), "{a}");
        // Encoder GPU của job vẫn được dùng (fallback do run_final_pass lo).
        let plan = PreviewPlan::new(45.0, 120.0, Some(180), (1080, 1920));
        let nv = preview_final_args(
            Path::new("/job/chain.mp4"),
            Path::new("/job/radio.wav"),
            Path::new("/job/x.mp4"),
            120.0,
            None,
            &base,
            &overlay,
            None,
            plan,
            VideoEncoder::H264Nvenc,
        );
        let s = nv.join(" ");
        assert!(s.contains("-c:v h264_nvenc -preset p1 -rc vbr -cq 28 -b:v 0 -pix_fmt yuv420p"), "{s}");
    }

    #[test]
    fn cues_to_srt_dung_dinh_dang() {
        let s = cues_to_srt(&[Cue { start: 45.0, end: 48.5, text: " Xin chào ".into() }]);
        assert_eq!(s, "1\n00:00:45,000 --> 00:00:48,500\nXin chào\n\n");
        assert_eq!(preview_tag("fb.feed-4x5"), "fit_xemthu_fb_feed_4x5");
    }
}

#[cfg(test)]
mod m2_tests {
    use super::*;

    #[test]
    fn preview_plan_giu_pha_video() {
        let mut p = PreviewPlan::new(0.0, 120.0, None, (1080, 1920));
        assert_eq!(p.video_seek, 0.0, "mặc định từ đầu chuỗi");
        p = p.with_video_seek(3.25);
        assert_eq!(p.video_seek, 3.25);
        assert!((p.start - 0.0).abs() < 1e-9, "pha không đổi mốc cửa sổ");
        // seek âm bị kẹp về 0.
        assert_eq!(p.with_video_seek(-1.0).video_seek, 0.0);
    }

    #[test]
    fn preview_final_args_do_pha_video_truoc_stream_loop() {
        let plan = PreviewPlan::new(10.0, 120.0, None, (1080, 1920)).with_video_seek(2.5);
        let args = preview_final_args(
            Path::new("/job/chain.mp4"),
            Path::new("/job/audio_mix.wav"),
            Path::new("/job/xem_thu.mp4"),
            120.0,
            None,
            &AudioOptions::default(),
            &OverlaySpec::default(),
            None,
            plan,
            crate::encoder::VideoEncoder::Libx264,
        );
        let s: Vec<&str> = args.iter().map(|x| x.as_str()).collect();
        let ss = s.iter().position(|a| *a == "2.500").expect("thiếu -ss 2.500 của video");
        assert_eq!(s[ss - 1], "-ss", "{s:?}");
        let loop_i = s.iter().position(|a| *a == "-stream_loop").unwrap();
        let chain_i = s.iter().position(|a| *a == "/job/chain.mp4").unwrap();
        assert!(ss < loop_i && loop_i + 3 == chain_i, "-ss φ → -stream_loop -1 -i chain: {s:?}");
        // Audio cửa sổ vẫn đọc từ mốc cửa sổ (10s).
        assert!(s.windows(2).any(|w| w[0] == "-ss" && w[1] == "10.000"), "{s:?}");
    }
}
