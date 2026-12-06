//! Quản lý trạng thái job (giai đoạn 2): 1 **job cha** = 1 lần upload
//! (n video + 1 audio + danh sách preset), chứa N **job con** — mỗi job con
//! render 1 preset qua pipeline 3 bước:
//!
//! 1. Chuẩn hoá từng clip (bỏ audio, đồng nhất WxH/fps/pix_fmt).
//! 2. Ghép chuỗi (concat hoặc xfade).
//! 3. Lặp chuỗi cho hết audio + ghép audio radio + cắt `-t`.
//!
//! Job cha chạy nền bằng `tokio::spawn`, các job con render SONG SONG với
//! giới hạn đồng thời (Semaphore — mặc định ncpu/2, tối đa 4; ép bằng biến
//! môi trường `RVM_MAX_PARALLEL`) để các ffmpeg không giành CPU lẫn nhau.
//! Cancel job cha huỷ token cha → mọi ffmpeg con đang chạy bị kill đồng loạt.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::ffmpeg::{self, build_audio_merge_args, build_final_args, build_final_args_with_segment, build_loop_unit_args, build_normalize_args, build_concat_args, build_xfade_args, concat_list_content, needs_loop, probe, validate_xfade, AudioSegment, FitMode};
use crate::naming::OutputNamePlan;
use crate::presets::{Registry, RenderTarget};
use crate::split::{self, Span};
use crate::textover::{FrameCtx, SubtitleOptions, TextOverlayOptions, TextPosition, WatermarkOptions};
use crate::visuals::{self, VisualOptions};

/// Thư mục làm việc: `<data_dir>/workspace/<job_id>/` (M8: data dir theo
/// RVM_DATA_DIR / tương thích CWD / cạnh exe).
pub fn workspace_dir() -> PathBuf {
    crate::datadir::data_dir().join("workspace")
}

/// Thư mục kho output đã xuất (A2/A3) trong thư mục dữ liệu.
pub fn library_dir() -> PathBuf {
    crate::datadir::data_dir().join("library")
}

/// Các file đính kèm giai đoạn 3 (đã lưu xuống job_dir khi parse multipart).
#[derive(Debug, Clone, Default)]
pub struct Uploads {
    pub subtitle: Option<PathBuf>,
    pub logo: Option<PathBuf>,
    /// Font upload: id (tên file gốc) → đường dẫn đã lưu.
    pub fonts: HashMap<String, PathBuf>,
    /// C2: nhạc nền (1 file, tuỳ chọn) — trộn với radio ở bước [0b].
    pub bgm: Option<PathBuf>,
}

/// Đường dẫn tuyệt đối tới thư mục job. Concat demuxer giải quy đường dẫn
/// trong list.txt theo thư mục chứa list.txt nên mọi path phải absolute.
pub fn job_dir_abs(job_id: &Uuid) -> PathBuf {
    workspace_dir().join(job_id.to_string())
}

// ---------------------------------------------------------------------------
// Tuỳ chọn
// ---------------------------------------------------------------------------

/// Tuỳ chọn audio (giữ đúng nghĩa từ giai đoạn 1). `Serialize` để C2 lưu
/// vào template kênh.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AudioOptions {
    /// Âm lượng audio radio, % (0–200). Mặc định 100.
    #[serde(default = "default_volume")]
    pub volume: f64,
    /// Fade-out cuối bài, giây (0–5). Mặc định 0.
    #[serde(default = "default_fade")]
    pub fade_out: f64,
    /// Chế độ nhanh ở pass cuối: `-c:v copy`. Mặc định tắt.
    #[serde(default)]
    pub fast_mode: bool,
    /// Mức chất lượng encode: "fast" | "balanced" | "high". Mặc định balanced.
    #[serde(default = "default_quality")]
    pub quality: String,
    /// C3: encoder video cho pass cuối — TÊN codec ffmpeg, ĐÃ chọn theo máy
    /// ("libx264", "h264_nvenc", "h264_qsv", "h264_videotoolbox", "h264_amf").
    /// Lựa chọn của người dùng ("auto"/"cpu"/tên GPU) đi ở `JobOptions.encoder`;
    /// create_job ghi vào đây encoder thật sự dùng. Tên lạ → libx264.
    #[serde(default = "default_encoder")]
    pub encoder: String,
}

fn default_quality() -> String {
    "balanced".into()
}

fn default_encoder() -> String {
    crate::encoder::VideoEncoder::Libx264.name().into()
}

fn default_encoder_choice() -> String {
    crate::encoder::EncoderChoice::Auto.as_wire().into()
}

impl AudioOptions {
    /// C3: encoder đã chọn, parse từ tên codec (tên lạ → libx264).
    pub fn video_encoder(&self) -> crate::encoder::VideoEncoder {
        crate::encoder::VideoEncoder::parse(&self.encoder).unwrap_or_default()
    }
}

fn default_volume() -> f64 {
    100.0
}
fn default_fade() -> f64 {
    0.0
}
fn default_transition() -> String {
    "fade".to_string()
}
fn default_xfade() -> f64 {
    0.0
}
fn default_fit() -> FitMode {
    FitMode::Cover
}

impl Default for AudioOptions {
    fn default() -> Self {
        Self {
            volume: default_volume(),
            fade_out: default_fade(),
            fast_mode: false,
            quality: default_quality(),
            encoder: default_encoder(),
        }
    }
}

/// Lựa chọn preset từ UI: id (hoặc "custom" + kích thước).
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PresetChoice {
    pub id: String,
    #[serde(default)]
    pub custom_width: Option<u32>,
    #[serde(default)]
    pub custom_height: Option<u32>,
}

/// Tuỳ chọn đầy đủ của 1 job (field `options` trong multipart).
///
/// Audio nhận 2 dạng: flat (volume/fade_out/fast_mode ở gốc — UI hiện tại)
/// hoặc lồng `audio:{...}`. Cả hai cùng tồn tại thì dạng lồng thắng.
/// `Serialize` (C2) chỉ dùng để lưu template kênh: các alias flat KHÔNG ghi
/// ra (đã gộp vào `audio`), dữ liệu theo-từng-file (trim, điểm cắt tay) và
/// "Tên sản phẩm" không thuộc về template nên bị bỏ qua khi lưu.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct JobOptions {
    #[serde(default)]
    pub audio: Option<AudioOptions>,
    #[serde(default = "default_volume", alias = "volume", skip_serializing)]
    volume_flat: f64,
    #[serde(default = "default_fade", alias = "fade_out", skip_serializing)]
    fade_flat: f64,
    #[serde(default, alias = "fast_mode", skip_serializing)]
    fast_mode_flat: bool,
    #[serde(default = "default_quality", alias = "quality", skip_serializing)]
    quality_flat: String,
    /// Chế độ khớp khung cho các preset cố định kích thước.
    #[serde(default = "default_fit")]
    pub fit_mode: FitMode,
    /// Chuyển cảnh xfade giữa các clip: 0 = tắt.
    #[serde(default = "default_xfade")]
    pub xfade_duration: f64,
    /// Hiệu ứng chuyển cảnh (tên xfade của ffmpeg).
    #[serde(default = "default_transition")]
    pub xfade_transition: String,
    /// Danh sách preset cần xuất (1 phần tử = 1 job con).
    pub presets: Vec<PresetChoice>,
    /// Giai đoạn 3: chữ overlay.
    #[serde(default)]
    pub text: TextOverlayOptions,
    /// Giai đoạn 3: phụ đề burn-in.
    #[serde(default)]
    pub subtitle: SubtitleOptions,
    /// Giai đoạn 3: watermark text/logo.
    #[serde(default)]
    pub watermark: WatermarkOptions,
    /// Hiệu ứng hình ảnh: visualizer theo audio, thanh tiến độ.
    #[serde(default)]
    pub visuals: VisualOptions,
    /// A2: "Tên sản phẩm" — tên file output người dùng nhập (tuỳ chọn).
    /// Trống/không gửi → giữ cách đặt tên mặc định (`radio_<preset>…`).
    #[serde(default, skip_serializing)]
    pub output_name: Option<String>,
    /// A2: bỏ dấu tiếng Việt trong tên file (đ→d, khoảng trắng→`-`).
    #[serde(default)]
    pub output_name_strip: bool,
    /// B2: chia phần khi audio dài hơn `max_duration_sec` của preset.
    #[serde(default)]
    pub split: SplitOptions,
    /// B4: crossfade tại điểm nối khi chuỗi video phải lặp (video ngắn hơn
    /// audio), giây. 0 = tắt; mặc định 0.5; UI cho 0–2.
    #[serde(default = "default_loop_crossfade")]
    pub loop_crossfade_sec: f64,
    /// B4: trim từng file audio theo thứ tự upload (`index` 0-based). Mọi
    /// tính độ dài phía sau dùng độ dài SAU trim (file audio đã ghép/trim).
    /// (Dữ liệu theo-từng-file → không thuộc về template.)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub audio_trim: Vec<AudioTrim>,
    /// C2: nhạc nền + ducking + chuẩn hoá âm lượng.
    #[serde(default)]
    pub mix: MixOptions,
    /// F4: ảnh bìa `.jpg` cho mỗi output (tắt mặc định).
    #[serde(default)]
    pub thumbnail: crate::thumb::ThumbnailOpts,
    /// F4: caption `.txt` kèm hashtag theo nền tảng (tắt mặc định).
    #[serde(default)]
    pub caption: crate::caption::CaptionOpts,
    /// F4: ghi công nguồn audio → `.credits.txt` (rỗng = không có).
    #[serde(default)]
    pub credits: Vec<crate::caption::CreditEntry>,
    /// C2: mẫu đặt tên `{ten} {preset} {ngay} {phan}`; None/rỗng/`{ten}` =
    /// hành vi mặc định cũ. Đã kiểm tra ở create_job (thẻ lạ → 400).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_pattern: Option<String>,
    /// C2: ngày (`YYYY-MM-DD`) dùng cho thẻ `{ngay}` — create_job ghi lại
    /// lúc tạo job để tên file, tên zip và bản xem trước khớp nhau dù job
    /// chạy qua nửa đêm. Không nhận/ghi qua JSON.
    #[serde(skip)]
    pub naming_date: Option<String>,
    /// C4: số thứ tự của bộ file khi một lần xuất ra nhiều bộ (chế độ ghép) —
    /// thẻ `{stt}`. create_job ghi lại giống naming_date; run_job tính lại
    /// name_plan từ options nên phải nằm ở đây. Không nhận/ghi qua JSON.
    #[serde(skip)]
    pub naming_stt: Option<usize>,
    /// C3: lựa chọn bộ mã hoá của người dùng — "auto" (mặc định: ưu tiên GPU nếu
    /// máy dò thấy), "cpu", hoặc tên encoder GPU ("h264_nvenc", "h264_qsv",
    /// "h264_videotoolbox", "h264_amf"). create_job kiểm tra tên và chọn encoder
    /// thật sự theo máy (ghi vào `audio.encoder` + ghi chú nếu phải rơi về CPU).
    #[serde(default = "default_encoder_choice")]
    pub encoder: String,
    /// C4: chế độ ghép — "sequential" (mặc định, hành vi cũ), "audio_per_video"
    /// (1 audio × N video), "video_per_audio" (N audio × video, ghép cặp theo
    /// thứ tự, video lặp vòng khi thiếu). create_job lập "biến thể" từ đây.
    #[serde(default)]
    pub merge_mode: String,
    /// C4: bảng đặt tên "tên file nguồn → tên sản phẩm" (CSV/TSV, 1 dòng 1
    /// mục) cho chế độ ghép; None/rỗng → "Tên sản phẩm" + số thứ tự `{stt}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_names: Option<String>,
}

/// Giá trị mặc định của [`JobOptions`] — đúng bằng cách JSON `{}` rỗng được
/// deserialize với các `#[serde(default = ...)]` (riêng `presets` là bắt buộc
/// khi nhận từ multipart nên ở đây là danh sách rỗng). Dùng cho project.json
/// thiếu khối `options` và để dựng bản ghi/kiểm tra của kho dự án.
impl Default for JobOptions {
    fn default() -> Self {
        Self {
            audio: None,
            volume_flat: default_volume(),
            fade_flat: default_fade(),
            fast_mode_flat: false,
            quality_flat: default_quality(),
            fit_mode: default_fit(),
            xfade_duration: default_xfade(),
            xfade_transition: default_transition(),
            presets: Vec::new(),
            text: Default::default(),
            subtitle: Default::default(),
            watermark: Default::default(),
            visuals: Default::default(),
            output_name: None,
            output_name_strip: false,
            split: Default::default(),
            loop_crossfade_sec: default_loop_crossfade(),
            audio_trim: Vec::new(),
            mix: Default::default(),
            thumbnail: Default::default(),
            caption: Default::default(),
            credits: Vec::new(),
            output_pattern: None,
            naming_date: None,
            naming_stt: None,
            encoder: default_encoder_choice(),
            merge_mode: String::new(),
            merge_names: None,
        }
    }
}

/// Đầu vào đầy đủ để tạo một job xuất — đúng những gì `POST /api/jobs` thu
/// từ multipart: options, các file đính kèm, video và audio (kèm tên gốc).
/// `Project::to_job_request()` (project.rs) dựng ra đúng cấu trúc này để UI,
/// API dự án và CLI chạy chung một đường vào pipeline.
#[derive(Debug, Clone, Default)]
pub struct JobRequest {
    pub options: JobOptions,
    pub uploads: Uploads,
    pub video_paths: Vec<PathBuf>,
    /// Tên file gốc của từng video (đặt tên theo nguồn ở chế độ ghép).
    pub video_names: Vec<String>,
    pub audio_paths: Vec<PathBuf>,
    /// Tên file gốc của từng audio.
    pub audio_names: Vec<String>,
}

impl JobRequest {
    /// Mọi file đầu vào của request (video, audio, phụ đề, logo, nhạc nền, font).
    pub fn input_paths(&self) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = self.video_paths.iter().chain(&self.audio_paths).cloned().collect();
        v.extend(self.uploads.subtitle.iter().chain(self.uploads.logo.iter()).chain(&self.uploads.bgm).cloned());
        v.extend(self.uploads.fonts.values().cloned());
        v
    }
}

/// B4: đoạn giữ lại của một file audio: `[start, end)` giây trên file gốc.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub struct AudioTrim {
    /// Thứ tự file audio trong multipart (0-based).
    pub index: usize,
    pub start: f64,
    pub end: f64,
}

fn default_loop_crossfade() -> f64 {
    0.5
}

/// B2: tuỳ chọn chia phần. Chế độ chọn chung cho cả job ("cut" mặc định —
/// hành vi cũ: bản xuất cắt cụt ở giới hạn nền tảng; "split" — chia thành
/// nhiều video, mỗi video một job con).
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SplitOptions {
    /// "cut" | "split".
    #[serde(default = "default_split_mode")]
    pub mode: String,
    /// Gắn nhãn "Phần i/n" lên video (mặc định tắt).
    #[serde(default)]
    pub label_enabled: bool,
    #[serde(default = "default_label_position")]
    pub label_position: TextPosition,
    #[serde(default = "default_label_size")]
    pub label_size_px: u32,
    #[serde(default = "default_label_color")]
    pub label_color: String,
    /// Điểm cắt kéo tay trên UI (giây trên audio gốc), theo preset id. Có
    /// điểm tay thì dùng đúng; không có thì chia tự động (ưu tiên im lặng).
    /// (Dữ liệu theo-từng-file → không ghi vào template.)
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub cuts: HashMap<String, Vec<f64>>,
}

fn default_split_mode() -> String {
    "cut".into()
}
fn default_label_position() -> TextPosition {
    TextPosition::Top
}
fn default_label_size() -> u32 {
    36
}
fn default_label_color() -> String {
    "#FFFFFF".into()
}

impl Default for SplitOptions {
    fn default() -> Self {
        Self {
            mode: default_split_mode(),
            label_enabled: false,
            label_position: default_label_position(),
            label_size_px: default_label_size(),
            label_color: default_label_color(),
            cuts: HashMap::new(),
        }
    }
}

impl SplitOptions {
    pub fn enabled(&self) -> bool {
        self.mode == "split"
    }

    /// Màu nhãn đã kiểm tra: không phải `#RRGGBB` → trắng (không để chuỗi
    /// lạ lọt vào filter drawtext).
    pub fn label_color_safe(&self) -> String {
        if crate::textover::parse_hex_color(&self.label_color).is_some() {
            self.label_color.trim().to_string()
        } else {
            default_label_color()
        }
    }

    /// Cỡ chữ nhãn giới hạn trong khoảng 12–240px (baseline 1080).
    pub fn label_size_clamped(&self) -> u32 {
        self.label_size_px.clamp(12, 240)
    }
}

impl JobOptions {
    /// Audio đã gộp: dạng lồng `audio:{...}` (nếu có) đè lên giá trị flat.
    pub fn audio(&self) -> AudioOptions {
        self.audio.clone().unwrap_or(AudioOptions {
            volume: self.volume_flat,
            fade_out: self.fade_flat,
            fast_mode: self.fast_mode_flat,
            quality: self.quality_flat.clone(),
            encoder: default_encoder(),
        })
    }

    /// C2: kế hoạch đặt tên của job — mẫu + "Tên sản phẩm" + ngày ghi lúc
    /// tạo job (fallback = hôm nay). Mẫu đã được kiểm tra ở create_job nên
    /// lỗi ở đây chỉ có thể do dữ liệu nội bộ sai → rơi về mặc định.
    pub fn name_plan(&self) -> OutputNamePlan {
        let date = self.naming_date.clone().unwrap_or_else(crate::naming::today_local_ymd);
        let plan = OutputNamePlan::new(
            self.output_pattern.as_deref(),
            self.output_name.as_deref().unwrap_or(""),
            self.output_name_strip,
            &date,
        )
        .unwrap_or_else(|_| OutputNamePlan::default_plan(self.output_name.as_deref().unwrap_or(""), self.output_name_strip, &date));
        match self.naming_stt {
            Some(n) if n > 0 => plan.with_stt(n),
            _ => plan,
        }
    }
}

// ---------------------------------------------------------------------------
// C2: nhạc nền + ducking + chuẩn hoá âm lượng
// ---------------------------------------------------------------------------

fn default_bgm_volume() -> f64 {
    15.0
}
fn default_duck_threshold() -> f64 {
    -26.0
}
fn default_duck_ratio() -> f64 {
    6.0
}
fn default_duck_attack() -> f64 {
    20.0
}
fn default_duck_release() -> f64 {
    400.0
}
fn default_loudnorm_i() -> f64 {
    -14.0
}

