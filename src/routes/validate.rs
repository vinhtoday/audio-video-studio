//! Kiểm tra request xuất: giới hạn, đầu vào, chỗ trống đĩa, kế hoạch export,
//! lựa chọn job và encoder.


use std::path::PathBuf;

use axum::extract::{State};

use axum::{Json};
use serde_json::json;

use uuid::Uuid;

use crate::encoder::{self, ChosenEncoder, EncoderChoice};
use crate::error::{AppError, AppResult};

use crate::jobs::{AudioOptions, ChildJob, JobOptions, JobRequest, JobStore, Uploads};
use crate::presets::{Registry};

use super::{AppState, MAX_AUDIO_FILES, MAX_CUTS_PER_PRESET, MAX_PRESETS, MAX_VIDEO_FILES};

/// Kết quả kiểm tra đầu vào — chung cho mọi đường tạo job (multipart, API dự
/// án, CLI headless).
pub(crate) struct CheckedRequest {
    /// Options đã gộp audio, đã kiểm tra khoảng/trim/mẫu tên, đã chọn encoder.
    pub options: JobOptions,
    /// Có chữ/phụ đề/watermark → fast_mode phải tắt (copy không chạy được).
    pub overlay_on: bool,
    pub fast_mode_adjusted: bool,
    /// Encoder video thật sự dùng cho pass cuối (kèm ghi chú nếu rơi về CPU).
    pub chosen: ChosenEncoder,
}

/// Bước 1 của đường tạo job: kiểm tra audio/video/tuỳ chọn và chọn encoder —
/// đúng thứ tự, đúng thông báo như `POST /api/jobs` vẫn làm. Không đọc dung
/// lượng đĩa và không giải preset (hai bước sau).
pub(crate) async fn check_request(store: &JobStore, req: &JobRequest) -> AppResult<CheckedRequest> {
    check_inputs(req)?;
    // Kiểm tra chung với bản xem thử (C3): audio đã gộp, ngày tạo job đã ghi.
    let Validated { mut options, overlay_on, fast_mode_adjusted } =
        validate_job_options(&req.audio_paths, req.options.clone(), &req.uploads).await?;
    // C3: encoder video thật sự theo lựa chọn của người dùng + encoder máy
    // dò thấy (GPU không dùng được → libx264 + ghi chú); pipeline đọc từ
    // `options.audio.encoder`.
    let chosen = resolve_encoder(store, &mut options)?;
    Ok(CheckedRequest { options, overlay_on, fast_mode_adjusted, chosen })
}

/// Quy tắc bắt buộc về số lượng file — chung cho job và cho lúc lưu dự án:
/// 1–16 file audio; cần ít nhất 1 video trừ khi chỉ chọn "Tách âm thanh" (A1).
pub(crate) fn check_inputs(req: &JobRequest) -> AppResult<()> {
    if req.audio_paths.is_empty() {
        return Err(AppError::bad_request("Thiếu file audio (cần ít nhất 1)."));
    }
    if req.audio_paths.len() > MAX_AUDIO_FILES {
        return Err(AppError::bad_request("Tối đa 16 file audio."));
    }
    // K3 (chống lạm dụng): không có trần video thì một request có thể mang
    // hàng nghìn field `videos` (phình bộ nhớ + hàng nghìn ffprobe).
    if req.video_paths.len() > MAX_VIDEO_FILES {
        return Err(AppError::bad_request(format!(
            "Tối đa {} file video mỗi lần xuất.",
            MAX_VIDEO_FILES
        )));
    }
    // A1: chỉ chọn "Tách âm thanh" thì không cần video — bỏ qua bắt buộc.
    let audio_only_job = req
        .options
        .presets
        .iter()
        .all(|c| crate::presets::is_audio_only(&c.id));
    if req.video_paths.is_empty() && !audio_only_job {
        return Err(AppError::bad_request("Thiếu file video (cần ít nhất 1)."));
    }
    Ok(())
}