/// C2: tuỳ chọn trộn nhạc nền + ducking + loudnorm (`mix` trong options).
/// Nhạc nền là file upload riêng (field multipart `bgm`); struct này chỉ mô
/// tả cách trộn nó với radio. Mặc định = "hợp lý" cho radio + nhạc nhẹ:
/// nhạc nền 15%, ducking ngưỡng −26 dB / tỉ lệ 6 / attack 20 ms / release
/// 400 ms (tắt), loudnorm I = −14 (tắt).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MixOptions {
    /// Âm lượng nhạc nền, % (0–100). 0 = có file nhưng làm im → không trộn.
    #[serde(default = "default_bgm_volume")]
    pub bgm_volume: f64,
    /// Hạ nhạc nền khi radio có tiếng (`sidechaincompress`, radio là sidechain).
    #[serde(default)]
    pub ducking: bool,
    /// Ngưỡng kích hoạt ducking, dB (âm so với full scale).
    #[serde(default = "default_duck_threshold")]
    pub duck_threshold_db: f64,
    /// Tỷ lệ nén ducking (1 = không đổi).
    #[serde(default = "default_duck_ratio")]
    pub duck_ratio: f64,
    /// Thời gian áp nén, ms.
    #[serde(default = "default_duck_attack")]
    pub duck_attack_ms: f64,
    /// Thời gian hồi phục, ms.
    #[serde(default = "default_duck_release")]
    pub duck_release_ms: f64,
    /// Chuẩn hoá độ ồn (loudnorm): I = `loudnorm_i`, TP = −1.5, LRA = 11.
    #[serde(default)]
    pub loudnorm: bool,
    /// Độ ồn tích hợp mục tiêu, LUFS (−30…−5).
    #[serde(default = "default_loudnorm_i")]
    pub loudnorm_i: f64,
    /// Chế độ "chính xác": chạy 2 lượt (đo rồi áp dụng tuyến tính).
    #[serde(default)]
    pub loudnorm_precise: bool,
}

impl Default for MixOptions {
    fn default() -> Self {
        Self {
            bgm_volume: default_bgm_volume(),
            ducking: false,
            duck_threshold_db: default_duck_threshold(),
            duck_ratio: default_duck_ratio(),
            duck_attack_ms: default_duck_attack(),
            duck_release_ms: default_duck_release(),
            loudnorm: false,
            loudnorm_i: default_loudnorm_i(),
            loudnorm_precise: false,
        }
    }
}

impl MixOptions {
    /// Kiểm tra khoảng các tham số (thông điệp lỗi tiếng Việt → API 400).
    pub fn validate(&self) -> Result<(), String> {
        if !(0.0..=100.0).contains(&self.bgm_volume) {
            return Err("Âm lượng nhạc nền phải từ 0 đến 100%.".into());
        }
        if !(-60.0..=0.0).contains(&self.duck_threshold_db) {
            return Err("Ngưỡng ducking phải từ -60 đến 0 dB.".into());
        }
        if !(1.0..=20.0).contains(&self.duck_ratio) {
            return Err("Tỷ lệ ducking phải từ 1 đến 20.".into());
        }
        if !(1.0..=2000.0).contains(&self.duck_attack_ms) {
            return Err("Thời gian áp ducking phải từ 1 đến 2000 ms.".into());
        }
        if !(1.0..=5000.0).contains(&self.duck_release_ms) {
            return Err("Thời gian hồi phục ducking phải từ 1 đến 5000 ms.".into());
        }
        if !(-30.0..=-5.0).contains(&self.loudnorm_i) {
            return Err("Độ ồn mục tiêu (I) phải từ -30 đến -5 LUFS.".into());
        }
        Ok(())
    }

    /// Bước trộn [0b] có việc phải làm không: có nhạc nền nghe được (âm
    /// lượng > 0) hoặc bật loudnorm — xem `AudioMixSpec::needed`.
    pub fn needed(&self, has_bgm: bool) -> bool {
        self.mix_spec(has_bgm, 100.0, 0.0, None).needed()
    }

    /// Đặc tả MỘT lượt trộn (hàm thuần — xem `ffmpeg::AudioMixSpec`).
    /// `radio_volume_pct` áp ngay đầu nhánh radio nên ducking/loudnorm thấy
    /// đúng mức radio thực tế; pass cuối nhận volume 100 để không nhân đôi.
    pub fn mix_spec(
        &self,
        has_bgm: bool,
        radio_volume_pct: f64,
        duration: f64,
        measured: Option<crate::ffmpeg::LoudnormMeasured>,
    ) -> crate::ffmpeg::AudioMixSpec {
        let bgm = has_bgm && self.bgm_volume > 0.0;
        crate::ffmpeg::AudioMixSpec {
            radio_volume_pct,
            bgm_volume_pct: if bgm { Some(self.bgm_volume) } else { None },
            ducking: if bgm && self.ducking {
                Some(crate::ffmpeg::Ducking {
                    threshold_db: self.duck_threshold_db,
                    ratio: self.duck_ratio,
                    attack_ms: self.duck_attack_ms,
                    release_ms: self.duck_release_ms,
                })
            } else {
                None
            },
            loudnorm: if self.loudnorm {
                Some(crate::ffmpeg::Loudnorm { target_i: self.loudnorm_i, measured })
            } else {
                None
            },
            duration,
            window: None,
        }
    }
}

// ---------------------------------------------------------------------------
// Trạng thái job cha / job con
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum JobStatus {
    Queued,
    Running,
    Done,
    Error,
    Cancelled,
}

/// B2: thông tin phần khi preset được chia (mỗi phần = 1 job con).
#[derive(Debug, Clone, Copy, Serialize)]
pub struct ChildPart {
    /// 1-based.
    pub index: usize,
    pub total: usize,
    /// `[start, end)` trên audio gốc, giây.
    pub start: f64,
    pub end: f64,
}

/// Trạng thái 1 job con (1 preset, hoặc 1 phần của preset khi chia phần).
#[derive(Debug, Clone, Serialize)]
pub struct ChildJob {
    /// Khoá duy nhất trong job cha: = `preset_id`, hoặc `<preset_id>.phan<N>`
    /// khi preset chia phần (API tải/xem dùng khoá này).
    pub key: String,
    pub preset_id: String,
    pub label: String,
    pub status: JobStatus,
    /// 0–100.
    pub progress: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Tên file output (chỉ Some khi done) — dùng cho `/download` và zip.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    /// B2: Some khi job con là một phần của preset được chia.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<ChildPart>,
}

impl ChildJob {
    /// Job con cho một preset (chưa chia phần) — key = preset_id.
    pub fn for_preset(target: &RenderTarget) -> Self {
        Self {
            key: target.preset_id.clone(),
            preset_id: target.preset_id.clone(),
            label: target.label.clone(),
            status: JobStatus::Queued,
            progress: 0.0,
            error: None,
            filename: None,
            part: None,
        }
    }

    /// Khoá của phần thứ `index` (1-based) của một preset.
    pub fn part_key(preset_id: &str, index: usize) -> String {
        format!("{preset_id}.phan{index}")
    }
}

/// C4: toàn bộ input để chạy lại một job lỗi ("Thử lại"): options, uploads
/// và đường dẫn file input đã nằm trong job dir. [`fail`] KHÔNG dọn job dir
/// khi job có retry để các file input còn nguyên cho lần chạy lại.
#[derive(Debug, Clone)]
pub struct RetryPayload {
    pub options: JobOptions,
    pub uploads: Uploads,
    pub video_paths: Vec<PathBuf>,
    pub audio_paths: Vec<PathBuf>,
}

#[derive(Debug)]
pub struct Job {
    pub id: Uuid,
    pub status: JobStatus,
    /// Tiến độ tổng 0–100 (trung bình các job con).
    pub progress: f64,
    pub error: Option<String>,
    /// Đường dẫn file zip (chỉ Some khi done và có nhiều job con).
    pub zip: Option<PathBuf>,
    /// Số file output đã xong (cho label download).
    pub done_count: usize,
    pub total_count: usize,
    pub children: Vec<ChildJob>,
    /// Token kill ffmpeg của job con đang chạy.
    pub cancel: Option<CancellationToken>,
    /// A2/C2: kế hoạch đặt tên của job — "Tên sản phẩm" đã làm sạch (None →
    /// đặt tên mặc định) + mẫu `{ten}{preset}{ngay}{phan}` + ngày tạo job.
    /// Dùng để sinh tên mọi output, tên file zip tải về và API xem trước.
    pub name_plan: OutputNamePlan,
    /// B2: run_job còn bước cuối (nén zip, dọn file) — mọi job con đã xong
    /// nhưng cha CHƯA chuyển "done", để UI không báo xong khi chưa có zip
    /// (job chia phần có nhiều file, bước nén thấy rõ). `finish()` gỡ cờ.
    pub finalizing: bool,
    /// B4: ghi chú không nghiêm trọng biết được sau khi tạo job (vd. crossfade
    /// điểm nối bị tắt vì chuỗi video quá ngắn) — UI hiện khi job xong.
    pub notes: Vec<String>,
    /// C3: encoder video thật sự dùng cho pass cuối (đã chọn theo máy) — UI
    /// hiện trong log job; pipeline tự thử lại libx264 nếu encoder GPU lỗi.
    pub encoder: crate::encoder::VideoEncoder,
    /// C3: job là bản xem thử 10 giây (`POST /api/preview`) — không lưu vào kho,
    /// file tạm tự xoá sau [`crate::preview::PREVIEW_TTL_SECS`] giây.
    pub preview: bool,
    /// C4: thứ tự tạo job — hàng đợi FIFO + hiển thị (mới nhất = seq lớn nhất).
    pub seq: u64,
    /// C4: nhãn hiển thị trong hàng đợi ("Xuất video" / tên file nguồn của
    /// biến thể / "Bản xem thử 10 giây — <preset>").
    pub label: String,
    /// C4: dữ liệu thử lại (Some với job xuất — bản xem trước không thử lại).
    pub retry: Option<Arc<RetryPayload>>,
    /// F3: kết quả job ASR (`POST /api/asr`) — JSON {cues[], srt, ass, ...}
    /// chỉ có khi job là job nhận dạng phụ đề.
    pub asr: Option<Arc<serde_json::Value>>,
    /// Phân loại lỗi (chỉ có nghĩa khi `status == Error`) — CLI headless dựa
    /// vào đây để chọn mã thoát: lỗi đầu vào → 1, lỗi render/ffmpeg → 2.
    pub error_kind: JobErrorKind,
}

/// Phân loại lỗi của job.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum JobErrorKind {
    /// Lỗi render: ffmpeg, đĩa, encoder — không do file đầu vào.
    #[default]
    Render,
    /// Lỗi đầu vào: file hỏng/không đúng loại, preset không giải được, các
    /// clip khác kích thước khi dùng preset "giữ nguyên gốc".
    Input,
}

/// Sự kiện của job cho CLI headless (`render --json`: mỗi dòng stdout là một
/// sự kiện). Store chỉ tự phát `Output` ngay khi file hoàn tất; các sự kiện
/// còn lại (`Progress`, `Error`, `Done`) do CLI dựng từ trạng thái job.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "event", rename_all = "lowercase")]
pub enum JobEvent {
    Progress {
        /// 0–100, số nguyên (chỉ phát khi giá trị thay đổi).
        percent: u32,
    },
    Output {
        /// Tên file output đã hoàn tất.
        file: String,
    },
    Error {
        message: String,
    },
    Done,
}

#[derive(Debug, Clone, Serialize)]
pub struct JobStatusResponse {
    /// C4: id của job (dạng string) — UI hàng đợi cần để huỷ/thử lại/xoá.
    pub id: String,
    pub status: JobStatus,
    pub progress: f64,
    pub done_count: usize,
    pub total_count: usize,
    pub children: Vec<ChildJob>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// F2: mã lỗi ổn định khi `status == error` — `ffmpeg_failed` (render,
    /// encoder, đĩa) hoặc `invalid_input` (file đầu vào, preset).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<&'static str>,
    /// Có zip sẵn sàng để tải (>= 2 file done).
    pub has_zip: bool,
    /// B4: ghi chú không nghiêm trọng (rỗng → không gửi).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// C3: encoder video đang dùng (tên codec ffmpeg) — UI hiện trong log job.
    pub encoder: crate::encoder::VideoEncoder,
    /// C3: đây là bản xem thử (không vào kho, tự xoá sau 10 phút).
    pub preview: bool,
    /// C4: nhãn hiển thị trong hàng đợi.
    pub label: String,
    /// C4: vị trí trong hàng đợi (1 = kế tiếp) — chỉ có khi đang chờ.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub queue_pos: Option<usize>,
    /// C4: thứ tự tạo (hàng đợi sắp theo số này).
    pub seq: u64,
    /// F3: kết quả nhận dạng phụ đề (chỉ job `/api/asr`): cues/srt/ass/cảnh báo.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asr: Option<serde_json::Value>,
}

impl From<&Job> for JobStatusResponse {
    fn from(j: &Job) -> Self {
        Self {
            id: j.id.to_string(),
            status: j.status,
            progress: j.progress,
            done_count: j.done_count,
            total_count: j.total_count,
            children: j.children.clone(),
            error: j.error.clone(),
            error_code: (j.status == JobStatus::Error).then_some(match j.error_kind {
                JobErrorKind::Render => crate::error::CODE_FFMPEG_FAILED,
                JobErrorKind::Input => crate::error::CODE_INVALID_INPUT,
            }),
            has_zip: j.zip.is_some(),
            notes: j.notes.clone(),
            encoder: j.encoder,
            preview: j.preview,
            label: j.label.clone(),
            queue_pos: None,
            seq: j.seq,
            asr: j.asr.as_ref().map(|v| (**v).clone()),
        }
    }
}

/// Store chia sẻ giữa các route và các task chạy nền.
#[derive(Clone)]
pub struct JobStore {
    jobs: Arc<RwLock<HashMap<Uuid, Job>>>,
    /// A3: giới hạn kho — run_job cần dọn sau mỗi job con mà không nhận
    /// AppState; giữ tham chiếu SettingsStore (None trong unit test).
    settings: Option<crate::storage::SettingsStore>,
    /// C3: encoder video dò thấy trên máy này lúc khởi động (luôn có libx264).
    /// Chưa dò (unit test) → chỉ libx264.
    encoders: Arc<Vec<crate::encoder::VideoEncoder>>,
    /// C4: cổng chạy song song — tối đa `max_jobs` job chạy cùng lúc; job khác
    /// chờ FIFO theo `seq` ([`JobStore::acquire_job_slot`]).
    gate: Arc<tokio::sync::Semaphore>,
    /// C4: số job tối đa chạy cùng lúc (RVM_MAX_JOBS, 1..=4 — hiện trong API).
    max_jobs: usize,
    /// C4: đếm thứ tự job đã tạo (gán vào `Job.seq` khi insert).
    seq: Arc<std::sync::atomic::AtomicU64>,
    /// CLI headless (`render`): có giá trị → output chuyển thẳng ra thư mục
    /// này thay vì vào kho video; không nén zip, không dọn kho.
    output_dir: Option<PathBuf>,
    /// CLI headless: kênh báo file output đã hoàn tất (mỗi file một sự kiện).
    events: Option<tokio::sync::mpsc::UnboundedSender<JobEvent>>,
}

impl JobStore {
    pub fn new() -> Self {
        let max_jobs = parse_max_jobs(std::env::var("RVM_MAX_JOBS").ok().as_deref());
        Self {
            jobs: Arc::new(RwLock::new(HashMap::new())),
            settings: None,
            encoders: Arc::new(vec![crate::encoder::VideoEncoder::Libx264]),
            gate: Arc::new(tokio::sync::Semaphore::new(max_jobs)),
            max_jobs,
            seq: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            output_dir: None,
            events: None,
        }
    }

    /// Chế độ headless của CLI `render`: output đưa thẳng ra `dir`, mỗi file
    /// hoàn tất báo qua `events`. Không đụng kho video của app.
    pub fn with_output_dir(
        mut self,
        dir: PathBuf,
        events: tokio::sync::mpsc::UnboundedSender<JobEvent>,
    ) -> Self {
        self.output_dir = Some(dir);
        self.events = Some(events);
        self
    }

    /// Thư mục nhận output khi chạy headless (None → lưu vào kho video như thường).
    pub fn output_dir(&self) -> Option<&std::path::Path> {
        self.output_dir.as_deref()
    }

    /// Phân loại lỗi của job (chỉ có nghĩa khi job đang ở trạng thái lỗi).
    pub async fn error_kind(&self, id: &Uuid) -> Option<JobErrorKind> {
        self.jobs.read().await.get(id).map(|j| j.error_kind)
    }

    /// C4: số job tối đa chạy cùng lúc (RVM_MAX_JOBS, mặc định 1, tối đa 4).
    pub fn max_jobs(&self) -> usize {
        self.max_jobs
    }

    /// C3: gắn danh sách encoder đã dò (main gọi sau `encoder::detect_available`).
    pub fn with_encoders(mut self, encoders: Vec<crate::encoder::VideoEncoder>) -> Self {
        self.encoders = Arc::new(crate::encoder::working_encoders(&encoders, |_| true));
        self
    }

    /// C3: encoder dùng được trên máy này (libx264 luôn đứng đầu).
    pub fn encoders(&self) -> Vec<crate::encoder::VideoEncoder> {
        self.encoders.as_ref().clone()
    }

    /// A3: gắn settings vào store (main gọi sau khi load settings.json).
    pub fn with_settings(mut self, s: crate::storage::SettingsStore) -> Self {
        self.settings = Some(s);
        self
    }

    /// A3: snapshot giới hạn hiện tại (None khi không cấu hình — bỏ qua dọn).
    fn settings_snapshot(&self) -> Option<crate::storage::LibrarySettings> {
        self.settings.as_ref().map(|s| s.inner_blocking_get())
    }

    pub async fn insert(&self, mut job: Job) {
        // C4: thứ tự tạo — hàng đợi FIFO sắp theo số này.
        job.seq = self.seq.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.jobs.write().await.insert(job.id, job);
    }

    pub async fn get_status(&self, id: &Uuid) -> Option<JobStatusResponse> {
        let jobs = self.jobs.read().await;
        let job = jobs.get(id)?;
        let mut resp: JobStatusResponse = job.into();
        if resp.status == JobStatus::Queued {
            resp.queue_pos = Some(
                1 + jobs
                    .values()
                    .filter(|j| j.status == JobStatus::Queued && j.seq < job.seq)
                    .count(),
            );
        }
        Some(resp)
    }

    /// C4: danh sách mọi job cho `/api/queue` — mới nhất trước, job đang chờ
    /// kèm vị trí (1 = kế tiếp được chạy).
    pub async fn queue_snapshot(&self) -> Vec<JobStatusResponse> {
        let jobs = self.jobs.read().await;
        let mut queued: Vec<u64> = jobs
            .values()
            .filter(|j| j.status == JobStatus::Queued)
            .map(|j| j.seq)
            .collect();
        queued.sort_unstable();
        let mut out: Vec<JobStatusResponse> = jobs
            .values()
            .map(|j| {
                let mut r: JobStatusResponse = j.into();
                if r.status == JobStatus::Queued {
                    r.queue_pos = Some(1 + queued.iter().position(|s| *s == j.seq).unwrap_or(0));
                }
                r
            })
            .collect();
        out.sort_by_key(|r| std::cmp::Reverse(r.seq));
        out
    }

    /// C4: chờ slot hàng đợi (tối đa `RVM_MAX_JOBS` job chạy cùng lúc). Trả về
    /// permit giữ slot — thả khi job xong/lỗi/huỷ. Job bị huỷ/bị xoá/không còn
    /// "queued" khi đang chờ → None (không chạy, không tốn slot).
    /// Có slot → job chuyển sang Running ngay để UI thấy nó thật sự chạy.
    pub async fn acquire_job_slot(&self, id: &Uuid) -> Option<tokio::sync::OwnedSemaphorePermit> {
        let permit = self
            .gate
            .clone()
            .acquire_owned()
            .await
            .expect("semaphore hàng đợi không bao giờ bị đóng");
        {
            let jobs = self.jobs.read().await;
            match jobs.get(id) {
                Some(j) if j.status == JobStatus::Queued => {}
                _ => return None,
            }
        }
        self.update(id, |j| {
            if j.status == JobStatus::Queued {
                j.status = JobStatus::Running;
            }
        })
        .await;
        Some(permit)
    }

    /// C4: đưa job lỗi về trạng thái ban đầu để chạy lại ("Thử lại"). Giữ
    /// nguyên id/children/name_plan; input còn nguyên trong job dir (fail
    /// không dọn khi job có retry). Trả về dữ liệu chạy lại; None khi job
    /// không lỗi hoặc không có retry.
    pub async fn reset_for_retry(&self, id: &Uuid) -> Option<Arc<RetryPayload>> {
        let mut jobs = self.jobs.write().await;
        let job = jobs.get_mut(id)?;
        if job.status != JobStatus::Error {
            return None;
        }
        let payload = job.retry.clone()?;
        job.status = JobStatus::Queued;
        job.error = None;
        job.progress = 0.0;
        job.zip = None;
        job.done_count = 0;
        job.finalizing = true;
        job.cancel = None;
        for c in job.children.iter_mut() {
            c.status = JobStatus::Queued;
            c.progress = 0.0;
            c.error = None;
            c.filename = None;
        }
        Some(payload)
    }

    pub async fn update<F>(&self, id: &Uuid, f: F)
    where
        F: FnOnce(&mut Job),
    {
        let mut jobs = self.jobs.write().await;
        if let Some(job) = jobs.get_mut(id) {
            f(job);
        }
    }

    /// B4: thêm ghi chú không nghiêm trọng cho job (UI hiện khi xong).
    pub async fn add_note(&self, id: &Uuid, note: String) {
        self.update(id, |j| {
            if !j.notes.contains(&note) {
                j.notes.push(note);
            }
        })
        .await;
    }

    /// Lấy đường dẫn zip nếu job xong và có zip.
    pub async fn get_zip(&self, id: &Uuid) -> Option<PathBuf> {
        let jobs = self.jobs.read().await;
        jobs.get(id).and_then(|j| j.zip.clone())
    }

    /// A2/C2: tên file zip tải về theo kế hoạch đặt tên của job ("<Tên sản
    /// phẩm>.zip", hoặc theo mẫu `{ten}{ngay}…`; không tên → `radio_outputs.zip`).
    pub async fn get_output_zip_name(&self, id: &Uuid) -> Option<String> {
        let jobs = self.jobs.read().await;
        jobs.get(id).map(|j| j.name_plan.zip_name())
    }

    /// Lay duong dan 1 file output cua job con (theo preset id): uu tien
    /// workspace (dang render / xong gan day), fallback library/<job_id>/
    /// <preset_id>__<filename> (job cu sau khi workspace da don).
    /// A2: tên hiển thị (tên tải về) của 1 job con — chính là `child.filename`
    /// (đã là "Tên sản phẩm" nếu người dùng đặt), không lẫn tiền tố kho.
    /// `key` = khoá job con (preset_id, hoặc `<preset>.phan<N>` khi chia phần).
    pub async fn get_child_display_name(&self, id: &Uuid, key: &str) -> Option<String> {
        self.child(id, key).await?.filename
    }

    /// Một job con theo khoá.
    pub async fn child(&self, id: &Uuid, key: &str) -> Option<ChildJob> {
        let jobs = self.jobs.read().await;
        jobs.get(id)?
            .children
            .iter()
            .find(|c| c.key == key)
            .cloned()
    }

    /// B2: khoá mọi job con theo thứ tự (xếp thứ tự entry zip).
    pub async fn child_keys(&self, id: &Uuid) -> Vec<String> {
        self.jobs
            .read()
            .await
            .get(id)
            .map(|j| j.children.iter().map(|c| c.key.clone()).collect())
            .unwrap_or_default()
    }

    /// B2: mở rộng các job con theo kế hoạch chia phần: preset có ≥ 2 phần
    /// được thay bằng bấy nhiêu job con (khoá `<preset>.phan<N>`), các job
    /// con khác giữ nguyên. Gọi MỘT lần trong run_job sau khi biết độ dài
    /// audio (create_job tạo job con trước khi probe).
    pub async fn expand_children(&self, id: &Uuid, plans: &HashMap<String, Vec<Span>>) {
        let mut jobs = self.jobs.write().await;
        let Some(job) = jobs.get_mut(id) else { return };
        let mut expanded: Vec<ChildJob> = Vec::with_capacity(job.children.len());
        for c in job.children.drain(..) {
            match plans.get(&c.preset_id) {
                Some(spans) if spans.len() > 1 => {
                    let total = spans.len();
                    for (i, (start, end)) in spans.iter().enumerate() {
                        let index = i + 1;
                        expanded.push(ChildJob {
                            key: ChildJob::part_key(&c.preset_id, index),
                            preset_id: c.preset_id.clone(),
                            label: format!("{} — Phần {index}/{total}", c.label),
                            status: c.status,
                            progress: c.progress,
                            error: None,
                            filename: None,
                            part: Some(ChildPart { index, total, start: *start, end: *end }),
                        });
                    }
                }
                _ => expanded.push(c),
            }
        }
        job.children = expanded;
        recompute_parent(job);
    }

    /// B2: run_job đã xong mọi bước cuối (zip, dọn) → gỡ cờ `finalizing`
    /// và tính lại trạng thái cha (lúc này mới chuyển "done").
    pub async fn finish(&self, id: &Uuid) {
        let mut jobs = self.jobs.write().await;
        if let Some(job) = jobs.get_mut(id) {
            job.finalizing = false;
            recompute_parent(job);
        }
    }

    /// A3: ID (dạng string, trùng tên thư mục trong library/) của mọi job
    /// đang chờ/đang chạy — dọn kho phải bảo vệ output các job này.
    pub async fn active_job_ids(&self) -> Vec<String> {
        let jobs = self.jobs.read().await;
        jobs.iter()
            .filter(|(_, j)| matches!(j.status, JobStatus::Queued | JobStatus::Running))
            .map(|(id, _)| id.to_string())
            .collect()
    }

    /// `key` = khoá job con; file kho lưu theo preset THẬT (`<preset_id>__<filename>`).
    pub async fn get_child_output(&self, id: &Uuid, key: &str) -> Option<PathBuf> {
        let jobs = self.jobs.read().await;
        let job = jobs.get(id)?;
        let child = job.children.iter().find(|c| c.key == key)?;
        let filename = child.filename.as_ref()?.clone();
        let ws_path = job_dir_abs(&job.id).join(&filename);
        if tokio::fs::try_exists(&ws_path).await.unwrap_or(false) {
            return Some(ws_path);
        }
        // Fallback: kho library (output da copy o drain_preset_results).
        let lib = library_dir()
            .join(job.id.to_string())
            .join(format!("{}__{filename}", child.preset_id));
        if tokio::fs::try_exists(&lib).await.unwrap_or(false) {
            return Some(lib);
        }
        None
    }

    /// Đánh dấu cancelled và kill ffmpeg. Trả về true nếu job đang chạy.
    pub async fn cancel(&self, id: &Uuid) -> bool {
        let mut jobs = self.jobs.write().await;
        match jobs.get_mut(id) {
            Some(job) if matches!(job.status, JobStatus::Queued | JobStatus::Running) => {
                job.status = JobStatus::Cancelled;
                // Các job con chưa kịp chạy cũng đánh dấu cancelled cho nhất quán.
                for c in job.children.iter_mut() {
                    if c.status == JobStatus::Queued {
                        c.status = JobStatus::Cancelled;
                    }
                }
                if let Some(token) = job.cancel.as_ref() {
                    token.cancel();
                }
                // KHÔNG `take()` token: pipeline tra token theo job_id cho từng
                // bước còn lại — token đã huỷ giữ lại thì các bước sau dừng
                // ngay, không chạy nốt ffmpeg trên file đã bị dọn.
                true
            }
            _ => false,
        }
    }

    /// Job đã bị huỷ (trạng thái "cancelled")? Mọi lỗi phát sinh SAU khi huỷ
    /// chỉ là hệ quả của việc huỷ — xem [`fail`] và `recompute_parent`.
    pub async fn was_cancelled(&self, id: &Uuid) -> bool {
        let jobs = self.jobs.read().await;
        jobs.get(id).map(|j| j.status == JobStatus::Cancelled).unwrap_or(false)
    }

    /// Xoá job khỏi store, trả về đường dẫn thư mục để caller dọn file.
    pub async fn remove(&self, id: &Uuid) -> Option<PathBuf> {
        let mut job = self.jobs.write().await.remove(id)?;
        if let Some(token) = job.cancel.take() {
            token.cancel();
        }
        Some(job_dir_abs(&job.id))
    }

    /// Kill mọi ffmpeg còn sống (khi tắt app).
    pub async fn kill_all(&self) {
        let mut jobs = self.jobs.write().await;
        for job in jobs.values_mut() {
            if let Some(token) = job.cancel.take() {
                token.cancel();
            }
        }
    }

    async fn get_cancel_token(&self, id: &Uuid) -> Option<CancellationToken> {
        let jobs = self.jobs.read().await;
        jobs.get(id).and_then(|j| j.cancel.clone())
    }

    /// Cập nhật 1 job con theo khoá rồi tính lại tổng trạng thái job cha.
    pub(crate) async fn update_child(&self, id: &Uuid, key: &str, f: impl FnOnce(&mut ChildJob)) {
        let mut jobs = self.jobs.write().await;
        let Some(job) = jobs.get_mut(id) else { return };
        if let Some(child) = job.children.iter_mut().find(|c| c.key == key) {
            f(child);
        }
        recompute_parent(job);
    }

    /// Đánh dấu 1 job con bắt đầu chạy thật (đã có slot) rồi tính lại cha.
    pub(crate) async fn mark_child_running(&self, id: &Uuid, key: &str) {
        self.update_child(id, key, |c| {
            if c.status == JobStatus::Queued {
                c.status = JobStatus::Running;
            }
        })
        .await;
    }

    /// Cập nhật tiến độ job con (được gọi từ callback ffmpeg).
    async fn set_child_progress(&self, id: &Uuid, key: &str, pct: f64) {
        self.update_child(id, key, |c| {
            // Progress chỉ có nghĩa khi con đang chạy — con đã done/error thì
            // giữ nguyên mốc của nó.
            if c.status == JobStatus::Queued || c.status == JobStatus::Running {
                c.progress = pct;
            }
        })
        .await;
    }
}

/// C4: đọc `RVM_MAX_JOBS` — số job chạy cùng lúc. Mặc định 1; kẹp vào
/// 1..=4 (lớn hơn → 4 kèm cảnh báo log; 0/âm/không phải số → 1). Thuần để
/// test; [`JobStore::new`] gọi với biến môi trường thật.
pub fn parse_max_jobs(raw: Option<&str>) -> usize {
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return 1;
    };
    match raw.parse::<u32>() {
        Ok(n) if (1..=4).contains(&n) => n as usize,
        Ok(n) if n > 4 => {
            tracing::warn!("RVM_MAX_JOBS={n} vượt tối đa 4 — dùng 4 job cùng lúc.");
            4
        }
        _ => {
            tracing::warn!("RVM_MAX_JOBS=\"{raw}\" không hợp lệ (1..=4) — dùng mặc định 1.");
            1
        }
    }
}

/// Progress cha từ trung bình các job con — HÀM THUẦN để test riêng.
///
/// Quy tắc "không bao giờ lùi": kẹp 0–100, rồi lấy max với giá trị cha đã
/// báo trước đó. Job con mới bắt đầu (progress về 0) không kéo cha xuống —
/// ví dụ 2 con, con 1 xong (100) + con 2 mới bắt đầu (0) → cha giữ 50 chứ
/// không rơi về 50→0 hay dao động.
pub fn parent_progress(children: &[f64], previous: f64) -> f64 {
    if children.is_empty() {
        return previous.clamp(0.0, 100.0);
    }
    let avg = children.iter().sum::<f64>() / children.len() as f64;
    avg.clamp(0.0, 100.0).max(previous.clamp(0.0, 100.0))
}

/// Tính lại progress/status/done_count của job cha từ các job con.
fn recompute_parent(job: &mut Job) {
    let total = job.children.len();
    if total == 0 {
        return;
    }
    let done = job.children.iter().filter(|c| c.status == JobStatus::Done).count();
    let error = job.children.iter().filter(|c| c.status == JobStatus::Error).count();
    let cancelled = job.children.iter().filter(|c| c.status == JobStatus::Cancelled).count();
    job.done_count = done;
    job.total_count = total;
    let child_p: Vec<f64> = job.children.iter().map(|c| c.progress).collect();
    job.progress = parent_progress(&child_p, job.progress);

    if done + error + cancelled < total {
        // Vẫn còn job con đang chạy/đợi.
        if job.status == JobStatus::Queued {
            job.status = JobStatus::Running;
        }
        return;
    }
    // Tất cả job con đã kết thúc.
    if cancelled > 0 && done + error < total {
        job.status = JobStatus::Cancelled;
        return;
    }
    if error > 0 {
        // Job đã bị huỷ: job con lỗi là hệ quả của việc huỷ (route huỷ dọn
        // thư mục job, các bước còn lại bỏ chạy) → vẫn báo "đã huỷ", không
        // đổi thành "lỗi" / "xong một phần".
        if job.status == JobStatus::Cancelled {
            return;
        }
        if done > 0 {
            // Một phần thành công: vẫn done nhưng kèm thông báo lỗi.
            // (còn `finalizing` → chờ run_job nén zip xong rồi mới done)
            if !job.finalizing {
                job.status = JobStatus::Done;
            }
            // B2: job con là phần chia thì gọi là "file" cho đúng.
            let unit = if job.children.iter().any(|c| c.part.is_some()) { "file" } else { "preset" };
            job.error = Some(format!(
                "{done}/{total} {unit} thành công; {error} {unit} lỗi."
            ));
        } else {
            job.status = JobStatus::Error;
        }
        return;
    }
    // Mọi job con đều xong: zip được tạo ở cuối run_job (cần file thật) —
    // khi còn `finalizing` chỉ nâng tiến độ lên 100, trạng thái "done" chờ
    // `finish()` để UI không thấy "xong" khi chưa có file zip.
    if job.finalizing {
        return;
    }
    job.status = JobStatus::Done;
    job.progress = 100.0;
}

// ---------------------------------------------------------------------------
// Chạy job cha
// ---------------------------------------------------------------------------