/// Bit/pixel theo mức chất lượng video (libx264 crf 26 / 23 / 18) — đổi "số
/// điểm ảnh × fps" thành bps để ƯỚC LƯỢNG dung lượng output. Chỉ dùng cho phép
/// ước lượng đĩa, không phải hằng số encoder.
fn bits_per_pixel(quality: &str) -> f64 {
    match quality.trim().to_ascii_lowercase().as_str() {
        "fast" => 0.07,
        "high" => 0.14,
        _ => 0.10,
    }
}

/// Bitrate audio của pass cuối từ chuỗi kiểu "192k" (lỗi → 192k).
fn audio_rate_bps(rate: &str) -> f64 {
    let digits: String = rate.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<f64>().unwrap_or(192.0) * 1000.0
}

/// Ước lượng bitrate video (bps) của một khung ở mức chất lượng của job.
pub(crate) fn video_bitrate_bps(width: u32, height: u32, fps: u32, quality: &str) -> f64 {
    bits_per_pixel(quality) * f64::from(width.max(1)) * f64::from(height.max(1)) * f64::from(fps.max(1))
}

/// Ước lượng chỗ cần cho MỘT dự án (byte) — hai phần riêng để lô nhiều dự án
/// cộng đúng: file ĐÍCH của cả lô cộng dồn, còn file TẠM chỉ cần chừa cho dự án
/// lớn nhất (các dự án chạy lần lượt, file tạm bị dọn sau mỗi dự án).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DiskNeed {
    /// File trung gian của dự án: bản chuẩn hoá + chuỗi ghép (≈ 2× video đầu
    /// vào), đơn vị lặp khi video ngắn hơn audio, bản ghép/trim, bản trộn PCM.
    /// Mất đi khi dự án xong (hoặc lỗi).
    pub temp_bytes: u64,
    /// File output của dự án (mọi preset × mọi phần) — kể cả một bản
    /// `outputs.zip` nữa của server khi `zip`.
    pub output_bytes: u64,
}

impl DiskNeed {
    /// Chỗ cần thiếu cho một dự án chạy một mình: tạm + đích của chính nó.
    pub fn total(&self) -> u64 {
        self.temp_bytes.saturating_add(self.output_bytes)
    }
}

/// Ước lượng đĩa cho một lần xuất (hàm có IO: đo từng file bằng ffprobe).
/// `zip` → server còn nén `outputs.zip` (một bản nữa của mọi output).
pub(crate) async fn estimate_disk_need(
    req: &JobRequest,
    options: &JobOptions,
    registry: &Registry,
    zip: bool,
) -> DiskNeed {
    let quality = options.audio().quality.clone();
    let has_trim = options.audio_trim.iter().any(|t| t.index < req.audio_paths.len());
    let mut video_bytes = 0u64;
    for p in &req.video_paths {
        if let Ok(m) = tokio::fs::metadata(p).await {
            video_bytes += m.len();
        }
    }
    let mut audio_sec = 0.0_f64;
    for (i, p) in req.audio_paths.iter().enumerate() {
        if let Ok(info) = crate::ffmpeg::probe(p).await {
            audio_sec += crate::ffmpeg::trimmed_len(&options.audio_trim, i, info.duration);
        }
    }
    let mut clip_sec = 0.0_f64;
    let mut first_clip: Option<(u32, u32)> = None;
    for p in &req.video_paths {
        if let Ok(info) = crate::ffmpeg::probe(p).await {
            clip_sec += info.duration;
            if first_clip.is_none() {
                first_clip = Some((info.width.unwrap_or(1920), info.height.unwrap_or(1080)));
            }
        }
    }
    let has_bgm = req.uploads.bgm.is_some();
    // ---- File tạm: chuẩn hoá + chuỗi ghép (≈ 2× video đầu vào), thêm một bản
    //      chuỗi nữa khi video phải lặp (đơn vị lặp crossfade), bản ghép/trim
    //      theo codec trung gian, bản trộn PCM 44,1k stereo (176 400 B/s).
    let mut temp: f64 = (video_bytes.saturating_mul(2)) as f64;
    if clip_sec > 0.0 && audio_sec > clip_sec + 0.5 {
        temp += video_bytes as f64;
    }
    if req.audio_paths.len() > 1 || has_trim {
        temp += audio_sec * crate::ffmpeg::intermediate_bytes_per_sec(&options.audio_intermediate);
    }
    if options.mix.needed(has_bgm) {
        temp += audio_sec * 44_100.0 * 4.0;
    }
    // ---- File đích: mỗi preset một bộ phủ kín audio (chia phần không đổi tổng
    //      độ dài; "cut" thì cắt ở giới hạn), ước theo bpp × khung × fps +
    //      bitrate audio của pass cuối. Preset MP3: 320 kbps.
    let split_full = options.split.enabled() && !options.split.strategy_none();
    let audio_rate = audio_rate_bps(&crate::ffmpeg::encode_profile(&quality).audio_rate) / 8.0;
    let mut output = 0.0_f64;
    for choice in &options.presets {
        if crate::presets::is_audio_only(&choice.id) {
            output += audio_sec * 40_000.0;
            continue;
        }
        // Giữ nguyên gốc / tuỳ chỉnh chưa có kích thước → theo clip đầu tiên.
        let (w, h, fps, max) = match registry.resolve_with_limit(&choice.id, choice.custom_width, choice.custom_height, choice.max_duration_sec)
        {
            Ok(t) => (
                t.width.or(first_clip.map(|c| c.0)).unwrap_or(1920),
                t.height.or(first_clip.map(|c| c.1)).unwrap_or(1080),
                t.fps.max(1),
                t.max_duration_sec,
            ),
            Err(_) => continue,
        };
        let dur = if split_full { audio_sec } else { crate::ffmpeg::out_duration(audio_sec, max) };
        output += dur * (video_bitrate_bps(w, h, fps, &quality) / 8.0 + audio_rate);
    }
    // Bản output: workspace + kho + zip. Kho là hard-link của output trên ổ có
    // hard-link (0 byte thêm); FAT/exFAT/ổ mạng phải copy → thêm một bản.
    let mut copies = if crate::storage::hard_links_supported() { 1.0 } else { 2.0 };
    if zip {
        copies += 1.0;
    }
    DiskNeed {
        temp_bytes: temp.max(0.0) as u64,
        output_bytes: (output.max(0.0) * copies) as u64,
    }
}

/// Bước 2: kiểm tra chỗ trống trên đĩa `at` trước khi render — ước lượng hai
/// phần (file tạm của dự án + file đích của dự án, xem [`estimate_disk_need`]).
/// Thiếu chỗ → từ chối ngay, báo số GB còn/cần để người dùng tự dọn hoặc chọn
/// preset gọn hơn. `zip` → server còn ghi `outputs.zip` (x2 output).
pub(crate) async fn check_disk_space(
    req: &JobRequest,
    options: &JobOptions,
    registry: &Registry,
    at: &std::path::Path,
    zip: bool,
) -> AppResult<()> {
    let need = estimate_disk_need(req, options, registry, zip).await;
    let need_bytes = need.total();
    let free_bytes = match crate::storage::disk_free_bytes(at) {
        Ok(free) => free,
        // Không đọc được dung lượng đĩa (filesystem lạ) → không chặn job vì
        // một phép đo hỏng; log để debug.
        Err(e) => {
            tracing::warn!(target: "radio_video_merger::routes", "Không đọc được dung lượng đĩa: {e}");
            return Ok(());
        }
    };
    if free_bytes < need_bytes {
        let free_gb = free_bytes as f64 / 1e9;
        let need_gb = need_bytes as f64 / 1e9;
        // F2: 507 + mã `disk_full` để ứng dụng gọi API phân biệt với lỗi
        // đầu vào (400).
        return Err(AppError::disk_full(format!(
            "Ổ đĩa không đủ chỗ: cần khoảng {need_gb:.1} GB (file trung gian {:.1} GB + output {:.1} GB) \
             nhưng chỉ còn {free_gb:.1} GB trống. Hãy xoá bớt file ở Kho video hoặc chọn preset nhỏ hơn.",
            need.temp_bytes as f64 / 1e9,
            need.output_bytes as f64 / 1e9
        )));
    }
    Ok(())
}