/// Thông tin 1 clip sau khi validate (đường dẫn + metadata cần cho pipeline).
pub(crate) struct ClipInfo {
    pub(crate) path: PathBuf,
    pub(crate) duration: f64,
    pub(crate) width: Option<u32>,
    pub(crate) height: Option<u32>,
    pub(crate) rotation: i32,
}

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
            return;
        }
    }
    let wm_text_path = job_dir.join("watermark_text.txt");
    intermediates.push(wm_text_path.clone());
    if options.watermark.active_text() {
        let name = options.watermark.channel_name.trim();
        if let Err(e) = std::fs::write(&wm_text_path, name) {
            fail(&store, &job_id, &format!("Không ghi được file text watermark: {e}")).await;
            return;
        }
    }

    // 1. Validate TỪNG file audio bằng ffprobe (trước khi ghép) + ghi độ dài
    //    GỐC từng file (B4: cần để biết trim có sát mép file không).
    let mut audio_durations: Vec<f64> = Vec::with_capacity(audio_paths.len());
    for (i, p) in audio_paths.iter().enumerate() {
        match probe(p).await {
            Ok(info) if info.has_audio && info.duration > 0.0 => audio_durations.push(info.duration),
            Ok(_) => {
                fail_input(
                    &store,
                    &job_id,
                    &format!("File audio thứ {} không chứa stream audio hợp lệ.", i + 1),
                )
                .await;
                return;
            }
            Err(e) => {
                fail_input(&store, &job_id, &format!("Không đọc được file audio thứ {i}: {e:#}")).await;
                return;
            }
        }
    }

    // Bị cancel trước khi kịp chạy (token chưa đăng ký lúc này → xét cả trạng
    // thái: route huỷ đã dọn thư mục job, chạy tiếp chỉ sinh lỗi oan).
    if store.was_cancelled(&job_id).await {
        tracing::info!(job = %job_id, "Job bị huỷ trước khi chạy");
        return;
    }
    if let Some(token) = store.get_cancel_token(&job_id).await {
        if token.is_cancelled() {
            tracing::info!(job = %job_id, "Job bị huỷ trước khi chạy");
            return;
        }
    }

    // Token huỷ của job cha: đăng ký MỘT lần ở đây. Mỗi bước ffmpeg (trong
    // run_step) lấy token này từ store; các job con song song cùng dùng nó —
    // huỷ job cha = kill đồng loạt mọi ffmpeg đang chạy.
    let parent_token = CancellationToken::new();
    store
        .update(&job_id, |j| j.cancel = Some(parent_token.clone()))
        .await;

    // 1b. Nhiều file audio → ghép nối tiếp thành MỘT file chung bằng concat
    //     filter (chuẩn hoá sample-rate/channel để không lệch nhịp), rồi mọi
    //     pipeline phía sau dùng file chung này như audio duy nhất.
    //     B4: có trim (atrim + fade tại điểm trim) thì chạy bước này cả khi
    //     chỉ có 1 file — `audio_info.duration` bên dưới luôn là độ dài SAU trim.
    let has_trim = options.audio_trim.iter().any(|t| t.index < audio_paths.len());
    // C2: `audio_path` có thể được thay bằng bản đã trộn nhạc nền ở bước 2c.
    let mut audio_path: PathBuf = if audio_paths.len() > 1 || has_trim {
        tracing::info!(job = %job_id, count = audio_paths.len(), trimmed = has_trim, "Ghép {} file audio", audio_paths.len());
        match merge_audios(&store, &job_id, &audio_paths, &options.audio_trim, &audio_durations, &job_dir, &parent_token).await {
            Ok(p) => {
                intermediates.push(p.clone());
                p
            }
            Err(PresetError::Cancelled) => return,
            Err(e) => {
                let msg = match e {
                    PresetError::Fatal(m) | PresetError::Preset(m) => m,
                    PresetError::Cancelled => String::new(),
                };
                fail(&store, &job_id, &msg).await;
                return;
            }
        }
    } else {
        audio_paths[0].clone()
    };

    // Duration chuẩn của audio cuối (file ghép/trim hoặc file đơn) — MỌI phép
    // tính độ dài phía sau (lặp video, chia phần, giới hạn, -t) dùng số này.
    let audio_info = match probe(&audio_path).await {
        Ok(info) => info,
        Err(e) => {
            fail(&store, &job_id, &format!("Không đọc được file audio: {e:#}")).await;
            return;
        }
    };
    if !audio_info.has_audio || audio_info.duration <= 0.0 {
        fail(
            &store,
            &job_id,
            "File audio không chứa stream audio hợp lệ (duration <= 0).",
        )
        .await;
        return;
    }
    // B4: đối chiếu độ dài file đã ghép/trim với tổng độ dài SAU trim dự kiến
    //     (chênh > 0.5s → log cảnh báo; mọi tính toán vẫn dùng số đo thật).
    let expected_audio: f64 = (0..audio_paths.len())
        .map(|i| ffmpeg::trimmed_len(&options.audio_trim, i, audio_durations[i]))
        .sum();
    if has_trim && (audio_info.duration - expected_audio).abs() > 0.5 {
        tracing::warn!(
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
        tracing::info!(job = %job_id, "Sinh phụ đề tự động bằng ASR…");
        let asr_opts = asr_render_opts(&options.subtitle);
        match generate_srt_auto(&audio_path, audio_info.duration, &asr_opts, &parent_token).await {
            Ok(srt_path) => {
                tracing::info!(job = %job_id, "ASR sinh phụ đề: {}", srt_path.display());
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
                tracing::warn!(job = %job_id, "ASR phụ đề lỗi: {msg}");
                store.update(&job_id, |j| {
                    j.error = Some(format!(
                        "Phụ đề tự động lỗi ({msg}) — đã xuất không kèm phụ đề."
                    ));
                })
                .await;
            }
            }
        }
    }

    // 2. Giải quyết các preset thành đích render (sớm để lỗi cú pháp hiện ngay).
    let mut targets: Vec<RenderTarget> = Vec::new();
    for choice in &options.presets {
        match registry.resolve_target(&choice.id, choice.custom_width, choice.custom_height) {
            Ok(t) => {
                // Tránh trùng preset_id (2 lựa chọn giống nhau).
                if targets.iter().any(|t2| t2.preset_id == t.preset_id) {
                    fail_input(&store, &job_id, &format!("Preset \"{}\" được chọn 2 lần.", t.preset_id)).await;
                    return;
                }
                targets.push(t);
            }
            Err(e) => {
                fail_input(&store, &job_id, &e).await;
                return;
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
    tracing::info!(job = %job_id, encoder = %options.audio().video_encoder().name(), "Encoder video của job");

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
        return;
    }
    if !split_plans.is_empty() {
        store.expand_children(&job_id, &split_plans).await;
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
        match mix_audio(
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
        {
            Ok(p) => {
                // Bản trộn phải đúng độ dài radio (±0.5s) — lệch là lỗi của
                // ffmpeg/bản ghi, không âm thầm cắt mất nội dung.
                match probe(&p).await {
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
                        return;
                    }
                    Err(e) => {
                        fail(&store, &job_id, &format!("Không đọc được bản trộn nhạc nền: {e:#}")).await;
                        return;
                    }
                }
                intermediates.push(p.clone());
                audio_path = p;
                options.audio = Some(AudioOptions { volume: 100.0, ..options.audio() });
            }
            Err(PresetError::Cancelled) => return,
            Err(e) => {
                let msg = match e {
                    PresetError::Fatal(m) | PresetError::Preset(m) => m,
                    PresetError::Cancelled => String::new(),
                };
                fail(&store, &job_id, &msg).await;
                return;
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
                return;
            }
            Err(e) => {
                fail_input(&store, &job_id, &format!("Không đọc được file video thứ {i}: {e:#}")).await;
                return;
            }
        }
    }
    // Với preset "giữ nguyên gốc", các clip phải cùng kích thước thì concat
    // mới hoạt động — báo lỗi rõ thay vì để ffmpeg lỗi mơ hồ.
    // (audio_only cũng width=None nhưng không cần clip, loại khỏi kiểm tra.)
    if let Some(msg) = original_size_mismatch(&targets, &clips) {
        fail_input(&store, &job_id, &msg).await;
        return;
    }

    let clips = Arc::new(clips);

    // 4. Tách preset: kích thước cố định (dùng chung chuỗi ghép) vs giữ nguyên gốc.
    //    A1: preset "audio_only" đi nhánh riêng (xuất MP3, không đụng video).
    let mut ok_outputs: Vec<(String, PathBuf)> = Vec::new();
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
    // B2: tiến độ bước dựng chuỗi chung cộng dồn cho MỌI job con của các
    // preset cố định — kể cả các phần của preset được chia (khoá `.phanN`).
    let fixed_keys: Vec<String> = fixed
        .iter()
        .flat_map(|t| parts_for(t, &split_plans))
        .map(|p| p.key)
        .collect();

    // (intermediates đã khai báo ở Giai đoạn 3.)

    // 4a. Chuỗi ghép chung cho mọi preset cố định: chuẩn hoá + ghép MỘT lần
    //     ở khung lớn nhất của nhóm (thay vì lặp N lần cho từng preset).
    let fps_common = fixed.iter().map(|t| t.fps).max().unwrap_or(30);
    let chain_common: Option<PathBuf> = if fixed.is_empty() {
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
            Err(PresetError::Cancelled) => return,
            Err(PresetError::Fatal(msg)) => {
                fail(&store, &job_id, &msg).await;
                return;
            }
            Err(PresetError::Preset(msg)) => {
                // Lỗi chuỗi chung đánh chết mọi preset cố định → fail cả job.
                fail(&store, &job_id, &msg).await;
                return;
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
                        PresetError::Cancelled => return,
                        PresetError::Fatal(m) | PresetError::Preset(m) => {
                            fail(&store, &job_id, &m).await;
                            return;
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

    // F4: audio thực sự dùng sau trim — cho caption/ghi công theo từng phần.
    let audio_usage = crate::caption::AudioUsage {
        lengths: (0..audio_paths.len())
            .map(|i| ffmpeg::trimmed_len(&options.audio_trim, i, audio_durations[i]))
            .collect(),
        bgm_used: uploads.bgm.is_some() && options.mix.bgm_volume > 0.0,
    };

    // 4b. Render từng preset cố định SONG SONG từ chuỗi dùng chung — giới
    //     hạn đồng thời bằng Semaphore (mặc định ncpu/2, tối đa 4; ép bằng
    //     biến môi trường RVM_MAX_PARALLEL). Mỗi ffmpeg x264 tự dùng nhiều
    //     luồng CPU nên K quá lớn chỉ giành CPU nhau, không nhanh hơn.
    //     B2: preset được chia thì MỖI PHẦN là một task riêng (job con riêng,
    //     cùng semaphore) — video lặp từ đầu chuỗi, audio lấy đúng đoạn.
    {
        let sem = Arc::new(tokio::sync::Semaphore::new(max_parallel_presets()));
        let mut set: tokio::task::JoinSet<Vec<PartResult>> = tokio::task::JoinSet::new();
        for target in &fixed {
            // Ngữ cảnh khung cho overlay: kích thước preset + safe-zone của preset.
            let frame = FrameCtx::new(
                target.width.unwrap_or(1080),
                target.height.unwrap_or(1920),
                registry_safe(&registry, &target.preset_id),
            );
            for part in parts_for(target, &split_plans) {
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
                        &job_dir, &name_plan, multi, part.part.as_ref(), final_base,
                    )
                    .await;
                    // F4: file đi kèm (ảnh bìa/caption/ghi công) cạnh output.
                    if let Ok(out) = &res {
                        generate_side_files(
                            &store, &job_id, &options, &uploads, &target, part.part.as_ref(),
                            &name_plan, &audio_usage, out,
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
                return;
            }
            Err(msg) => {
                fail(&store, &job_id, &msg).await;
                return;
            }
        }
    }



    // 4c. Render preset "giữ nguyên gốc" — pipeline riêng (không scale),
    //     song song như 4b. B2: chuỗi (chuẩn hoá + ghép) dựng MỘT lần cho
    //     preset rồi pass cuối chạy cho từng phần trong cùng task (tránh
    //     chuẩn hoá lại clip cho mỗi phần); mỗi phần vẫn là job con riêng.
    {
        let sem = Arc::new(tokio::sync::Semaphore::new(max_parallel_presets()));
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
                let mut chain: Option<PreparedOriginal> = None;
                for (i, part) in parts.into_iter().enumerate() {
                    let keys_left: Vec<String> = keys.iter().skip(i + 1).cloned().collect();
                    let key = part.key.clone();
                    // Có slot → job con này bắt đầu chạy thật (queued → running).
                    store.mark_child_running(&job_id, &key).await;
                    let res = render_preset_original(
                        &store, &job_id, &target, &clips, &audio_path, &uploads, &frame,
                        &overlay_text_path, &wm_text_path, audio_info.duration, &options,
                        &job_dir, &name_plan, multi, part.part.as_ref(), &mut chain,
                    )
                    .await;
                    // F4: file đi kèm (ảnh bìa/caption/ghi công) cạnh output.
                    if let Ok(out) = &res {
                        generate_side_files(
                            &store, &job_id, &options, &uploads, &target, part.part.as_ref(),
                            &name_plan, &audio_usage, out,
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
                return;
            }
            Err(msg) => {
                fail(&store, &job_id, &msg).await;
                return;
            }
        }
    }



    // 4c. A1 — preset "Tách âm thanh": xuất MP3 trực tiếp từ audio đã ghép.
    //     Chạy song song với các preset video ở trên (chỉ 1 ffmpeg nhẹ, không
    //     qua semaphore vì gần như không ăn CPU/IO như encode x264).
    if !audio_only_targets.is_empty() {
        let mut set: tokio::task::JoinSet<Vec<PartResult>> = tokio::task::JoinSet::new();
        for target in &audio_only_targets {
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
                        &name_plan, &audio_usage, out,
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
                return;
            }
            Err(msg) => {
                fail(&store, &job_id, &msg).await;
                return;
            }
        }
    }

    // 5. Zip nếu >= 2 file done. Tên file zip tải về: "Tên sản phẩm".zip khi
    //    người dùng đặt tên (job.zip tên vật lý trên đĩa giữ nguyên — route
    //    download sẽ gắn Content-Disposition đúng).
    //    Entry trong zip đặt THẲNG tên file output (đã chứa preset khi nhiều
    //    preset) — không bọc thêm thư mục <preset>/ vì tên đã mang preset.
    //    B2: khi nhiều preset CÓ chia phần → gom vào thư mục con từng preset
    //    (`<preset>/<tên>_phan1.mp4`) cho dễ nhìn; entry xếp theo thứ tự job
    //    con (preset theo thứ tự chọn, phần theo thứ tự số).
    if ok_outputs.len() >= 2 && store.output_dir().is_none() {
        let zip_path = job_dir.join("outputs.zip");
        let has_parts = split_plans.values().any(|p| p.len() > 1);
        let use_folders = has_parts && targets.len() > 1;
        let order = store.child_keys(&job_id).await;
        let mut sorted = ok_outputs.clone();
        sorted.sort_by_key(|(key, _)| order.iter().position(|k| k == key).unwrap_or(usize::MAX));
        // (tên entry, khoá job con, đường dẫn, đọc-thường: file đi kèm không
        // dùng fallback theo tên video được.)
        let mut entries: Vec<(String, String, PathBuf, bool)> =
            Vec::with_capacity(sorted.len() * 2);
        for (key, p) in &sorted {
            let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let folder = if use_folders {
                Some(
                    store
                        .child(&job_id, key)
                        .await
                        .map(|c| c.preset_id)
                        .unwrap_or_else(|| {
                            key.split_once(".phan")
                                .map(|(b, _)| b.to_string())
                                .unwrap_or_else(|| key.clone())
                        }),
                )
            } else {
                None
            };
            let entry_name = |n: String| match &folder {
                Some(f) => format!("{f}/{n}"),
                None => n,
            };
            entries.push((entry_name(name), key.clone(), p.clone(), false));
            // F4: file đi kèm cùng stem video (ảnh bìa/caption/ghi công).
            if let Some(stem) = p.file_stem().map(|s| s.to_string_lossy().into_owned()) {
                for ext in ["jpg", "txt", "credits.txt"] {
                    let side = p.with_file_name(format!("{stem}.{ext}"));
                    if side.is_file() {
                        let sname =
                            side.file_name().unwrap_or_default().to_string_lossy().into_owned();
                        entries.push((entry_name(sname), key.clone(), side, true));
                    }
                }
            }
        }
        let mut writer = crate::zipwriter::ZipWriter::new(std::io::BufWriter::new(
            match std::fs::File::create(&zip_path) {
                Ok(f) => f,
                Err(e) => {
                    fail(&store, &job_id, &format!("Không tạo được file zip: {e}")).await;
                    return;
                }
            },
        ));
        for (name, key, path, plain) in &entries {
            let data = if *plain {
                match tokio::fs::read(path).await {
                    Ok(d) => d,
                    Err(e) => {
                        tracing::warn!(job = %job_id, "Bỏ qua file đi kèm {name}: {e}");
                        continue;
                    }
                }
            } else {
                match read_output_bytes(&store, &job_id, key, path).await {
                    Ok(d) => d,
                    Err(e) => {
                        fail(&store, &job_id, &format!("Không nén được {name}: {e}")).await;
                        return;
                    }
                }
            };
            if let Err(e) = writer.add_bytes(name, &data) {
                fail(&store, &job_id, &format!("Không nén được {name}: {e}")).await;
                return;
            }
        }
        if let Err(e) = writer.finish() {
            fail(&store, &job_id, &format!("Không hoàn tất zip: {e}")).await;
            return;
        }
        store.update(&job_id, |j| j.zip = Some(zip_path)).await;
    }

    // 6. Dọn đúng các file trung gian đã tạo (clip chuẩn hoá, chuỗi ghép, list).
    for p in &intermediates {
        let _ = tokio::fs::remove_file(p).await;
    }

    // 6b. Job thanh cong: output da copy vao library (drain_preset_results),
    //     moi input/trung gian khong con tac dung - don ca thu muc, CHI GIU
    //     outputs.zip (route /download zip dang phuc vu tu day). Khong don
    //     thi workspace phinh to vo han khi app lau dai.
    if !ok_outputs.is_empty() {
        let dir = job_dir_abs(&job_id);
        let keep_zip = dir.join("outputs.zip");
        let mut entries = match tokio::fs::read_dir(&dir).await {
            Ok(rd) => rd,
            Err(_) => {
                tracing::info!(job = %job_id, "Job cha hoan tat: {} output", ok_outputs.len());
                store.finish(&job_id).await;
                return;
            }
        };
        while let Ok(Some(e)) = entries.next_entry().await {
            let p = e.path();
            if p == keep_zip {
                continue;
            }
            if p.is_dir() {
                let _ = tokio::fs::remove_dir_all(&p).await;
            } else {
                let _ = tokio::fs::remove_file(&p).await;
            }
        }
    }
    tracing::info!(job = %job_id, "Job cha hoan tat: {} output", ok_outputs.len());
    // B2: mọi bước cuối đã xong (zip đã có) → mới chuyển job sang "done".
    store.finish(&job_id).await;
}

/// Đọc bytes một output để nén zip. File trong workspace có thể bị chương
/// trình bên ngoài (phần mềm diệt virus, công cụ đồng bộ hoá thư mục) khoá
/// hoặc dời đi trong giây lát → thử lại vài lần; vẫn lỗi thì lấy bản đã copy
/// vào kho khi job con xong (kho là nơi lưu lâu dài, workspace chỉ là tạm).
async fn read_output_bytes(
    store: &JobStore,
    job_id: &Uuid,
    key: &str,
    path: &std::path::Path,
) -> std::io::Result<Vec<u8>> {
    let fallback = store
        .child(job_id, key)
        .await
        .and_then(|c| {
            c.filename
                .map(|f| library_dir().join(job_id.to_string()).join(format!("{}__{f}", c.preset_id)))
        });
    read_with_fallback(path, fallback.as_deref()).await
}

/// Bản thuần của [read_output_bytes]: `fallback` = bản trong kho (nếu có).
async fn read_with_fallback(
    path: &std::path::Path,
    fallback: Option<&std::path::Path>,
) -> std::io::Result<Vec<u8>> {
    const ATTEMPTS: usize = 6;
    let use_fallback = |why: String| async move {
        match fallback {
            Some(f) => match tokio::fs::read(f).await {
                Ok(data) => {
                    tracing::warn!(
                        "File output trong workspace không đọc được ({why}) — nén từ bản trong kho."
                    );
                    Some(data)
                }
                Err(e) => {
                    tracing::warn!("Không đọc được {} để nén thay thế: {e}", f.display());
                    None
                }
            },
            None => None,
        }
    };
    let mut last: Option<std::io::Error> = None;
    for _ in 0..ATTEMPTS {
        match tokio::fs::read(path).await {
            Ok(data) if !data.is_empty() => return Ok(data),
            Ok(_) => {
                // File 0 byte: ffmpeg có thể còn ghi nốt (moov) — chờ thêm.
                last = Some(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    format!("{} rỗng (0 byte)", path.display()),
                ));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                // File không còn trong workspace mà kho đã có bản → dùng luôn.
                let why = format!("{}: {e}", path.display());
                if let Some(data) = use_fallback(why).await {
                    return Ok(data);
                }
                last = Some(e);
            }
            Err(e) => last = Some(e),
        }
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }
    let err = last.unwrap_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::NotFound, format!("không đọc được {}", path.display()))
    });
    if let Some(data) = use_fallback(format!("{}: {err}", path.display())).await {
        return Ok(data);
    }
    Err(err)
}

// ---------------------------------------------------------------------------
// B2 — chia phần
// ---------------------------------------------------------------------------

/// Một đầu việc render: cả preset (không chia) hoặc một phần của preset.
#[derive(Debug, Clone)]
struct PartRender {
    /// Khoá job con tương ứng.
    key: String,
    /// None = toàn audio trong một file; Some = một phần khi chia.
    part: Option<ChildPart>,
}

/// Độ dài output của một phần (hoặc của cả preset khi không chia): dùng để
/// biết chuỗi video có phải lặp không (B4) và để vẽ thanh tiến độ.
fn part_out_duration(part: Option<&ChildPart>, audio_duration: f64, max_duration_sec: Option<u64>) -> f64 {
    part
        .map(|p| p.end - p.start)
        .unwrap_or_else(|| ffmpeg::out_duration(audio_duration, max_duration_sec))
}

/// Các phần cần render của một preset theo kế hoạch chia (1 phần khi không chia).
fn parts_for(target: &RenderTarget, plans: &HashMap<String, Vec<Span>>) -> Vec<PartRender> {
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

/// Preset có cần chia không: có giới hạn, audio dài hơn giới hạn, và không
/// phải preset "chỉ audio" (MP3 không có video để chia theo yêu cầu này).
fn needs_split(target: &RenderTarget, audio_duration: f64) -> bool {
    !crate::presets::is_audio_only(&target.preset_id)
        && target
            .max_duration_sec
            .is_some_and(|max| max > 0 && audio_duration > max as f64 + 1e-6)
}

/// Lập kế hoạch chia cho mọi preset vượt giới hạn (chế độ "split"): trả về
/// `preset_id → [(start, end), …]` (chỉ chứa preset CÓ kế hoạch chia). Dò im
/// lặng đúng MỘT lần cho cả audio, chỉ khi có preset chưa có điểm cắt tay.
/// Điểm cắt tay không hợp lệ (tạo phần vượt giới hạn) → quay về chia tự động
/// và báo qua `job.error` (không làm chết job).
#[allow(clippy::too_many_arguments)]
async fn plan_splits_for_job(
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
    let over: Vec<&RenderTarget> = targets.iter().filter(|t| needs_split(t, audio_duration)).collect();
    if over.is_empty() {
        return plans;
    }
    let needs_silences = over.iter().any(|t| options.split.cuts.get(&t.preset_id).map_or(true, |c| c.is_empty()));
    let silences: Vec<Span> = if needs_silences {
        tracing::info!(job = %job_id, "Chia phần: dò im lặng trên audio…");
        match split::detect_silences(audio_path, parent_token).await {
            Ok(s) => {
                tracing::info!(job = %job_id, count = s.len(), "Dò được {} đoạn im lặng", s.len());
                s
            }
            Err(e) => {
                if !parent_token.is_cancelled() {
                    tracing::warn!(job = %job_id, "Dò im lặng lỗi ({e}) — chia đúng mốc đều.");
                }
                Vec::new()
            }
        }
    } else {
        Vec::new()
    };
    for t in over {
        let max = t.max_duration_sec.unwrap_or(0) as f64;
        let manual = options.split.cuts.get(&t.preset_id).filter(|c| !c.is_empty());
        let plan = match manual {
            Some(cuts) => match split::plan_from_cuts(audio_duration, max, cuts) {
                Ok(p) if p.len() >= 2 => p,
                Ok(_) => split::plan_splits(audio_duration, max, &silences),
                Err(msg) => {
                    tracing::warn!(job = %job_id, preset = %t.preset_id, "Điểm cắt tay không dùng được: {msg}");
                    store
                        .update(job_id, |j| {
                            j.error = Some(format!(
                                "Điểm cắt tay của \"{}\" không hợp lệ ({msg}) — đã chia tự động.",
                                t.label
                            ));
                        })
                        .await;
                    split::plan_splits(audio_duration, max, &silences)
                }
            },
            None => split::plan_splits(audio_duration, max, &silences),
        };
        if plan.len() > 1 {
            tracing::info!(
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
struct PreparedOriginal {
    norm_paths: Vec<PathBuf>,
    chain_path: PathBuf,
    list_path: Option<PathBuf>,
    single_source: Option<PathBuf>,
    /// Độ dài chuỗi đã ghép (ffprobe) — biết output có phải lặp không (B4).
    chain_duration: f64,
    /// B4: đơn vị lặp có crossfade (dựng lười khi có phần cần lặp).
    loop_unit: Option<PathBuf>,
}

impl PreparedOriginal {
    fn chain(&self) -> &std::path::Path {
        self.single_source.as_deref().unwrap_or(&self.chain_path)
    }
}

/// Xoá các thư mục job mồ côi trong `ws_dir` (mặc định `workspace_dir()`) —
/// tàn dư của lần chạy trước bị kill đột ngột (mất điện, kill -9, crash).
/// Được gọi NGAY lúc khởi động, trước khi nhận job mới: lúc này chưa có job
/// nào đang chạy nên mọi thư mục con đều là rác an toàn để xoá (output tốt
/// đã nằm trong library/). Trả về số thư mục đã xoá.
pub fn cleanup_orphan_job_dirs() -> usize {
    cleanup_orphans_in(&workspace_dir())
}

/// Bản có tham số của [cleanup_orphan_job_dirs] — unit test dùng thư mục tạm.
fn cleanup_orphans_in(ws_dir: &std::path::Path) -> usize {
    let rd = match std::fs::read_dir(ws_dir) {
        Ok(rd) => rd,
        Err(e) => {
            tracing::warn!("Không đọc được workspace để dọn mồ côi: {e}");
            return 0;
        }
    };
    let mut removed = 0usize;
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            match std::fs::remove_dir_all(&p) {
                Ok(()) => removed += 1,
                Err(err) => {
                    tracing::warn!("Không dọn được thư mục mồ côi {}: {err}", p.display());
                }
            }
        }
    }
    if removed > 0 {
        tracing::info!("Đã dọn {removed} thư mục job mồ côi từ lần chạy trước.");
    }
    removed
}

/// Safe-zone của preset theo id (original/custom → None).
pub(crate) fn registry_safe(registry: &Registry, preset_id: &str) -> Option<crate::presets::SafeZone> {
    // preset_id của custom là "custom_WxH" — không có trong registry.
    registry.get(preset_id).and_then(|p| p.safe_zone)
}

/// Số preset render song song tối đa. Mỗi ffmpeg x264 tự dùng nhiều luồng CPU
/// nên K quá lớn chỉ giành CPU nhau: mặc định `ncpu/2`, chặn trong 1..=4.
/// Ép số cụ thể bằng biến môi trường `RVM_MAX_PARALLEL` (1–8).
fn max_parallel_presets() -> usize {
    if let Ok(v) = std::env::var("RVM_MAX_PARALLEL") {
        if let Ok(n) = v.trim().parse::<usize>() {
            if (1..=8).contains(&n) {
                return n;
            }
        }
    }
    let ncpu = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    (ncpu / 2).clamp(1, 4)
}

/// Kết quả một job con trả về từ task render: (khoá job con, output).
type PartResult = (String, Result<PathBuf, PresetError>);

/// Thu kết quả các task preset đã spawn (4b/4c): cập nhật status từng job con
/// ngay khi nó xong. Mỗi task trả về 1 hoặc nhiều job con (B2: task của preset
/// "giữ nguyên gốc" chạy tuần tự các phần). Trả về:
/// - `Ok(Some(outputs))` — loạt chạy xong bình thường (`(khoá, đường dẫn)`);
/// - `Ok(None)` — có job con bị huỷ (đã huỷ token cha dừng phần còn lại);
/// - `Err(msg)` — lỗi fatal (đĩa/thư mục), đã huỷ token cha.
async fn drain_preset_results(
    store: &JobStore,
    job_id: &Uuid,
    parent_token: &CancellationToken,
    mut set: tokio::task::JoinSet<Vec<PartResult>>,
) -> Result<Option<Vec<(String, PathBuf)>>, String> {
    let mut ok_outputs: Vec<(String, PathBuf)> = Vec::new();
    let mut batch_cancelled = false;
    // A2: danh sách tên hiển thị đã chiếm chỗ trong kho (toàn bộ library/) —
    // nạp MỘT lần rồi thêm dần mỗi output, để " (2)", " (3)" không bao giờ
    // ghi đè file cũ.
    // CLI headless: chỉ cần né tên với file đã có sẵn trong thư mục output.
    let mut taken_names: Vec<String> = match store.output_dir() {
        Some(dir) => std::fs::read_dir(dir)
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default(),
        None => library_taken_display_names(),
    };
    while let Some(joined) = set.join_next().await {
        let results = match joined {
            Ok(v) => v,
            Err(e) => {
                // Task panic — lỗi nghiêm trọng, dừng cả job.
                parent_token.cancel();
                return Err(format!("Task render preset lỗi: {e}"));
            }
        };
        for (key, res) in results {
        // preset THẬT của job con (khoá `.phanN` → phần của preset đó): kho
        // lưu và zip gom theo preset, không theo khoá phần.
        let preset_id = store
            .child(job_id, &key)
            .await
            .map(|c| c.preset_id)
            .unwrap_or_else(|| key.split_once(".phan").map(|(b, _)| b.to_string()).unwrap_or_else(|| key.clone()));
        match res {
            Ok(mut out_path) => {
                // F4: stem cũ — để đổi tên cả bộ file đi kèm khi video bị đổi tên.
                let old_stem = out_path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let mut filename =
                    out_path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                // Trùng tên trong kho → đổi thành "tên (2).mp4"… (đổi cả file
                // trong workspace để child.filename / zip entry khớp tên tải về).
                filename = crate::naming::unique_display_name(&filename, &taken_names);
                taken_names.push(filename.clone());
                if out_path.file_name().map(|n| n.to_string_lossy() != filename).unwrap_or(false) {
                    let renamed = out_path
                        .parent()
                        .unwrap_or(std::path::Path::new("."))
                        .join(&filename);
                    if let Err(e) = tokio::fs::rename(&out_path, &renamed).await {
                        tracing::warn!(job = %job_id, "Không đổi tên trùng: {e}");
                    } else {
                        out_path = renamed;
                    }
                }
                // F4: file đi kèm (ảnh bìa/caption/ghi công) đổi tên cùng stem
                // video rồi lưu kho/headless cùng bộ.
                let new_stem = std::path::Path::new(&filename)
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| old_stem.clone());
                if old_stem != new_stem {
                    for ext in ["jpg", "txt", "credits.txt"] {
                        let from = out_path.with_file_name(format!("{old_stem}.{ext}"));
                        if tokio::fs::try_exists(&from).await.unwrap_or(false) {
                            let to = out_path.with_file_name(format!("{new_stem}.{ext}"));
                            let _ = tokio::fs::rename(&from, &to).await;
                        }
                    }
                }
                for ext in ["jpg", "txt", "credits.txt"] {
                    let side = out_path.with_file_name(format!("{new_stem}.{ext}"));
                    if tokio::fs::try_exists(&side).await.unwrap_or(false) {
                        let side_name =
                            side.file_name().unwrap_or_default().to_string_lossy().into_owned();
                        let r = match store.output_dir() {
                            Some(dir) => headless_save(dir, &side, &side_name).map(|_| ()),
                            None => library_save(job_id, &preset_id, &side),
                        };
                        if let Err(e) = r {
                            tracing::warn!(job = %job_id, "Không lưu file đi kèm: {e}");
                        }
                    }
                }
                // Lưu vào kho: library/<job_id>/<preset_id>__<filename>. CLI
                // headless: chuyển thẳng ra thư mục --out.
                let saved = match store.output_dir() {
                    Some(dir) => headless_save(dir, &out_path, &filename),
                    None => library_save(job_id, &preset_id, &out_path).map(|_| None),
                };
                if let Err(e) = &saved {
                    tracing::warn!(job = %job_id, "Không lưu output: {e}");
                }
                if let Ok(Some(dest)) = saved {
                    out_path = dest;
                }
                // CLI headless: báo file đã xong (`{"event":"output",...}`)
                // với đường dẫn file đã chuyển ra thư mục đích.
                let output_path = out_path.clone();
                ok_outputs.push((key.clone(), out_path));
                store
                    .update_child(job_id, &key, |c| {
                        c.status = JobStatus::Done;
                        c.progress = 100.0;
                        c.filename = Some(filename);
                    })
                    .await;
                if let Some(tx) = store.events.as_ref() {
                    let _ = tx.send(JobEvent::Output { file: output_path.to_string_lossy().into_owned() });
                }
                // A3: sau mỗi job con hoàn tất → dọn kho nếu vượt giới hạn.
                // Bảo vệ: job cha này (và mọi job khác đang chạy) không bị xoá.
                if let Some(settings) = store.settings_snapshot() {
                    let mut protected = store.active_job_ids().await;
                    if !protected.contains(&job_id.to_string()) {
                        protected.push(job_id.to_string());
                    }
                    let res = crate::storage::enforce_library_limits(settings, protected).await;
                    for w in &res.warnings {
                        tracing::warn!("Dọn kho: {w}");
                    }
                }
            }
            Err(PresetError::Cancelled) => {
                store
                    .update_child(job_id, &key, |c| {
                        c.status = JobStatus::Cancelled;
                    })
                    .await;
                if !batch_cancelled {
                    batch_cancelled = true;
                    // Dừng các phần/preset còn lại (cả đang chạy lẫn đang chờ slot).
                    parent_token.cancel();
                }
            }
            Err(PresetError::Fatal(msg)) => {
                // Lỗi dùng chung (đĩa, thư mục): dừng cả job.
                parent_token.cancel();
                return Err(msg);
            }
            Err(PresetError::Preset(msg)) => {
                store
                    .update_child(job_id, &key, |c| {
                        c.status = JobStatus::Error;
                        c.error = Some(msg);
                    })
                    .await;
                // Tiếp tục các phần/preset khác.
            }
        }
        }
    }
    if batch_cancelled {
        return Ok(None);
    }
    Ok(Some(ok_outputs))
}

// ---------------------------------------------------------------------------
// Ghép nhiều audio (hoặc trim 1 audio) — lệnh do hàm thuần
// `ffmpeg::build_audio_merge_args` dựng (concat filter + atrim/afade, xem unit
// test ở đó). File ra: audio_merged.m4a (AAC).
// ---------------------------------------------------------------------------
#[allow(clippy::too_many_arguments)]
pub(crate) async fn merge_audios(
    store: &JobStore,
    job_id: &Uuid,
    audio_paths: &[PathBuf],
    trims: &[AudioTrim],
    durations: &[f64],
    job_dir: &std::path::Path,
    parent_token: &CancellationToken,
) -> Result<PathBuf, PresetError> {
    use crate::ffmpeg::run_ffmpeg;

    let out = job_dir.join("audio_merged.m4a");
    let args = build_audio_merge_args(audio_paths, trims, durations, &out);

    let cancel = CancellationToken::new();
    store.update(job_id, |j| j.cancel = Some(cancel.clone())).await;
    let outcome = run_ffmpeg(&args, cancel, |_| {}).await;
    // Khôi phục token cha cho các bước sau.
    store.update(job_id, |j| j.cancel = Some(parent_token.clone())).await;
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
            tracing::warn!(job = %job_id, success = o.success, "loudnorm chính xác: không có kết quả đo → chuẩn hoá 1 lượt");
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

// ---------------------------------------------------------------------------
// Phụ đề tự động — chiến lược 2 bước (không cần timestamps từ ASR):
// 1. ffmpeg silencedetect chia audio thành các đoạn có tiếng (≥ 0.8s, ngắt
//    khi im ≥ 0.35s) → khoảng [start, end] cho mỗi câu.
// 2. Mỗi đoạn cắt ra WAV 16k mono → gọi `z-ai asr` → text.
// Ghép thành SRT chuẩn (số thứ tự + HH:MM:SS,mmm).
// ---------------------------------------------------------------------------
/// F3: lấy tuỳ chọn ASR từ SubtitleOptions của request.
pub(crate) fn asr_render_opts(s: &crate::textover::SubtitleOptions) -> AsrRenderOpts {
    AsrRenderOpts {
        engine: if s.asr_engine == "online" { "online".into() } else { "local".into() },
        model: s.asr_model.clone(),
        language: s.asr_lang.clone(),
    }
}

/// F4: sinh các file đi kèm cạnh output — `<tên>.jpg` (ảnh bìa), `<tên>.txt`
/// (caption + hashtag), `<tên>.credits.txt` (ghi công nguồn audio thực sự
/// dùng sau trim/chia phần). Gọi SAU khi render xong, TRƯỚC khi drain đổi
/// tên trùng (drain tự đổi tên file kèm cùng stem). Lỗi không làm hỏng job.
#[allow(clippy::too_many_arguments)]
async fn generate_side_files(
    store: &JobStore,
    job_id: &Uuid,
    options: &JobOptions,
    uploads: &Uploads,
    target: &RenderTarget,
    part: Option<&ChildPart>,
    name_plan: &OutputNamePlan,
    usage: &crate::caption::AudioUsage,
    out_path: &std::path::Path,
) {
    let stem = out_path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let dir = out_path
        .parent()
        .map(std::path::Path::to_path_buf)
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    // MP3 (preset tách âm thanh) không có khung hình → không ảnh bìa.
    let is_video = out_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e != "mp3")
        .unwrap_or(true);

    // 1. Ảnh bìa: tự chọn khung nét nhất (hoặc đúng giây chỉ định).
    if options.thumbnail.active() && is_video {
        let jpg = dir.join(format!("{stem}.jpg"));
        let font = options.thumbnail.font.resolve(&uploads.fonts);
        let cancel = store.get_cancel_token(job_id).await.unwrap_or_default();
        match crate::thumb::generate_thumbnail(
            out_path,
            &jpg,
            &options.thumbnail,
            &font,
            &cancel,
        )
        .await
        {
            Ok(()) => tracing::info!(job = %job_id, thumb = %jpg.display(), "Đã sinh ảnh bìa"),
            Err(e) => {
                tracing::warn!(job = %job_id, "Ảnh bìa lỗi (không ảnh hưởng video): {e}");
                store
                    .update(job_id, |j| j.notes.push(format!("Ảnh bìa lỗi: {e}")))
                    .await;
            }
        }
    }

    // 2. Caption + ghi công.
    let need_credits = !options.credits.is_empty();
    if !options.caption.active() && !need_credits {
        return;
    }
    let (window, phan, total) = match part {
        Some(p) => (Some((p.start, p.end)), Some(p.index), Some(p.total)),
        None => (None, None, None),
    };
    let used = crate::caption::credits_for(&options.credits, usage, window);
    if need_credits {
        // Cảnh báo giấy phép → ghi chú job (KHÔNG chặn xuất).
        for w in crate::caption::license_warnings(&options.credits) {
            store.update(job_id, |j| j.notes.push(format!("Ghi công: {w}"))).await;
        }
    }
    let credits_block = crate::caption::credits_block(&used);
    if options.caption.active() {
        let vars = crate::caption::CaptionVars {
            ten: name_plan.stem.clone().unwrap_or_else(|| stem.clone()),
            kenh: options.watermark.channel_name.clone(),
            ngay: name_plan.date.clone(),
            preset: target.preset_id.clone(),
            phan,
            tong_phan: total,
        };
        let (text, warns) = crate::caption::caption_text(&options.caption, &vars, &credits_block);
        for w in warns {
            store.update(job_id, |j| j.notes.push(format!("Caption: {w}"))).await;
        }
        let txt = dir.join(format!("{stem}.txt"));
        if let Err(e) = tokio::fs::write(&txt, text).await {
            tracing::warn!(job = %job_id, "Không ghi được caption: {e}");
        }
    }
    if !used.is_empty() {
        let txt = dir.join(format!("{stem}.credits.txt"));
        if let Err(e) = tokio::fs::write(&txt, crate::caption::credits_text(&used)).await {
            tracing::warn!(job = %job_id, "Không ghi được ghi công: {e}");
        }
    }
}

/// F3: tuỳ chọn ASR cho job xuất (lấy từ SubtitleOptions của request).
pub(crate) struct AsrRenderOpts {
    pub engine: String,
    pub model: String,
    pub language: String,
}

/// Sinh file SRT phụ đề tự động. Engine "local" (mặc định): whisper-cli nhận
/// dạng một file wav 16 kHz đúng audio sau trim/ghép, có mốc từ → ghi thêm
/// `auto_subtitle_words.json` để render karaoke. Engine "online": giữ nguyên
/// chiến lược silencedetect + `z-ai asr` như trước.
pub(crate) async fn generate_srt_auto(
    audio_path: &std::path::Path,
    total_duration: f64,
    asr_opts: &AsrRenderOpts,
    cancel: &CancellationToken,
) -> Result<PathBuf, String> {
    let dir = audio_path
        .parent()
        .ok_or("Không xác định được thư mục job")?
        .to_path_buf();
    let segments = if asr_opts.engine == "local" {
        generate_srt_local(audio_path, &dir, asr_opts, cancel).await?
    } else {
        asr_online_segments(audio_path, total_duration, cancel, &|_| {}).await?
    };
    let mut srt = String::new();
    let mut idx = 1usize;
    for seg in &segments {
        if !seg.text.is_empty() {
            srt.push_str(&format!(
                "{idx}\n{} --> {}\n{}\n\n",
                srt_time(seg.start),
                srt_time(seg.end),
                seg.text
            ));
            idx += 1;
        }
    }
    if srt.is_empty() {
        return Err("ASR không nhận diện được lời nói nào".into());
    }
    let srt_path = dir.join("auto_subtitle.srt");
    tokio::fs::write(&srt_path, srt)
        .await
        .map_err(|e| format!("Không ghi được SRT: {e}"))?;
    Ok(srt_path)
}

/// Engine local: cut wav 16 kHz + whisper-cli; có mốc từ thì ghi kèm file
/// words cho bước karaoke của render.
async fn generate_srt_local(
    audio_path: &std::path::Path,
    dir: &std::path::Path,
    asr_opts: &AsrRenderOpts,
    cancel: &CancellationToken,
) -> Result<Vec<crate::cues::AsrSegment>, String> {
    let model = crate::asr::model_by_id(&asr_opts.model)
        .ok_or_else(|| format!("model ASR {} không có trong bảng (tiny/base/small/medium)", asr_opts.model))?;
    let model_path = crate::asr::ensure_model(model, cancel, &|_| {}).await?;
    let wav = dir.join("asr_input.wav");
    cut_to_wav16k(audio_path, 0.0, 172_800.0, &wav)
        .map_err(|e| format!("Không đọc được audio cho ASR: {e}"))?;
    let flags = crate::asr::detect_flags().await;
    let opts = crate::asr::LocalAsrOpts {
        model_path: &model_path,
        language: &asr_opts.language,
        threads: crate::asr::threads_from_env(),
        work_dir: dir.to_path_buf(),
        flags,
    };
    let run = crate::asr::transcribe_local(&wav, &dir.join("whisper_auto"), &opts, cancel, &|_| {}).await;
    let _ = tokio::fs::remove_file(&wav).await;
    let run = run?;
    if run.has_words {
        let words_path = dir.join("auto_subtitle_words.json");
        if let Ok(text) = serde_json::to_string(&run.segments) {
            let _ = tokio::fs::write(&words_path, text).await;
        }
    }
    Ok(run.segments)
}

/// Engine online (lựa chọn phụ): silencedetect chia đoạn có tiếng rồi gọi
/// `z-ai asr` từng đoạn — giữ y nguyên hành vi cũ của phụ đề tự động.
pub(crate) async fn asr_online_segments(
    audio_path: &std::path::Path,
    total_duration: f64,
    cancel: &CancellationToken,
    on_progress: &(dyn Fn(f64) + Send + Sync),
) -> Result<Vec<crate::cues::AsrSegment>, String> {
    let dir = audio_path
        .parent()
        .ok_or("Không xác định được thư mục job")?
        .to_path_buf();
    let segments = detect_speech_segments(audio_path, total_duration, cancel).await
        .map_err(|e| format!("silencedetect lỗi: {e}"))?;
    if segments.is_empty() {
        return Err("Audio không có đoạn tiếng nào (toàn im lặng hoặc nhạc thuần)".into());
    }
    tracing::info!(segs = segments.len(), "ASR online: {} đoạn tiếng", segments.len());
    let total_groups = segments.len();
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut done = 0usize;
    while i < segments.len() {
        // Gom tối đa 3 đoạn liền nhau ≤ 25s thành 1 câu (giảm số lần gọi API).
        let mut group_end = segments[i].1;
        let mut count = 1;
        while count < 3
            && i + count < segments.len()
            && segments[i + count].1 - segments[i].0 <= 25.0
        {
            group_end = segments[i + count].1;
            count += 1;
        }
        let (start, end) = (segments[i].0, group_end);
        let wav = dir.join(format!("asr_seg_{i:03}.wav"));
        if cut_to_wav16k(audio_path, start, end, &wav).is_ok() {
            match asr_transcribe(&wav).await {
                Ok(text) => {
                    let text = text.trim();
                    if !text.is_empty() && text != "#" {
                        out.push(crate::cues::AsrSegment {
                            start,
                            end,
                            text: text.to_string(),
                            words: Vec::new(),
                        });
                    }
                }
                Err(e) => tracing::warn!(seg = i, "ASR đoạn lỗi: {e}"),
            }
        }
        let _ = tokio::fs::remove_file(&wav).await;
        done += 1;
        on_progress(done as f64 / total_groups as f64 * 100.0);
        i += count;
    }
    if out.is_empty() {
        return Err("ASR không nhận diện được lời nói nào".into());
    }
    Ok(out)
}

/// Dò đoạn CÓ tiếng (cho phụ đề tự động) từ các khoảng im lặng mà runner chung
/// trả về: im ≥ 0.35s (-32dB) thì ngắt câu; đoạn cuối tới hết file tính luôn.
async fn detect_speech_segments(
    audio_path: &std::path::Path,
    total_duration: f64,
    cancel: &CancellationToken,
) -> Result<Vec<(f64, f64)>, String> {
    const FILTER: &str = "silencedetect=noise=-32dB:d=0.35";
    let silences = crate::split::detect_silences_with(audio_path, FILTER, cancel)
        .await
        .map_err(|e| format!("silencedetect lỗi: {e}"))?;
    let mut speech: Vec<(f64, f64)> = Vec::new();
    let mut cursor = 0.0f64;
    for (s, e) in silences {
        if s > cursor + 0.15 {
            speech.push((cursor, s));
        }
        cursor = cursor.max(e);
    }
    if cursor < total_duration - 0.1 {
        speech.push((cursor, total_duration));
    }
    // Lọc quá ngắn (< 0.5s thường là tiếng ồn) và đoạn lệch (end <= start).
    Ok(speech
        .into_iter()
        .filter(|(s, e)| e - s >= 0.5 && e > s)
        .collect())
}

/// Cắt [start, end] sang WAV 16kHz mono (định dạng ASR yêu cầu).
pub(crate) fn cut_to_wav16k(audio_path: &std::path::Path, start: f64, end: f64, out: &std::path::Path) -> Result<(), String> {
    let status = std::process::Command::new(crate::ffmpeg::ffmpeg_bin())
        .args(["-hide_banner", "-loglevel", "error", "-ss"])
        .arg(format!("{start:.3}"))
        .arg("-to")
        .arg(format!("{end:.3}"))
        .arg("-i")
        .arg(audio_path)
        .args(["-vn", "-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le", "-y"])
        .arg(out)
        .status()
        .map_err(|e| format!("không chạy được ffmpeg: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("ffmpeg cắt đoạn lỗi".into())
    }
}

/// Gọi `z-ai asr --file <wav>` (CLI của sandbox SDK), đọc text từ JSON ra.
async fn asr_transcribe(wav: &std::path::Path) -> Result<String, String> {
    // Timeout 120s/đoạn: z-ai bị kẹt (mạng, service) không được treo cả job.
    let out = tokio::time::timeout(
        std::time::Duration::from_secs(120),
        tokio::process::Command::new("z-ai")
            .args(["asr", "--file"])
            .arg(wav)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| "z-ai asr vượt 120 giây (timeout)".to_string())?
    .map_err(|e| format!("không chạy được z-ai: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "z-ai asr lỗi: {}",
            String::from_utf8_lossy(&out.stderr).chars().take(300).collect::<String>()
        ));
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    // CLI in "✅ File saved to: …" rồi JSON có thể nằm ở output file hoặc stdout.
    let json_str = extract_json_object(&stdout)
        .ok_or_else(|| "không parse được JSON ASR".to_string())?;
    let v: serde_json::Value =
        serde_json::from_str(json_str).map_err(|e| format!("JSON ASR lỗi: {e}"))?;
    Ok(v
        .get("text")
        .and_then(|t| t.as_str())
        .unwrap_or_default()
        .to_string())
}

/// Tìm object JSON "{…}" bằng brace-matching (bỏ qua chuỗi trong ngoặc
/// kép) — lấy object ĐẦU TIÊN hợp lệ chứ không phải '{' đầu…'}' cuối.
fn extract_json_object(s: &str) -> Option<&str> {
    let b = s.as_bytes();
    let start = s.find('{')?;
    let mut depth = 0i32;
    let mut in_str = false;
    let mut esc = false;
    for (i, &c) in b.iter().enumerate().skip(start) {
        if in_str {
            if esc {
                esc = false;
            } else if c == b'\\' {
                esc = true;
            } else if c == b'"' {
                in_str = false;
            }
            continue;
        }
        match c {
            b'"' => in_str = true,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&s[start..=i]);
                }
            }
            _ => {}
        }
    }
    None
}

/// 12.345s → "00:00:12,345"
pub(crate) fn srt_time(sec: f64) -> String {
    let ms = (sec * 1000.0).round() as u64;
    format!("{:02}:{:02}:{:02},{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

/// A2: mọi tên hiển thị (phần sau `__`) đang có trong kho library/ — dùng để
/// né ghi đè khi output mới trùng tên. File vật lý dạng `<preset_id>__<tên>`;
/// tên hiển thị mới do `unique_display_name` sinh cũng là tên tải về.
fn library_taken_display_names() -> Vec<String> {
    let mut names = Vec::new();
    let lib = library_dir();
    let Ok(job_dirs) = std::fs::read_dir(&lib) else {
        return names;
    };
    for jd in job_dirs.flatten() {
        let Ok(files) = std::fs::read_dir(jd.path()) else {
            continue;
        };
        for f in files.flatten() {
            if f.path().is_file() {
                let name = f.file_name().to_string_lossy().into_owned();
                names.push(match name.split_once("__") {
                    Some((_, display)) => display.to_string(),
                    None => name,
                });
            }
        }
    }
    names
}

/// CLI headless: chuyển output khỏi workspace tạm ra thư mục đích (cùng ổ
/// đĩa nên chỉ cần đổi tên; khác ổ đĩa thì copy rồi xoá bản tạm). Trả về
/// đường dẫn mới.
fn headless_save(dir: &std::path::Path, out_path: &std::path::Path, filename: &str) -> Result<Option<PathBuf>, String> {
    let dest = dir.join(filename);
    match std::fs::rename(out_path, &dest) {
        Ok(()) => Ok(Some(dest)),
        Err(e) => std::fs::copy(out_path, &dest)
            .and_then(|_| std::fs::remove_file(out_path))
            .map(|_| Some(dest))
            .map_err(|c| format!("đổi tên: {e}; copy: {c}")),
    }
}

/// Copy output vào kho lưu trữ: ./library/<job_id>/<preset_id>__<filename>.
fn library_save(job_id: &Uuid, preset_id: &str, out_path: &std::path::Path) -> Result<(), String> {
    let dir = library_dir().join(job_id.to_string());
    std::fs::create_dir_all(&dir).map_err(|e| format!("tạo thư mục kho: {e}"))?;
    let filename = out_path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let dest = dir.join(format!("{preset_id}__{filename}"));
    std::fs::copy(out_path, dest).map(|_| ()).map_err(|e| format!("copy: {e}"))
}

pub(crate) async fn is_cancelled(store: &JobStore, id: &Uuid) -> bool {
    store
        .get_cancel_token(id)
        .await
        .map(|t| t.is_cancelled())
        .unwrap_or(false)
}

/// Lỗi khi render 1 preset.
pub(crate) enum PresetError {
    /// Người dùng huỷ.
    Cancelled,
    /// Lỗi hệ thống nặng — dừng cả job cha.
    Fatal(String),
    /// Lỗi riêng preset này — preset khác vẫn chạy.
    Preset(String),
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

/// Khung chung cho chuỗi ghép dùng chung mọi preset cố định: cạnh ngắn =
/// cạnh ngắn lớn nhất trong nhóm; cạnh dài = theo tỉ lệ clip đầu, chặn 2.4×.
/// Làm chẵn 2 để yuv420p hợp lệ.
fn common_frame(fixed: &[RenderTarget], clips: &[ClipInfo]) -> (u32, u32) {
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
/// ở điểm cắt, tên file `_phanN`, nhãn "Phần i/n" nếu bật); video vẫn lặp
/// từ đầu chuỗi.
#[allow(clippy::too_many_arguments)]
async fn render_preset_from_chain(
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
        build_overlay_spec(options, uploads, frame, wm_text_path, job_dir, &base, out_duration, part)
            .await
            .map_err(PresetError::Fatal)?;
    overlay.pre_scale = Some(crate::ffmpeg::build_fit_filter(
        target.width.unwrap_or(1080),
        target.height.unwrap_or(1920),
        options.fit_mode,
        &base,
    ));

    // --- Pass cuối ---
    let out_final = job_dir.join(output_filename(target, name_plan, multi, part.map(|p| p.index)));
    let segment = part.map(|p| AudioSegment::new(p.start, p.end, p.index == 1, p.index == p.total));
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
#[allow(clippy::too_many_arguments)]
async fn render_preset_original(
    store: &JobStore,
    job_id: &Uuid,
    target: &RenderTarget,
    clips: &[ClipInfo],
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
    prepared: &mut Option<PreparedOriginal>,
) -> Result<PathBuf, PresetError> {
    let tid = part.map(|p| ChildJob::part_key(&target.preset_id, p.index)).unwrap_or_else(|| target.preset_id.clone());
    let sub = match part {
        Some(p) => format!("preset {} phần {}/{}", target.preset_id, p.index, p.total),
        None => format!("preset {}", target.preset_id),
    };

    // --- Bước 1–2 (một lần cho cả preset): chuẩn hoá từng clip + ghép chuỗi.
    // Tiến độ các bước này cộng cho MỌI phần của preset (các phần nối tiếp
    // nhau trên cùng thanh 0–45%).
    let part_keys: Vec<String> = match part {
        Some(p) => (1..=p.total).map(|i| ChildJob::part_key(&target.preset_id, i)).collect(),
        None => vec![tid.clone()],
    };
    if prepared.is_none() {
        let mut norm_paths: Vec<PathBuf> = Vec::new();
        for (i, clip) in clips.iter().enumerate() {
            let out = job_dir.join(format!("norm_{tid}_{i:03}.mp4"));
            let args = build_normalize_args(&clip.path, &out, target.width, target.height, target.fps, options.fit_mode, clip.rotation);
            run_step(store, job_id, &part_keys, &format!("{sub}: chuẩn hoá clip {i}"), args,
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

        // --- Bước 2: ghép chuỗi ---
        let chain_path = job_dir.join(format!("chain_{tid}.mp4"));
        let mut list_path: Option<PathBuf> = None;
        let single_source: Option<PathBuf> = if options.xfade_duration > 0.0 && norm_paths.len() >= 2 {
            if let Err(msg) = validate_xfade(options.xfade_duration, norm_paths.len(), &norm_durations) {
                return Err(PresetError::Preset(msg));
            }
            let args = build_xfade_args(&norm_paths, &chain_path, &options.xfade_transition, options.xfade_duration, &norm_durations);
            run_step(store, job_id, &part_keys, &format!("{sub}: ghép xfade"), args,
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
            run_step(store, job_id, &part_keys, &format!("{sub}: ghép concat"), args,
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
        *prepared = Some(PreparedOriginal { chain_duration, ..built });
    }
    let prep = prepared.as_mut().expect("chuỗi đã dựng ở trên");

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
    let out_final = job_dir.join(output_filename(target, name_plan, multi, part.map(|p| p.index)));
    let segment = part.map(|p| AudioSegment::new(p.start, p.end, p.index == 1, p.index == p.total));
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
            )
        },
    )
    .await
    .map(|_| out_final);

    // Dọn file trung gian của preset này khi phần CUỐI cùng xong (kể cả khi
    // lỗi, tốt nhất là gì còn).
    let is_last = part.map_or(true, |p| p.index == p.total);
    if is_last {
        if let Some(prep) = prepared.take() {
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
    }
    result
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
#[allow(clippy::too_many_arguments)]
pub(crate) async fn build_overlay_spec(
    options: &JobOptions,
    uploads: &Uploads,
    frame: &FrameCtx,
    wm_text_path: &std::path::Path,
    job_dir: &std::path::Path,
    tag: &str,
    out_duration: f64,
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
        spec.progress =
            Some(ProgressSpec::new(frame, out_duration, &options.visuals.progress_color));
    }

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
        if let Some(f) =
            build_watermark_text_filter(&options.watermark, wm_text_path, &wm_font, frame, viz_reserve)
        {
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

    // 4. Watermark logo — cần input logo (index 2: chain, audio, logo).
    if options.watermark.active_logo() && uploads.logo.is_some() {
        let logo = build_watermark_logo(&options.watermark, frame, 2, viz_reserve);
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
) -> Vec<String> {
    match segment {
        Some(seg) => build_final_args_with_segment(
            chain, audio, output, audio_duration, max_duration_sec, options, overlay, logo, Some(seg),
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
fn output_filename(target: &RenderTarget, plan: &OutputNamePlan, multi: bool, part_index: Option<usize>) -> String {
    let ext = if crate::presets::is_audio_only(&target.preset_id) { "mp3" } else { "mp4" };
    match plan.render(&target.preset_id, multi, part_index) {
        Some(stem) => format!("{stem}.{ext}"),
        None => {
            let base = match (target.width, target.height) {
                (Some(w), Some(h)) => format!("radio_{}_{w}x{h}.{ext}", target.preset_id),
                _ => format!("radio_{}.{ext}", target.preset_id),
            };
            match part_index {
                Some(n) => crate::naming::part_filename(&base, n),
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
async fn render_audio_only(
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
        tracing::info!(job = %job_id, preset = %tid, encoder = %enc.name(), "Pass cuối bắt đầu");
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
                tracing::warn!(job = %job_id, preset = %tid, "{note}");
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

    tracing::debug!(job = %job_id, step = label, n_args = args.len(), "Chạy ffmpeg");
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
        tracing::info!(job = %id, "Bỏ qua lỗi phát sinh sau khi huỷ job: {msg}");
        return;
    }
    tracing::warn!(job = %id, "Job lỗi: {msg}");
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
            tracing::info!(job = %id, "Giữ input để thử lại job (Thử lại trong hàng đợi).");
            return;
        }
    }
    let dir = job_dir_abs(id);
    if let Err(e) = tokio::fs::remove_dir_all(&dir).await {
        if e.kind() != std::io::ErrorKind::NotFound {
            tracing::warn!(job = %id, "Không dọn được job dir sau lỗi: {e}");
        }
    }
}

/// Chỉ để unit test gọi hàm private extract_json_object.
#[cfg(test)]
pub fn extract_json_object_for_test(s: &str) -> Option<&str> {
    extract_json_object(s)
}

#[cfg(test)]
mod parallel_tests {
    use super::*;

    #[test]
    fn test_max_parallel_presets_trong_gioi_han() {
        let n = max_parallel_presets();
        assert!((1..=8).contains(&n), "max_parallel_presets = {n} ngoài 1..=8");
    }

    #[test]
    fn parent_progress_khong_bao_gio_lui() {
        // 2 con, con 1 xong (100), con 2 bắt đầu (0) → cha giữ 50, không rơi.
        let p = parent_progress(&[100.0, 0.0], 50.0);
        assert_eq!(p, 50.0, "con mới bắt đầu không kéo cha xuống");
        // Trung bình tăng → cha theo.
        assert!((parent_progress(&[100.0, 40.0], 50.0) - 70.0).abs() < 1e-9);
        // Chuỗi đầy đủ: 2 con chạy song song, tiến độ chỉ tăng.
        let seq = [
            vec![10.0, 0.0],   // cha = 5
            vec![80.0, 5.0],   // cha = 42.5
            vec![100.0, 30.0], // cha = 65
            vec![100.0, 0.0],  // báo lại 50? → không, giữ 65
            vec![100.0, 100.0],// cha = 100
        ];
        let mut prev = 0.0;
        let mut seen: Vec<f64> = Vec::new();
        for children in seq {
            prev = parent_progress(&children, prev);
            seen.push(prev);
        }
        assert_eq!(seen, vec![5.0, 42.5, 65.0, 65.0, 100.0]);
        // Kẹp ngoài khoảng.
        assert_eq!(parent_progress(&[150.0], 0.0), 100.0);
        assert_eq!(parent_progress(&[-20.0], 0.0), 0.0);
        // Không có con → giữ nguyên giá trị cũ.
        assert_eq!(parent_progress(&[], 42.0), 42.0);
    }

    #[test]
    fn parent_progress_tu_trung_binh_khi_chua_co_gia_tri() {
        // Lần đầu (previous = 0): đúng trung bình.
        assert!((parent_progress(&[30.0, 50.0], 0.0) - 40.0).abs() < 1e-9);
        // 3 con: một con xong giữa chừng, 2 con mới chạy.
        assert!((parent_progress(&[100.0, 20.0, 20.0], 0.0) - 140.0 / 3.0).abs() < 1e-9);
    }

    #[test]
    fn test_max_parallel_mac_dinh_ncua2() {
        // Không đặt RVM_MAX_PARALLEL (env test sạch) — phải về ncpu/2 chặn 1..=4.
        // Lưu ý: nếu env đã đặt ở môi trường chạy test, kết quả vẫn phải hợp lệ.
        if std::env::var("RVM_MAX_PARALLEL").is_err() {
            let ncpu = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
            assert_eq!(max_parallel_presets(), (ncpu / 2).clamp(1, 4));
        }
    }

    // -----------------------------------------------------------------
    // C4: hàng đợi + thử lại + RVM_MAX_JOBS.
    // -----------------------------------------------------------------

    #[test]
    fn parse_max_jobs_mac_dinh_1_toi_da_4() {
        assert_eq!(parse_max_jobs(None), 1);
        assert_eq!(parse_max_jobs(Some("")), 1);
        assert_eq!(parse_max_jobs(Some("  ")), 1);
        assert_eq!(parse_max_jobs(Some("1")), 1);
        assert_eq!(parse_max_jobs(Some(" 3 ")), 3);
        assert_eq!(parse_max_jobs(Some("4")), 4);
        assert_eq!(parse_max_jobs(Some("8")), 4, "vượt tối đa → kẹp về 4");
        assert_eq!(parse_max_jobs(Some("0")), 1);
        assert_eq!(parse_max_jobs(Some("-2")), 1);
        assert_eq!(parse_max_jobs(Some("abc")), 1);
    }

    #[tokio::test]
    async fn hang_doi_cho_slot_khi_toi_da_job() {
        let store = JobStore::new(); // RVM_MAX_JOBS mặc định 1
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        store.insert(job_with_children_setlabel(&a, "A")).await;
        store.insert(job_with_children_setlabel(&b, "B")).await;
        // A chiếm slot duy nhất.
        let permit_a = store.acquire_job_slot(&a).await.expect("job A có slot");
        assert!(store.get_status(&a).await.unwrap().status == JobStatus::Running);
        // B phải CHỜ: timeout 150ms vẫn chưa có slot.
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(150), store.acquire_job_slot(&b))
                .await
                .is_err(),
            "job B phải chờ khi A còn giữ slot"
        );
        assert_eq!(store.get_status(&b).await.unwrap().queue_pos, Some(1), "B đứng đầu hàng chờ");
        // Thả slot → B chạy.
        drop(permit_a);
        let permit_b = tokio::time::timeout(std::time::Duration::from_secs(2), store.acquire_job_slot(&b))
            .await
            .expect("B có slot sau khi A thả")
            .expect("B vẫn queued");
        assert!(store.get_status(&b).await.unwrap().status == JobStatus::Running);
        // Job bị huỷ khi đang chờ → có slot cũng không chạy.
        let c = Uuid::new_v4();
        store.insert(job_with_children_setlabel(&c, "C")).await;
        store.cancel(&c).await;
        drop(permit_b);
        assert!(store.acquire_job_slot(&c).await.is_none(), "job đã huỷ không chạy");
    }

    #[tokio::test]
    async fn vi_tri_hang_doi_theo_thu_tu_tao() {
        let store = JobStore::new();
        let ids: Vec<Uuid> = (0..3).map(|_| Uuid::new_v4()).collect();
        for (i, id) in ids.iter().enumerate() {
            store.insert(job_with_children_setlabel(id, &format!("J{i}"))).await;
        }
        let q = store.queue_snapshot().await;
        assert_eq!(q.len(), 3);
        // Mới nhất trước; vị trí hàng đợi 1..3 theo thứ tự tạo.
        assert_eq!(q[0].label, "J2");
        assert_eq!(q.iter().map(|j| j.queue_pos).collect::<Vec<_>>(), vec![Some(3), Some(2), Some(1)]);
        for id in &ids {
            assert_eq!(store.get_status(id).await.unwrap().status, JobStatus::Queued);
        }
    }

    #[tokio::test]
    async fn reset_for_retry_chi_ap_dung_job_loi() {
        let store = JobStore::new();
        let id = Uuid::new_v4();
        let payload = RetryPayload {
            // JobOptions không có Default — dựng qua serde (mọi field có default).
            options: serde_json::from_str(r#"{"presets":[]}"#).unwrap(),
            uploads: Uploads::default(),
            video_paths: vec![PathBuf::from("/in/v.mp4")],
            audio_paths: vec![PathBuf::from("/in/a.wav")],
        };
        let mut j = job_with_children_setlabel(&id, "Lỗi");
        j.retry = Some(Arc::new(payload));
        store.insert(j).await;
        // Chưa lỗi → không retry được.
        assert!(store.reset_for_retry(&id).await.is_none());
        store.update(&id, |j| j.status = JobStatus::Error).await;
        store.update(&id, |j| j.error = Some("ffmpeg lỗi".into())).await;
        store.update(&id, |j| j.children[0].progress = 40.0).await;
        let p = store.reset_for_retry(&id).await.expect("job lỗi có retry");
        assert_eq!(p.video_paths, vec![PathBuf::from("/in/v.mp4")]);
        let s = store.get_status(&id).await.unwrap();
        assert!(s.status == JobStatus::Queued && s.error.is_none() && s.progress == 0.0);
        assert!(s.children.iter().all(|c| c.progress == 0.0 && c.filename.is_none()));
        // Retry xong (đã chuyển Queued) → lần thứ hai không chạy lại.
        assert!(store.reset_for_retry(&id).await.is_none());
    }

    /// Job cha mẫu có label tuỳ ý — dùng cho test hàng đợi C4.
    fn job_with_children_setlabel(id: &Uuid, label: &str) -> Job {
        let mut j = job_with_children();
        j.id = *id;
        j.label = label.to_string();
        j
    }

    // -----------------------------------------------------------------
    // Hồi quy mục 3 (bản 0.4.1): vòng đời job con + tổng hợp job cha.
    // -----------------------------------------------------------------

    /// Job cha mẫu với 3 job con để tái dùng trong các test vòng đời.
    fn job_with_children() -> Job {
        let mk = |preset: &str| ChildJob {
            key: preset.into(),
            preset_id: preset.into(),
            label: preset.into(),
            status: JobStatus::Queued,
            progress: 0.0,
            error: None,
            filename: None,
            part: None,
        };
        Job {
            id: Uuid::new_v4(),
            status: JobStatus::Queued,
            progress: 0.0,
            error: None,
            asr: None,
            zip: None,
            done_count: 0,
            total_count: 0,
            children: vec![mk("tiktok"), mk("fb"), mk("yt")],
            cancel: None,
            name_plan: crate::naming::OutputNamePlan::default_plan("", false, "2026-01-01"),
            finalizing: false,
            notes: Vec::new(),
            encoder: Default::default(),
            preview: false,
            seq: 0,
            label: "Xuất video".into(),
            retry: None,
            error_kind: JobErrorKind::Render,
        }
    }

    #[tokio::test]
    async fn finalizing_cha_khong_done_truoc_khi_co_zip() {
        // Job mới tạo có finalizing = true (như create_job): mọi con xong mà
        // run_job còn bước nén zip → cha vẫn "running", progress đã 100.
        let store = JobStore::new();
        let mut job = job_with_children();
        job.finalizing = true;
        let id = job.id;
        store.insert(job).await;
        for k in ["tiktok", "fb", "yt"] {
            store
                .update_child(&id, k, |c| {
                    c.status = JobStatus::Done;
                    c.progress = 100.0;
                })
                .await;
        }
        let st = store.get_status(&id).await.unwrap();
        assert_eq!(st.status, JobStatus::Running, "chưa có zip thì chưa báo xong");
        assert_eq!((st.progress, st.done_count, st.total_count), (100.0, 3, 3));
        assert!(!st.has_zip);
        // Nén xong → finish() mới chuyển done.
        store.finish(&id).await;
        let st = store.get_status(&id).await.unwrap();
        assert_eq!(st.status, JobStatus::Done);
        // Huỷ / lỗi tất cả các phần thì không chờ zip (job không có gì để nén).
        let mut job2 = job_with_children();
        job2.finalizing = true;
        let id2 = job2.id;
        store.insert(job2).await;
        for k in ["tiktok", "fb", "yt"] {
            store
                .update_child(&id2, k, |c| c.status = JobStatus::Error)
                .await;
        }
        assert_eq!(store.get_status(&id2).await.unwrap().status, JobStatus::Error);
    }

    #[tokio::test]
    async fn zip_doc_output_mat_trong_workspace_lay_ban_trong_kho() {
        // File workspace còn → đọc workspace; biến mất → dùng bản trong kho;
        // không có bản kho → báo lỗi NotFound cho run_job fail job.
        let tmp = std::env::temp_dir().join(format!("rvm_zip_fb_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let ws = tmp.join("ws").join("clip_phan1.mp4");
        let lib = tmp.join("lib").join("tiktok__clip_phan1.mp4");
        std::fs::create_dir_all(ws.parent().unwrap()).unwrap();
        std::fs::create_dir_all(lib.parent().unwrap()).unwrap();
        std::fs::write(&lib, b"KHO").unwrap();
        std::fs::write(&ws, b"WS").unwrap();
        assert_eq!(read_with_fallback(&ws, Some(&lib)).await.unwrap(), b"WS");
        std::fs::remove_file(&ws).unwrap();
        assert_eq!(read_with_fallback(&ws, Some(&lib)).await.unwrap(), b"KHO");
        let err = read_with_fallback(&ws, None).await.unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
        std::fs::remove_dir_all(&tmp).ok();
    }

    #[tokio::test]
    async fn child_lifecycle_queued_running_done() {
        // Giả lập đúng trình tự run_job thật: con được slot → running,
        // ffmpeg báo progress riêng → xong → done.
        let store = JobStore::new();
        let job = job_with_children();
        let id = job.id;
        store.insert(job).await;

        // Đầu job: mọi con queued, cha queued, progress 0.
        let st = store.get_status(&id).await.unwrap();
        assert!(st.children.iter().all(|c| c.status == JobStatus::Queued));
        assert_eq!(st.status, JobStatus::Queued);

        // mark_child_running chỉ đúng con được slot; con khác vẫn queued.
        store.mark_child_running(&id, "tiktok").await;
        store.mark_child_running(&id, "fb").await;
        let st = store.get_status(&id).await.unwrap();
        assert_eq!(st.children[0].status, JobStatus::Running);
        assert_eq!(st.children[1].status, JobStatus::Running);
        assert_eq!(st.children[2].status, JobStatus::Queued);
        // Cha chuyển running ngay khi có con chạy.
        assert_eq!(st.status, JobStatus::Running);

        // Progress từ ffmpeg chỉ cập nhật con đang chạy/đợi — con queued
        // (chưa có slot) KHÔNG nhận progress của con khác.
        store.set_child_progress(&id, "tiktok", 40.0).await;
        let st = store.get_status(&id).await.unwrap();
        assert_eq!(st.children[0].progress, 40.0);
        assert_eq!(st.children[2].progress, 0.0);
        // Progress cha = trung bình các con.
        assert!((st.progress - 40.0 / 3.0).abs() < 1e-9);

        // Con xong: done + progress chốt 100.
        store
            .update_child(&id, "tiktok", |c| {
                c.status = JobStatus::Done;
                c.progress = 100.0;
                c.filename = Some("tiktok.mp4".into());
            })
            .await;
        // Progress đến muộn sau khi done KHÔNG được ghi đè mốc 100.
        store.set_child_progress(&id, "tiktok", 55.0).await;
        let st = store.get_status(&id).await.unwrap();
        assert_eq!(st.children[0].status, JobStatus::Done);
        assert_eq!(st.children[0].progress, 100.0);

        // Các con còn lại lần lượt done → cha done, progress 100.
        store.update_child(&id, "fb", |c| c.status = JobStatus::Done).await;
        store.update_child(&id, "yt", |c| c.status = JobStatus::Done).await;
        let st = store.get_status(&id).await.unwrap();
        assert_eq!(st.status, JobStatus::Done);
        assert_eq!(st.done_count, 3);
        assert_eq!(st.progress, 100.0);
    }

    #[tokio::test]
    async fn child_error_partial_still_done_parent() {
        // 1 con lỗi, 2 con tốt → cha done với thông báo "x/3 thành công".
        let store = JobStore::new();
        let job = job_with_children();
        let id = job.id;
        store.insert(job).await;
        store.mark_child_running(&id, "tiktok").await;
        store.mark_child_running(&id, "fb").await;
        store.update_child(&id, "tiktok", |c| c.status = JobStatus::Done).await;
        store
            .update_child(&id, "fb", |c| {
                c.status = JobStatus::Error;
                c.error = Some("ffmpeg lỗi".into());
            })
            .await;
        store.update_child(&id, "yt", |c| c.status = JobStatus::Done).await;
        let st = store.get_status(&id).await.unwrap();
        assert_eq!(st.status, JobStatus::Done);
        assert_eq!(st.done_count, 2);
        assert!(st.error.as_deref().unwrap_or("").contains("2/3"));
    }

    #[tokio::test]
    async fn child_cancelled_marks_parent_cancelled() {
        // Huỷ giữa chừng: con chưa chạy → cancelled, cha cancelled.
        let store = JobStore::new();
        let job = job_with_children();
        let id = job.id;
        store.insert(job).await;
        store.mark_child_running(&id, "tiktok").await;
        store.update_child(&id, "tiktok", |c| c.status = JobStatus::Done).await;
        // cancel(): con queued → cancelled, cha → cancelled.
        assert!(store.cancel(&id).await);
        let st = store.get_status(&id).await.unwrap();
        assert_eq!(st.status, JobStatus::Cancelled);
        assert_eq!(st.children[1].status, JobStatus::Cancelled);
        assert_eq!(st.children[2].status, JobStatus::Cancelled);
        // Con đã done vẫn giữ done.
        assert_eq!(st.children[0].status, JobStatus::Done);
    }

    #[tokio::test]
    async fn running_child_not_demoted_by_late_progress() {
        // Bất biến: progress callback trễ không được làm hỏng trạng thái con.
        let store = JobStore::new();
        let job = job_with_children();
        let id = job.id;
        store.insert(job).await;
        store.mark_child_running(&id, "tiktok").await;
        store.set_child_progress(&id, "tiktok", 99.0).await;
        // mark_child_running lần 2 (idempotent) không đổi gì.
        store.mark_child_running(&id, "tiktok").await;
        let st = store.get_status(&id).await.unwrap();
        assert_eq!(st.children[0].status, JobStatus::Running);
        assert_eq!(st.children[0].progress, 99.0);
    }

    // -----------------------------------------------------------------
    // Hồi quy mục 4 (bản 0.4.1): dọn workspace mồ côi lúc khởi động.
    // -----------------------------------------------------------------

    #[test]
    fn cleanup_orphans_removes_dirs_keeps_files() {
        // Thư mục tạm mô phỏng workspace sau lần chạy bị kill: 2 thư mục job
        // mồ côi + 1 file rác (file thường KHÔNG bị xoá vì không phải dir).
        let ws = std::env::temp_dir().join(format!("rvm_test_ws_{}", Uuid::new_v4()));
        std::fs::create_dir_all(ws.join("11111111-1111-1111-1111-111111111111/sub")).unwrap();
        std::fs::create_dir_all(ws.join("22222222-2222-2222-2222-222222222222")).unwrap();
        std::fs::write(ws.join("stray.txt"), "rác").unwrap();

        let removed = cleanup_orphans_in(&ws);

        assert_eq!(removed, 2, "phải xoá đúng 2 thư mục job mồ côi");
        assert!(!ws.join("11111111-1111-1111-1111-111111111111").exists());
        assert!(!ws.join("22222222-2222-2222-2222-222222222222").exists());
        assert!(ws.join("stray.txt").exists(), "file thường nằm ngoài workspace/<job>/ không bị xoá");
        assert!(ws.exists(), "bản thân workspace/ phải còn");
        std::fs::remove_dir_all(&ws).ok();
    }

    // -----------------------------------------------------------------
    // B2: chia phần — mở rộng job con, khoá phần, tên file.
    // -----------------------------------------------------------------

    fn target(id: &str, max: Option<u64>) -> RenderTarget {
        RenderTarget {
            preset_id: id.into(),
            label: id.into(),
            width: Some(1080),
            height: Some(1920),
            fps: 30,
            max_duration_sec: max,
        }
    }

    #[tokio::test]
    async fn expand_children_moi_phan_mot_job_con() {
        let store = JobStore::new();
        let job = job_with_children();
        let id = job.id;
        store.insert(job).await;

        let mut plans: HashMap<String, Vec<Span>> = HashMap::new();
        plans.insert("fb".into(), vec![(0.0, 8.333), (8.333, 16.667), (16.667, 25.0)]);
        store.expand_children(&id, &plans).await;

        let st = store.get_status(&id).await.unwrap();
        assert_eq!(st.total_count, 5, "3 preset, 1 preset chia 3 → 5 job con");
        let keys: Vec<&str> = st.children.iter().map(|c| c.key.as_str()).collect();
        assert_eq!(keys, vec!["tiktok", "fb.phan1", "fb.phan2", "fb.phan3", "yt"]);
        let p2 = st.children.iter().find(|c| c.key == "fb.phan2").unwrap();
        assert_eq!(p2.preset_id, "fb", "preset THẬT giữ nguyên để lưu kho/zip");
        assert_eq!(p2.label, "fb — Phần 2/3");
        let part = p2.part.unwrap();
        assert_eq!((part.index, part.total, part.start, part.end), (2, 3, 8.333, 16.667));
        assert!(st.children[0].part.is_none(), "preset không chia không có part");
        assert_eq!(store.child_keys(&id).await, keys.iter().map(|k| k.to_string()).collect::<Vec<_>>());
    }

    #[tokio::test]
    async fn progress_job_con_phan_cong_vao_cha_khong_lui() {
        let store = JobStore::new();
        let job = job_with_children();
        let id = job.id;
        store.insert(job).await;
        let mut plans: HashMap<String, Vec<Span>> = HashMap::new();
        plans.insert("tiktok".into(), vec![(0.0, 10.0), (10.0, 20.0)]);
        store.expand_children(&id, &plans).await;

        // Chỉ phần 2 của tiktok chạy tới 50% → cha = 50/4 = 12.5.
        store.mark_child_running(&id, "tiktok.phan2").await;
        store.set_child_progress(&id, "tiktok.phan2", 50.0).await;
        let st = store.get_status(&id).await.unwrap();
        assert_eq!(st.progress, 12.5);
        let c = |k: &str| st.children.iter().find(|c| c.key == k).unwrap().clone();
        assert_eq!(c("tiktok.phan1").status, JobStatus::Queued);
        assert_eq!(c("tiktok.phan2").status, JobStatus::Running);
        assert_eq!(c("tiktok.phan1").progress, 0.0);
        // Phần 1 bắt đầu chạy (progress về 0) → cha không lùi.
        store.mark_child_running(&id, "tiktok.phan1").await;
        let st = store.get_status(&id).await.unwrap();
        assert_eq!(st.progress, 12.5, "cha không lùi khi job con mới bắt đầu");
        // Xong hết → 100, tên file theo khoá phần.
        store.update_child(&id, "tiktok.phan1", |c| {
            c.status = JobStatus::Done;
            c.progress = 100.0;
            c.filename = Some("Ten_phan1.mp4".into());
        })
        .await;
        for k in ["tiktok.phan2", "fb", "yt"] {
            store.update_child(&id, k, |c| {
                c.status = JobStatus::Done;
                c.progress = 100.0;
            })
            .await;
        }
        let st = store.get_status(&id).await.unwrap();
        assert_eq!((st.status, st.progress, st.done_count, st.total_count), (JobStatus::Done, 100.0, 4, 4));
        assert_eq!(store.get_child_display_name(&id, "tiktok.phan1").await.as_deref(), Some("Ten_phan1.mp4"));
        // Khoá cũ của preset không còn tồn tại → không trả gì.
        assert_eq!(store.get_child_display_name(&id, "tiktok").await, None);
    }

    #[tokio::test]
    async fn cancel_danh_dau_ca_phan_chua_chay() {
        let store = JobStore::new();
        let mut job = job_with_children();
        job.cancel = Some(CancellationToken::new());
        job.status = JobStatus::Running;
        let id = job.id;
        store.insert(job).await;
        let mut plans: HashMap<String, Vec<Span>> = HashMap::new();
        plans.insert("fb".into(), vec![(0.0, 10.0), (10.0, 20.0), (20.0, 30.0)]);
        store.expand_children(&id, &plans).await;

        assert!(store.cancel(&id).await);
        let st = store.get_status(&id).await.unwrap();
        assert_eq!(st.status, JobStatus::Cancelled);
        assert!(st.children.iter().all(|c| c.status == JobStatus::Cancelled), "mọi phần chưa chạy đều bị huỷ");
    }

    /// Huỷ đúng lúc pipeline còn bước cuối (route huỷ xoá thư mục job ngay):
    /// token huỷ phải còn tra được, lỗi phát sinh sau đó KHÔNG đổi "đã huỷ"
    /// thành "lỗi", job con lỗi cũng không đổi trạng thái cha.
    #[tokio::test]
    async fn huy_roi_khong_bi_ghi_de_bang_loi_phat_sinh_sau_do() {
        let store = JobStore::new();
        let mut job = job_with_children();
        job.cancel = Some(CancellationToken::new());
        job.status = JobStatus::Running;
        let id = job.id;
        store.insert(job).await;
        for k in ["tiktok", "fb", "yt"] {
            store.mark_child_running(&id, k).await;
        }

        assert!(store.cancel(&id).await);
        assert!(store.was_cancelled(&id).await);
        // Token vẫn lấy được theo job_id và đã ở trạng thái huỷ → mọi run_step
        // sau đó dừng ngay, không chạy nốt ffmpeg trên file đã bị dọn.
        let token = store.get_cancel_token(&id).await.expect("token huỷ không bị take()");
        assert!(token.is_cancelled());
        assert!(is_cancelled(&store, &id).await);

        // Bước cuối của chuỗi chung báo lỗi (ffprobe không thấy file) → bỏ qua.
        fail(&store, &id, "Không đo được clip sau chuẩn hoá.").await;
        let st = store.get_status(&id).await.unwrap();
        assert_eq!(st.status, JobStatus::Cancelled);
        assert!(st.error.is_none(), "job đã huỷ không bị gắn thông báo lỗi");

        // Hai phần kịp xong, phần còn lại lỗi (file trung gian đã bị dọn) → cha
        // vẫn "đã huỷ", không thành "xong 2/3" kèm thông báo lỗi.
        for k in ["tiktok", "fb"] {
            store
                .update_child(&id, k, |c| {
                    c.status = JobStatus::Done;
                    c.progress = 100.0;
                })
                .await;
        }
        store
            .update_child(&id, "yt", |c| {
                c.status = JobStatus::Error;
                c.error = Some("ffmpeg lỗi".into());
            })
            .await;
        let st = store.get_status(&id).await.unwrap();
        assert_eq!(st.status, JobStatus::Cancelled);
        assert!(st.error.is_none());

        // Huỷ quá muộn (mọi job con đều xong) thì vẫn báo xong — không mất kết quả.
        let store2 = JobStore::new();
        let mut job2 = job_with_children();
        job2.cancel = Some(CancellationToken::new());
        job2.status = JobStatus::Running;
        let id2 = job2.id;
        store2.insert(job2).await;
        assert!(store2.cancel(&id2).await);
        for k in ["tiktok", "fb", "yt"] {
            store2
                .update_child(&id2, k, |c| {
                    c.status = JobStatus::Done;
                    c.progress = 100.0;
                })
                .await;
        }
        store2.finish(&id2).await;
        assert_eq!(store2.get_status(&id2).await.unwrap().status, JobStatus::Done);

        // Job thường (chưa huỷ) báo lỗi như cũ.
        let store3 = JobStore::new();
        let job3 = job_with_children();
        let id3 = job3.id;
        store3.insert(job3).await;
        fail(&store3, &id3, "Lỗi thật").await;
        let st = store3.get_status(&id3).await.unwrap();
        assert_eq!(st.status, JobStatus::Error);
        assert_eq!(st.error.as_deref(), Some("Lỗi thật"));
    }

    #[test]
    fn output_filename_phan_theo_quy_tac_a2() {
        let t = target("tiktok_9x16", Some(180));
        let named = OutputNamePlan::default_plan("Ten", false, "2026-01-01");
        let unnamed = OutputNamePlan::default_plan("", false, "2026-01-01");
        assert_eq!(output_filename(&t, &named, false, Some(1)), "Ten_phan1.mp4");
        assert_eq!(output_filename(&t, &named, true, Some(2)), "Ten_tiktok_9x16_phan2.mp4");
        assert_eq!(output_filename(&t, &named, false, None), "Ten.mp4");
        assert_eq!(output_filename(&t, &unnamed, false, Some(3)), "radio_tiktok_9x16_1080x1920_phan3.mp4");
    }

    #[test]
    fn output_filename_theo_mau_c2() {
        let t = target("tiktok_9x16", Some(180));
        let mp3 = target("audio_only", Some(0));
        let plan = |p: &str| OutputNamePlan::new(Some(p), "Kem chống nắng", true, "2026-12-01").expect("mẫu hợp lệ");
        // Thiếu {preset} + nhiều preset → tự nối preset; thiếu {phan} + chia phần → tự nối _phan<n>.
        let p = plan("{ten}-{ngay}");
        assert_eq!(output_filename(&t, &p, false, None), "Kem-chong-nang-2026-12-01.mp4");
        assert_eq!(output_filename(&t, &p, true, Some(2)), "Kem-chong-nang-2026-12-01_tiktok_9x16_phan2.mp4");
        assert_eq!(output_filename(&mp3, &p, false, None), "Kem-chong-nang-2026-12-01.mp3");
        // Có đủ thẻ → dùng nguyên mẫu.
        let p = plan("{ngay}/{ten}".replace('/', "_").as_str());
        assert_eq!(output_filename(&t, &p, false, None), "2026-12-01_Kem-chong-nang.mp4");
        let p = plan("{phan}_{preset}");
        assert_eq!(output_filename(&t, &p, true, Some(1)), "1_tiktok_9x16.mp4");
        assert_eq!(output_filename(&t, &p, true, None), "tiktok_9x16.mp4");
        // Mẫu không có {ten} mà tên trống vẫn ra tên; mẫu ra rỗng → tên mặc định cũ.
        let p = plan("{ngay}");
        assert_eq!(output_filename(&t, &p, false, None), "2026-12-01.mp4");
        let p = OutputNamePlan::new(Some("{phan}"), "", false, "2026-12-01").expect("mẫu hợp lệ");
        assert_eq!(output_filename(&t, &p, false, None), "radio_tiktok_9x16_1080x1920.mp4");
    }

    #[test]
    fn mix_options_validate_va_can_buoc_tron() {
        let m = MixOptions::default();
        assert!(m.validate().is_ok());
        // Mặc định: nhạc nền 15% (có file thì trộn), loudnorm tắt.
        assert!(m.needed(true), "có file nhạc nền → phải trộn");
        assert!(!m.needed(false), "không file, không loudnorm → bỏ qua bước trộn");
        let mut m2 = m.clone();
        m2.bgm_volume = 0.0;
        assert!(!m2.needed(true), "nhạc nền 0% = im → không trộn");
        m2.loudnorm = true;
        assert!(m2.needed(false), "loudnorm một mình vẫn cần bước trộn");
        let mut bad = m.clone();
        bad.loudnorm_i = -40.0;
        assert!(bad.validate().is_err());
        bad = m.clone();
        bad.duck_ratio = 0.5;
        assert!(bad.validate().is_err());
        bad = m.clone();
        bad.bgm_volume = 150.0;
        assert!(bad.validate().is_err());
        bad = m.clone();
        bad.duck_threshold_db = 5.0;
        assert!(bad.validate().is_err());
        // Đặc tả: ducking chỉ xuất hiện khi có nhạc nền + bật; loudnorm có measured của lượt 2.
        let spec = m.mix_spec(true, 80.0, 20.0, None);
        assert_eq!(spec.radio_volume_pct, 80.0);
        assert_eq!(spec.bgm_volume_pct, Some(15.0));
        assert!(spec.ducking.is_none());
        assert!(spec.loudnorm.is_none());
        assert!(spec.needed());
        let mut m3 = m.clone();
        m3.ducking = true;
        m3.loudnorm = true;
        m3.loudnorm_i = -16.0;
        let spec = m3.mix_spec(false, 100.0, 20.0, None);
        assert!(spec.ducking.is_none(), "không nhạc nền → không ducking");
        assert!(spec.bgm_volume_pct.is_none());
        let ln = spec.loudnorm.expect("loudnorm bật");
        assert_eq!(ln.target_i, -16.0);
        assert!(ln.measured.is_none());
        let spec = m3.mix_spec(true, 100.0, 20.0, None);
        let d = spec.ducking.expect("có nhạc nền + bật ducking");
        assert_eq!((d.threshold_db, d.ratio, d.attack_ms, d.release_ms), (-26.0, 6.0, 20.0, 400.0));
    }

    #[test]
    fn job_options_serialise_dung_dang_cho_template() {
        // Dạng flat (UI cũ) → JSON chỉ còn `audio` lồng, không rò alias flat.
        let opts: JobOptions = serde_json::from_str(
            r#"{"presets":[{"id":"tiktok_9x16"}],"volume":120,"fade_out":1.5,"output_name":"Ten","mix":{"bgm_volume":25,"ducking":true}}"#,
        )
        .expect("options hợp lệ");
        assert_eq!(opts.audio().volume, 120.0);
        assert_eq!(opts.mix.bgm_volume, 25.0);
        assert!(opts.mix.ducking);
        let v = serde_json::to_value(&opts).expect("serialize");
        assert!(v.get("volume").is_none(), "alias flat không được ghi ra");
        assert!(v.get("fade_out").is_none());
        assert!(v.get("output_name").is_none(), "tên sản phẩm không thuộc template");
        assert_eq!(v["mix"]["bgm_volume"], 25.0);
        assert_eq!(v["mix"]["duck_threshold_db"], -26.0);
        assert_eq!(v["presets"][0]["id"], "tiktok_9x16");
        let round: JobOptions = serde_json::from_value(v).expect("deserialize lại");
        assert_eq!(round.mix, opts.mix);
    }

    #[test]
    fn needs_split_theo_gioi_han_va_audio_only() {
        assert!(needs_split(&target("reels", Some(90)), 500.0));
        assert!(!needs_split(&target("reels", Some(90)), 90.0), "vừa giới hạn không chia");
        assert!(!needs_split(&target("tiktok", Some(0)), 500.0), "0 = không giới hạn");
        assert!(!needs_split(&target("tiktok", None), 500.0));
        assert!(!needs_split(&target("audio_only", Some(60)), 500.0), "MP3 không chia");
    }


    #[test]
    fn parts_for_mot_phan_khi_khong_chia() {
        let plans: HashMap<String, Vec<Span>> = HashMap::new();
        let one = parts_for(&target("fb", Some(90)), &plans);
        assert_eq!((one.len(), one[0].key.as_str(), one[0].part.is_none()), (1, "fb", true));
        let mut plans = plans;
        plans.insert("fb".into(), vec![(0.0, 3.0), (3.0, 6.0)]);
        let two = parts_for(&target("fb", Some(90)), &plans);
        assert_eq!(two.iter().map(|p| p.key.as_str()).collect::<Vec<_>>(), vec!["fb.phan1", "fb.phan2"]);
        assert_eq!(two[1].part.unwrap().index, 2);
    }

    #[test]
    fn cleanup_orphans_empty_or_missing_dir() {
        // Workspace trống → 0; workspace chưa tồn tại → 0, không panic.
        let ws = std::env::temp_dir().join(format!("rvm_test_empty_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&ws).unwrap();
        assert_eq!(cleanup_orphans_in(&ws), 0);
        std::fs::remove_dir_all(&ws).unwrap();
        let missing = std::env::temp_dir().join(format!("rvm_test_missing_{}", Uuid::new_v4()));
        assert_eq!(cleanup_orphans_in(&missing), 0);
    }

    // ==== B4: options mặc định + độ dài phần =================================

    #[test]
    fn b4_options_mac_dinh_crossfade_0_5_va_khong_trim() {
        let o: JobOptions = serde_json::from_str(r#"{"presets":[{"id":"tiktok"}]}"#).unwrap();
        assert!((o.loop_crossfade_sec - 0.5).abs() < 1e-9, "mặc định 0.5s");
        assert!(o.audio_trim.is_empty());
    }

    #[test]
    fn b4_options_doc_duoc_trim_va_crossfade_0() {
        let o: JobOptions = serde_json::from_str(
            r#"{"presets":[{"id":"tiktok"}],"loop_crossfade_sec":0,"audio_trim":[{"index":1,"start":5.5,"end":17}]}"#,
        )
        .unwrap();
        assert_eq!(o.loop_crossfade_sec, 0.0, "0 = tắt");
        assert_eq!(o.audio_trim, vec![AudioTrim { index: 1, start: 5.5, end: 17.0 }]);
    }

    #[test]
    fn part_out_duration_theo_phan_hoac_gioi_han() {
        let max = Some(60u64);
        // Không chia: min(audio, giới hạn).
        assert_eq!(part_out_duration(None, 25.0, max), 25.0);
        assert_eq!(part_out_duration(None, 150.0, max), 60.0);
        assert_eq!(part_out_duration(None, 150.0, Some(0)), 150.0, "0 = không giới hạn");
        // Có phần: đúng độ dài phần, bất kể giới hạn.
        let p = ChildPart { index: 2, total: 3, start: 60.0, end: 110.0 };
        assert_eq!(part_out_duration(Some(&p), 150.0, max), 50.0);
    }

    #[tokio::test]
    async fn job_notes_xuat_hien_trong_status_va_khong_trung() {
        let store = JobStore::new();
        let job = job_with_children();
        let id = job.id;
        let notes = vec!["Crossfade điểm nối đã TẮT: chuỗi video chỉ dài 0.80s (cần ≥ 1s) — lặp cắt cứng.".to_string()];
        store.insert(job).await;
        store.add_note(&id, notes[0].clone()).await;
        store.add_note(&id, notes[0].clone()).await;
        let resp = store.get_status(&id).await.unwrap();
        assert_eq!(resp.notes, notes, "ghi chú có trong response, không thêm trùng");
        let json = serde_json::to_value(&resp).unwrap();
        assert_eq!(json["notes"][0], serde_json::json!(notes[0]));
    }

    #[tokio::test]
    async fn job_status_khong_gui_notes_khi_trong() {
        let store = JobStore::new();
        let job = job_with_children();
        let id = job.id;
        store.insert(job).await;
        let json = serde_json::to_value(store.get_status(&id).await.unwrap()).unwrap();
        assert!(json.get("notes").is_none(), "không có ghi chú thì không gửi field: {json}");
    }
}