/// Kế hoạch xuất đã kiểm tra đầy đủ — chỉ còn việc tạo job cho từng biến thể.
pub(crate) struct ExportPlan {
    /// Options đã kiểm tra, đã gán fast_mode điều chỉnh và encoder đã chọn.
    pub options: JobOptions,
    pub mode: crate::merge::MergeMode,
    pub chosen: ChosenEncoder,
    /// Job con theo preset (chưa chia phần — run_job chia sau).
    pub children: Vec<ChildJob>,
    /// Biến thể ghép (C4) — mỗi biến thể một job.
    pub variants: Vec<crate::merge::MergeVariant>,
    pub merge_notes: Vec<String>,
    pub fast_mode_note: Option<String>,
}

/// Bước 3 + 4: giải preset thành job con (lỗi cú pháp/trùng preset hiện
/// ngay), áp fast_mode đã điều chỉnh, rồi lập biến thể ghép (C4). Lỗi → 400,
/// chưa job nào được tạo.
pub(crate) fn plan_export(
    registry: &Registry,
    checked: CheckedRequest,
    req: &JobRequest,
) -> AppResult<ExportPlan> {
    let CheckedRequest { mut options, overlay_on, fast_mode_adjusted, chosen } = checked;

    // Resolve trước để lỗi preset hiện ngay trong response.
    let mut children: Vec<ChildJob> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for choice in &options.presets {
        // K2: dùng giới hạn job gửi kèm (choice.max_duration_sec), không đọc
        // lại file cấu hình lúc chạy.
        let target = registry
            .resolve_with_limit(&choice.id, choice.custom_width, choice.custom_height, choice.max_duration_sec)
            .map_err(AppError::bad_request)?;
        if !seen.insert(target.preset_id.clone()) {
            return Err(AppError::bad_request(format!(
                "Preset \"{}\" được chọn 2 lần.",
                target.preset_id
            )));
        }
        // B2: khoá = preset_id; run_job sẽ mở rộng thành các phần
        // (khoá `<preset>.phan<N>`) nếu audio vượt giới hạn và chọn chia.
        children.push(ChildJob::for_preset(&target));
    }
    if let Some(a) = options.audio.as_mut() {
        a.fast_mode = fast_mode_adjusted;
    }
    let fast_mode_note = if overlay_on && !fast_mode_adjusted {
        Some("Đã tự tắt chế độ nhanh vì có chữ/phụ đề/watermark (cần re-encode).".to_string())
    } else {
        None
    };

    // ---- C4: chế độ ghép → lập "biến thể" (1 audio × N video / N audio ×
    // video); MỖI biến thể = 1 job trong hàng đợi (chạy theo RVM_MAX_JOBS,
    // huỷ / thử lại độc lập). Sequential → đúng 1 biến thể (hành vi cũ).
    let mode = crate::merge::MergeMode::parse(&options.merge_mode).map_err(AppError::bad_request)?;
    let (variants, merge_notes) = crate::merge::plan_variants(
        mode,
        &req.audio_paths,
        &req.audio_names,
        &req.video_paths,
        &req.video_names,
        &options.audio_trim,
        options.output_name.as_deref(),
        options.merge_names.as_deref(),
        options.output_name_strip,
    )
    .map_err(AppError::bad_request)?;
    let needs_video = children
        .iter()
        .any(|c| !crate::presets::is_audio_only(&c.preset_id));
    if variants.is_empty()
        || (needs_video && req.video_paths.is_empty() && mode != crate::merge::MergeMode::Sequential)
    {
        return Err(AppError::bad_request(format!(
            "Chế độ ghép \"{}\" cần ít nhất 1 file video.",
            mode.label()
        )));
    }
    Ok(ExportPlan { options, mode, chosen, children, variants, merge_notes, fast_mode_note })
}

/// Bước 5: ước tính số file + dung lượng để cảnh báo trước khi vào hàng đợi
/// (dung lượng đĩa đã check ở bước 2 — input × 3). Số file vượt giới hạn
/// kho → người gọi chặn; chỉ chạm giới hạn → UI cảnh báo.
pub(crate) async fn estimate_export(
    req: &JobRequest,
    plan: &ExportPlan,
) -> crate::merge::MergeEstimate {
    let audio_bytes = total_bytes(&req.audio_paths).await;
    let video_bytes = total_bytes(&req.video_paths).await;
    let video_presets = plan
        .children
        .iter()
        .filter(|c| !crate::presets::is_audio_only(&c.preset_id))
        .count();
    let audio_presets = plan.children.len() - video_presets;
    crate::merge::estimate(&plan.variants, audio_bytes, video_bytes, video_presets, audio_presets)
}

async fn total_bytes(paths: &[PathBuf]) -> u64 {
    let mut total = 0u64;
    for p in paths {
        if let Ok(md) = tokio::fs::metadata(p).await {
            total += md.len();
        }
    }
    total
}

/// Kế hoạch chạy của 1 biến thể ghép (C4): job_id, file upload, video,
/// audio và options riêng cho biến thể đó.
pub(super) type VariantPlan = (Uuid, Uploads, Vec<PathBuf>, Vec<PathBuf>, JobOptions);

/// Kết quả kiểm tra tuỳ chọn chung cho bản xuất và bản xem thử (C3).
pub(crate) struct Validated {
    pub(crate) options: JobOptions,
    /// Có chữ/phụ đề/watermark → fast_mode phải tắt (copy không chạy được).
    pub(crate) overlay_on: bool,
    pub(crate) fast_mode_adjusted: bool,
}

/// Kiểm tra options + file upload theo CÙNG một bộ quy tắc cho `POST /api/jobs`
/// và `POST /api/preview`: tham số ngoài khoảng, thiếu file, font chưa upload,
/// trim sai, mẫu đặt tên lạ… → 400. Trả options đã gộp audio (dạng lồng đè
/// dạng flat) và đã ghi ngày tạo job. KHÔNG gồm kiểm tra đĩa và resolve danh
/// sách preset (riêng của bản xuất — bản xem thử chỉ render một preset).
pub(crate) async fn validate_job_options(
    audio_paths: &[PathBuf],
    mut options: JobOptions,
    uploads: &Uploads,
) -> AppResult<Validated> {
    // Gộp audio (dạng lồng đè dạng flat) NGAY để validate đúng giá trị
    // client thực sự gửi — tránh âm lượng ngoài khoảng bị bỏ qua im lặng.
    options.audio = Some(options.audio());
    // audio() luôn trả về giá trị hợp lệ (fallback default) nên as_ref
    // không bao giờ None — nhưng lấy lỗi rõ ràng thay vì panic nếu có sửa
    // đổi trong tương lai làm hỏng bất biến này.
    let Some(audio) = options.audio.as_ref() else {
        return Err(AppError::bad_request("Tuỳ chọn audio không hợp lệ."));
    };
    if !(0.0..=200.0).contains(&audio.volume) {
        return Err(AppError::bad_request("Âm lượng phải từ 0 đến 200%."));
    }
    if !(0.0..=5.0).contains(&audio.fade_out) {
        return Err(AppError::bad_request("Fade-out phải từ 0 đến 5 giây."));
    }
    if !(0.0..=1.0).contains(&options.xfade_duration) {
        return Err(AppError::bad_request("Thời lượng chuyển cảnh phải từ 0 đến 1 giây."));
    }
    if let Err(e) = crate::ffmpeg::validate_xfade_transition(&options.xfade_transition) {
        return Err(AppError::bad_request(e));
    }
    // Bảo mật: mọi màu phải là hex #RRGGBB (giá trị lạ có thể chèn filter vào
    // filtergraph ffmpeg — xem JobOptions::validate_colors).
    options.validate_colors().map_err(AppError::bad_request)?;
    // B4: crossfade điểm nối 0–2 giây.
    if !(0.0..=2.0).contains(&options.loop_crossfade_sec) {
        return Err(AppError::bad_request("Crossfade điểm nối phải từ 0 đến 2 giây."));
    }
    // B4: trim từng file audio — đo ffprobe từng file được trim rồi kiểm
    // start < end, nằm trong file, đoạn tối thiểu 1 giây (400 rõ ràng).
    if !options.audio_trim.is_empty() {
        let mut durations: Vec<f64> = Vec::with_capacity(audio_paths.len());
        for (i, p) in audio_paths.iter().enumerate() {
            match crate::ffmpeg::probe(p).await {
                Ok(info) if info.has_audio && info.duration > 0.0 => durations.push(info.duration),
                Ok(_) => {
                    return Err(AppError::bad_request(format!(
                        "File audio thứ {} không chứa stream audio hợp lệ.",
                        i + 1
                    )));
                }
                Err(e) => {
                    return Err(AppError::bad_request(format!(
                        "Không đọc được file audio thứ {}: {e:#}",
                        i + 1
                    )));
                }
            }
        }
        options.audio_trim = crate::ffmpeg::validate_audio_trim(&options.audio_trim, &durations)
            .map_err(AppError::bad_request)?;
    }
    if options.presets.is_empty() {
        return Err(AppError::bad_request("Chọn ít nhất 1 preset."));
    }
    if options.presets.len() > MAX_PRESETS {
        return Err(AppError::bad_request("Tối đa 8 preset mỗi lần xuất."));
    }
    // K2: giới hạn job mang theo phải trong 0–86400 giây (0 = không giới hạn).
    for c in &options.presets {
        for (field, v) in
            [("max_duration_sec", c.max_duration_sec), ("recommended_sec", c.recommended_sec)]
        {
            if v.is_some_and(|n| n > crate::presets::MAX_PRESET_LIMIT_SEC) {
                return Err(AppError::bad_request(format!(
                    "`{field}` của preset \"{}\" phải từ 0 đến {} giây.",
                    c.id,
                    crate::presets::MAX_PRESET_LIMIT_SEC
                )));
            }
        }
    }

    // Bật overlay mà bật fast_mode → tự tắt copy và báo lại cho UI.
    let overlay_on = options.text.active()
        || options.subtitle.active()
        || options.watermark.active_text()
        || options.watermark.active_logo();
    let fast_mode_adjusted = if audio.fast_mode && overlay_on {
        false
    } else {
        audio.fast_mode
    };

    // Phụ đề bật: hoặc file .srt upload, hoặc chế độ Tự động (jobs sẽ
    // dùng ASR để sinh) — nếu không có gì thì lỗi rõ ràng.
    if options.subtitle.active()
        && uploads.subtitle.is_none()
        && !options.subtitle.auto
    {
        return Err(AppError::bad_request(
            "Bật phụ đề nhưng chưa chọn Tự động hoặc upload file .srt.",
        ));
    }
    // Watermark logo bật nhưng thiếu file → lỗi rõ ràng.
    if options.watermark.active_logo() && uploads.logo.is_none() {
        return Err(AppError::bad_request(
            "Chọn watermark logo nhưng chưa upload file ảnh (PNG).",
        ));
    }
    // Font upload nhưng thiếu file → fallback về mặc định an toàn.
    for fc in [&options.text.font, &options.watermark.font, &options.subtitle.font] {
        if let crate::textover::FontChoice::Upload { id } = fc {
            if !uploads.fonts.contains_key(id) {
                return Err(AppError::bad_request(format!(
                    "Chọn font upload \"{id}\" nhưng không có file font tương ứng."
                )));
            }
        }
    }

    // B2: tuỳ chọn chia phần — chế độ chỉ nhận "cut"/"split"; điểm cắt
    // tay là số giây dương hữu hạn (≤ 200 điểm/preset). Điểm nằm ngoài
    // audio hoặc tạo phần vượt giới hạn được run_job xử lý (về chia tự
    // động + báo trong job.error), không từ chối job.
    if !matches!(options.split.mode.as_str(), "cut" | "split") {
        return Err(AppError::bad_request(
            "Chế độ khi audio vượt giới hạn chỉ nhận \"cut\" hoặc \"split\".",
        ));
    }
    // K3: chiến lược chia + số phút mục tiêu.
    if !crate::jobs::SPLIT_STRATEGIES.contains(&options.split.strategy.as_str()) {
        return Err(AppError::bad_request(
            "Chiến lược chia chỉ nhận \"platform_max\", \"recommended\", \"target_minutes\" hoặc \"none\".",
        ));
    }
    if options.split.target_minutes.is_some_and(|n| !(1..=600).contains(&n)) {
        return Err(AppError::bad_request(
            "Số phút mục tiêu của chiến lược \"target_minutes\" phải từ 1 đến 600.",
        ));
    }
    for (pid, cuts) in &options.split.cuts {
        if cuts.len() > MAX_CUTS_PER_PRESET || cuts.iter().any(|c| !c.is_finite() || *c <= 0.0) {
            return Err(AppError::bad_request(format!(
                "Điểm cắt tay của preset \"{pid}\" không hợp lệ (phải là số giây dương)."
            )));
        }
    }
    // M2: phạm vi thanh tiến độ khi chia phần + phần cần xem thử (≥ 1).
    if !matches!(options.visuals.progress_scope.as_str(), "part" | "overall") {
        return Err(AppError::bad_request(
            "Phạm vi thanh tiến độ chỉ nhận \"part\" (mỗi phần) hoặc \"overall\" (toàn bộ audio).",
        ));
    }
    if options.preview.part.is_some_and(|n| n == 0) {
        return Err(AppError::bad_request(
            "Phần cần xem thử phải là số thứ tự ≥ 1.",
        ));
    }
    // M3: thẻ tiêu đề từng phần — khoảng + giá trị lạ; ảnh upload phải đọc
    // được bằng ffprobe, là ảnh thật, ≤ 10 MB.
    options.part_title.validate().map_err(AppError::bad_request)?;
    // M3: ảnh upload chỉ cần kiểm khi thẻ đang BẬT (tắt thẻ = ảnh không dùng).
    let mut card_images: Vec<(String, &std::path::Path)> = Vec::new();
    if !options.part_title.enabled {
        card_images.clear();
    }
    if options.part_title.enabled {
        if let Some(pth) = uploads.part_title_image.as_deref() {
            card_images.push(("ảnh thẻ dùng chung".into(), pth));
        }
        for (i, pth) in &uploads.part_images {
            card_images.push((format!("ảnh thẻ phần {i}"), pth.as_path()));
        }
    }
    for (nhat, pth) in card_images {
        let meta = std::fs::metadata(pth)
            .map_err(|e| AppError::bad_request(format!("Không đọc được {nhat}: {e}")))?;
        if meta.len() > 10 * 1024 * 1024 {
            return Err(AppError::bad_request(format!(
                "{nhat} vượt 10 MB ({:.1} MB).",
                meta.len() as f64 / 1048576.0
            )));
        }
        match crate::ffmpeg::probe(pth).await {
            Ok(info) if info.has_video && info.width.is_some() && info.duration <= 0.5 => {}
            Ok(_) => {
                return Err(AppError::bad_request(format!(
                    "{nhat} không phải file ảnh hợp lệ (PNG/JPG/WEBP)."
                )));
            }
            Err(e) => {
                return Err(AppError::bad_request(format!("Không đọc được {nhat}: {e:#}")));
            }
        }
    }
    // Ảnh riêng mà tuỳ chọn tham chiếu phải có file tương ứng.
    for pp in options.part_title.per_part.iter().filter(|_| options.part_title.enabled) {
        if let Some(r) = &pp.image_ref {
            let want = r.strip_prefix("part_image_").and_then(|n| n.parse::<usize>().ok());
            if !matches!(want, Some(i) if uploads.part_images.contains_key(&i)) {
                return Err(AppError::bad_request(format!(
                    "Tuỳ chỉnh thẻ phần {} tham chiếu ảnh \"{r}\" nhưng không có file nào upload cho field đó.",
                    pp.index
                )));
            }
        }
    }
    // kind = "image" cần ít nhất ảnh dùng chung hoặc ảnh riêng từng phần.
    if options.part_title.enabled
        && options.part_title.bg.kind == "image"
        && uploads.part_title_image.is_none()
        && uploads.part_images.is_empty()
    {
        return Err(AppError::bad_request(
            "Thẻ tiêu đề dùng nền ảnh — cần chọn ảnh dùng chung (part_title_image) hoặc ảnh riêng từng phần (part_image_<n>).",
        ));
    }

    // C2: tham số nhạc nền/ducking/loudnorm trong khoảng; mẫu đặt tên
    // chỉ chứa thẻ hợp lệ (rỗng/`{ten}` = mặc định → bỏ field); file
    // nhạc nền (nếu có) phải là audio hợp lệ.
    options.mix.validate().map_err(AppError::bad_request)?;
    // Codec trung gian của bước ghép/trim: chỉ nhận flac / wav / aac.
    if !crate::ffmpeg::AUDIO_INTERMEDIATES.contains(&options.audio_intermediate.as_str()) {
        return Err(AppError::bad_request(
            "Âm thanh trung gian khi ghép chỉ nhận \"flac\", \"wav\" hoặc \"aac\".",
        ));
    }
    if let Some(p) = options.output_pattern.as_deref() {
        if crate::naming::is_default_pattern(Some(p)) {
            options.output_pattern = None;
        } else {
            options.output_pattern =
                Some(crate::naming::validate_name_pattern(p).map_err(AppError::bad_request)?);
        }
    }
    if let Some(bgm) = uploads.bgm.as_ref() {
        match crate::ffmpeg::probe(bgm).await {
            Ok(info) if info.has_audio && info.duration > 0.0 => {}
            Ok(_) => {
                return Err(AppError::bad_request(
                    "File nhạc nền không chứa stream audio hợp lệ (duration <= 0).",
                ));
            }
            Err(e) => {
                return Err(AppError::bad_request(format!("Không đọc được file nhạc nền: {e:#}")));
            }
        }
    }
    // C2: ngày tạo job cho thẻ {ngay} — ghi một lần để tên file, tên zip
    // và bản xem trước khớp nhau dù job chạy qua nửa đêm.
    options.naming_date = Some(crate::naming::today_local_ymd());

    Ok(Validated { options, overlay_on, fast_mode_adjusted })
}

/// C3: chọn encoder video thật sự theo lựa chọn của người dùng (`options.encoder`)
/// và encoder máy dò thấy lúc khởi động; ghi tên codec vào `options.audio.encoder`
/// (pipeline đọc từ đó). GPU muốn dùng mà máy không có → libx264 + ghi chú.
pub(super) fn resolve_encoder(store: &JobStore, options: &mut JobOptions) -> AppResult<ChosenEncoder> {
    let choice = EncoderChoice::parse(&options.encoder).map_err(AppError::bad_request)?;
    let chosen = encoder::choose_encoder(choice, &store.encoders());
    options.audio = Some(AudioOptions { encoder: chosen.encoder.name().into(), ..options.audio() });
    Ok(chosen)
}

/// GET /api/encoders — C3: các bộ mã hoá dùng được trên máy này (lúc khởi động
/// đã dò `ffmpeg -encoders` + chạy thử 1 khung thật) và encoder mà "Tự động"
/// sẽ chọn. UI dựng select "Bộ mã hoá" từ đây.
pub(super) async fn list_encoders(State(state): State<AppState>) -> Json<serde_json::Value> {
    let available = state.store.encoders();
    let auto = encoder::choose_encoder(EncoderChoice::Auto, &available);
    Json(json!({
        "available": available
            .iter()
            .map(|e| json!({ "id": e.name(), "label": e.label(), "gpu": e.is_gpu() }))
            .collect::<Vec<_>>(),
        "auto": auto.encoder.name(),
    }))
}
