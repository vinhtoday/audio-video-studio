//! Dữ liệu của job: tuỳ chọn người dùng (JobOptions, AudioOptions,
//! MixOptions, SplitOptions, AudioTrim), file đính kèm, trạng thái job
//! cha/con và các khối request/trạng thái gửi cho API.


use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::ffmpeg::{FitMode};
use crate::naming::OutputNamePlan;
use crate::presets::{RenderTarget};

use crate::textover::{SubtitleOptions, TextOverlayOptions, TextPosition, WatermarkOptions};
use crate::visuals::{VisualOptions};

/// Các file đính kèm giai đoạn 3 (đã lưu xuống job_dir khi parse multipart).
#[derive(Debug, Clone, Default)]
pub struct Uploads {
    pub subtitle: Option<PathBuf>,
    pub logo: Option<PathBuf>,
    /// Font upload: id (tên file gốc) → đường dẫn đã lưu.
    pub fonts: HashMap<String, PathBuf>,
    /// C2: nhạc nền (1 file, tuỳ chọn) — trộn với radio ở bước [0b].
    pub bgm: Option<PathBuf>,
    /// M3: ảnh nền thẻ tiêu đề dùng chung (field `part_title_image`).
    pub part_title_image: Option<PathBuf>,
    /// M3: ảnh nền thẻ riêng từng phần (field `part_image_<index>`).
    pub part_images: std::collections::BTreeMap<usize, PathBuf>,
}

impl Uploads {
    /// Mọi bước đổi đường dẫn (staging, ghép biến thể, cập nhật dự án) phải
    /// xử lý cùng một bộ tệp, kể cả ảnh thẻ của từng phần.
    pub(crate) fn paths_mut(&mut self) -> impl Iterator<Item = &mut PathBuf> {
        self.subtitle.iter_mut()
            .chain(&mut self.logo)
            .chain(&mut self.bgm)
            .chain(&mut self.part_title_image)
            .chain(self.part_images.values_mut())
            .chain(self.fonts.values_mut())
    }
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

fn default_audio_intermediate() -> String {
    "flac".into()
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
    /// K2: giới hạn đã chốt phía client (tier / số phút tuỳ chỉnh của người
    /// dùng) gửi kèm mỗi job — project.json tự đủ thông tin, render CLI ra
    /// kết quả giống UI. None (project/template cũ) = mặc định của preset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_duration_sec: Option<u64>,
    /// K2: mức khuyến nghị (mềm) đi kèm để hiển thị lại; không ảnh hưởng render.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommended_sec: Option<u64>,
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
    /// M3: thẻ tiêu đề từng phần khi chia (≥ 2 phần).
    #[serde(default)]
    pub part_title: PartTitleOptions,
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
    /// Codec của file TRUNG GIAN khi phải ghép nhiều audio / trim (bước [0]):
    /// "flac" (mặc định — không mất dữ liệu, pass cuối chỉ nén AAC một lần),
    /// "wav" (PCM, to nhất) hoặc "aac" (cách cũ: AAC 192k → pass cuối nén
    /// tiếp thành thế hệ AAC thứ hai). Xem `ffmpeg::AUDIO_INTERMEDIATES`.
    #[serde(default = "default_audio_intermediate")]
    pub audio_intermediate: String,
    /// C4: chế độ ghép — "sequential" (mặc định, hành vi cũ), "audio_per_video"
    /// (1 audio × N video), "video_per_audio" (N audio × video, ghép cặp theo
    /// thứ tự, video lặp vòng khi thiếu). create_job lập "biến thể" từ đây.
    #[serde(default)]
    pub merge_mode: String,
    /// C4: bảng đặt tên "tên file nguồn → tên sản phẩm" (CSV/TSV, 1 dòng 1
    /// mục) cho chế độ ghép; None/rỗng → "Tên sản phẩm" + số thứ tự `{stt}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_names: Option<String>,
    /// M2: chỉ dùng cho `POST /api/preview` — không phải tuỳ chọn của bản
    /// xuất (skip_serializing: không lưu vào template/project và không vào
    /// vân tay input của manifest).
    #[serde(default, skip_serializing)]
    pub preview: PreviewOptions,
}

/// M2: tuỳ chọn riêng của bản xem thử (`options.preview` trong request
/// `POST /api/preview`).
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct PreviewOptions {
    /// Xem thử 10 giây đầu của phần chia thứ N (1-based) — cửa sổ đặt vào
    /// đầu phần N theo đúng kế hoạch chia của bản xuất, video nền dịch đúng
    /// pha và nhạc nền đúng pha tại điểm đó. None = theo `start_sec`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<usize>,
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
            audio_intermediate: default_audio_intermediate(),
            merge_mode: String::new(),
            merge_names: None,
            preview: Default::default(),
            part_title: Default::default(),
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
    /// Mọi file đầu vào của request (video, audio, phụ đề, logo, nhạc nền, font, ảnh thẻ).
    pub fn input_paths(&self) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = self.video_paths.iter().chain(&self.audio_paths).cloned().collect();
        v.extend(self.uploads.subtitle.iter().chain(self.uploads.logo.iter()).chain(&self.uploads.bgm).cloned());
        v.extend(self.uploads.fonts.values().cloned());
        v.extend(self.uploads.part_title_image.iter().chain(self.uploads.part_images.values()).cloned());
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
    /// K3: chiến lược chia (khi mode = "split"):
    /// - "platform_max" (mặc định): theo giới hạn của từng nền tảng (K2);
    /// - "recommended": dùng mức khuyến nghị của preset nếu có (vd Reels
    ///   3 phút), không có thì dùng giới hạn nền tảng;
    /// - "target_minutes": người dùng nhập N phút (1–600) — phần nào cũng
    ///   ≤ min(N phút, giới hạn nền tảng);
    /// - "none": không chia; UI hiện danh sách nền tảng bị vượt + xác nhận.
    #[serde(default = "default_split_strategy")]
    pub strategy: String,
    /// K3: N phút của chiến lược "target_minutes" (1–600).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_minutes: Option<u64>,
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
    /// M2: video nền nối tiếp giữa các phần (mặc định BẬT — thay đổi hành vi
    /// so với bản trước). Phần k dựng nền bắt đầu đúng chỗ phần k-1 kết thúc
    /// (pha s_k mod U của chu kỳ lặp), như thể một video nền lặp liên tục bị
    /// cắt ra. `false` = hành vi cũ: mỗi phần nền lặp lại từ đầu.
    #[serde(default = "default_continuous_background")]
    pub continuous_background: bool,
}

/// K3: các chiến lược chia phần hợp lệ (đối chiếu khi validate).
pub const SPLIT_STRATEGIES: &[&str] = &["platform_max", "recommended", "target_minutes", "none"];

fn default_split_mode() -> String {
    "cut".into()
}

fn default_split_strategy() -> String {
    "platform_max".into()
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
/// M2: video nền nối tiếp mặc định BẬT — project.json/template cũ không có
/// trường này vẫn dịch ra `true`.
fn default_continuous_background() -> bool {
    true
}

impl Default for SplitOptions {
    fn default() -> Self {
        Self {
            mode: default_split_mode(),
            strategy: default_split_strategy(),
            target_minutes: None,
            label_enabled: false,
            label_position: default_label_position(),
            label_size_px: default_label_size(),
            label_color: default_label_color(),
            cuts: HashMap::new(),
            continuous_background: default_continuous_background(),
        }
    }
}

impl Default for PartTitlePart {
    fn default() -> Self {
        Self { index: 1, title: None, image_ref: None }
    }
}

impl SplitOptions {
    pub fn enabled(&self) -> bool {
        self.mode == "split"
    }

    /// K3: "none" — không chia phần (kể cả khi mode = "split").
    pub fn strategy_none(&self) -> bool {
        self.strategy == "none"
    }

    /// K3: giới hạn (giây; 0 = không giới hạn) dùng để LẬP KẾ HOẠCH chia
    /// phần theo chiến lược. `recommended` là mức khuyến nghị job mang
    /// theo (options.presets[i].recommended_sec), `max` là giới hạn nền
    /// tảng CÓ HIỆU LỰC (tier / số phút tuỳ chỉnh đã áp — K2). Giá trị lạ
    /// của strategy đã bị chặn ở validate nên nhánh _ là platform_max.
    pub fn plan_limit_sec(&self, recommended: Option<u64>, max: Option<u64>) -> f64 {
        match self.strategy.as_str() {
            "recommended" => match recommended.filter(|n| *n > 0) {
                Some(r) => r as f64,
                None => max.unwrap_or(0) as f64,
            },
            "target_minutes" => {
                let n = self.target_minutes.unwrap_or(0) as f64 * 60.0;
                if n <= 0.0 {
                    return 0.0;
                }
                match max.filter(|m| *m > 0) {
                    Some(m) => n.min(m as f64),
                    None => n,
                }
            }
            _ => max.unwrap_or(0) as f64,
        }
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

    /// K3 (bảo mật): mọi trường màu của options phải là hex `#RRGGBB`.
    ///
    /// Các màu này được nối thẳng vào filtergraph ffmpeg (`fontcolor=`,
    /// `bordercolor=`, `colors=`…). Không kiểm tra thì một giá trị chứa
    /// `,`/`:`/`;` có thể chấm dứt filter hiện tại và chèn filter mới
    /// (kể cả `drawtext=textfile=<file>` → đọc file tuỳ ý vào khung hình).
    /// Áp cho cả `/api/jobs`, bản xem thử, project render và template.
    pub fn validate_colors(&self) -> Result<(), String> {
        let mut bad: Vec<String> = Vec::new();
        let mut check = |field: &str, v: &str| {
            if crate::textover::parse_hex_color(v).is_none() {
                bad.push(format!("{field} = \"{v}\""));
            }
        };
        let t = &self.text;
        if t.active() {
            check("text.color", &t.color);
            check("text.border_color", &t.border_color);
            if let Some(b) = t.box_color.as_deref() {
                check("text.box_color", b);
            }
            check("text.shadow_color", &t.shadow_color);
            if let Some(a) = t.accent_layer.as_ref() {
                check("text.accent_layer.color", &a.color);
            }
        }
        let w = &self.watermark;
        if w.active_text() {
            check("watermark.color", &w.color);
            check("watermark.border_color", &w.border_color);
        }
        let s = &self.subtitle;
        if s.active() {
            check("subtitle.color", &s.color);
            check("subtitle.outline_color", &s.outline_color);
            check("subtitle.karaoke_read_color", &s.karaoke_read_color);
            check("subtitle.karaoke_unread_color", &s.karaoke_unread_color);
        }
        let th = &self.thumbnail;
        if th.enabled {
            check("thumbnail.color", &th.color);
            check("thumbnail.outline_color", &th.outline_color);
        }
        if self.visuals.visualizer != "none" {
            check("visuals.visualizer_color", &self.visuals.visualizer_color);
        }
        if bad.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "Màu phải là mã hex #RRGGBB — giá trị không hợp lệ: {}",
                bad.join(", ")
            ))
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

/// Mức phủ của thẻ tiêu đề cuối mỗi phần (trừ phần cuối).
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct PartTitleEndCard {
    #[serde(default)]
    pub enabled: bool,
    /// Thời lượng thẻ kết (1–10 giây).
    #[serde(default = "pt_end_seconds")]
    pub seconds: f64,
    /// Mẫu chữ: biến {phan_sau}, {tieu_de_phan}, {ten}… đều dùng được.
    #[serde(default = "pt_end_text")]
    pub text: String,
}

impl Default for PartTitleEndCard {
    fn default() -> Self {
        Self { enabled: false, seconds: pt_end_seconds(), text: pt_end_text() }
    }
}

fn pt_end_seconds() -> f64 {
    3.0
}
fn pt_end_text() -> String {
    "Xem tiếp Phần {phan_sau}".into()
}

/// Nền của thẻ tiêu đề.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct PartTitleBg {
    /// "image" (ảnh dùng chung `part_title_image` / ảnh riêng phần) |
    /// "blur_frame" (khung đầu của phần, làm mờ + tối) | "color".
    #[serde(default = "pt_bg_kind")]
    pub kind: String,
    /// Màu nền khi kind = "color" (hex #RRGGBB).
    #[serde(default = "pt_bg_color")]
    pub color: String,
}

impl Default for PartTitleBg {
    fn default() -> Self {
        Self { kind: pt_bg_kind(), color: pt_bg_color() }
    }
}

fn pt_bg_kind() -> String {
    "image".into()
}
fn pt_bg_color() -> String {
    "#000000".into()
}

/// Tuỳ chỉnh riêng một phần: tiêu đề và/hoặc ảnh nền riêng.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct PartTitlePart {
    /// Số phần, 1-based.
    pub index: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Tham chiếu ảnh riêng: "part_image_<index>" (đúng tên field upload).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_ref: Option<String>,
}

/// M3: thẻ tiêu đề hiện ở `seconds` giây đầu của MỖI phần khi chia (≥ 2
/// phần). Nền phủ kín khung (cover) theo preset; chữ dùng đúng bộ kiểu chữ
/// overlay (options.text: font/cỡ/màu/viền/viết hoa), tự xuống dòng, nằm
/// trong vùng an toàn, né watermark/phụ đề. Kiểu chữ không có trường riêng.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct PartTitleOptions {
    #[serde(default)]
    pub enabled: bool,
    /// Thời lượng thẻ (1–10 giây).
    #[serde(default = "pt_seconds")]
    pub seconds: f64,
    /// Mờ vào/ra (0–1.5 giây).
    #[serde(default = "pt_fade")]
    pub fade: f64,
    /// Vị trí chữ: trên / giữa / dưới.
    #[serde(default = "pt_position")]
    pub position: TextPosition,
    /// Mẫu tiêu đề: {ten} {phan} {tong_phan} {phan_truoc} {phan_sau}
    /// {tieu_de_phan} {phan_sau_tieu_de}.
    #[serde(default = "pt_template")]
    pub text_template: String,
    #[serde(default)]
    pub bg: PartTitleBg,
    #[serde(default)]
    pub end_card: PartTitleEndCard,
    /// "off" (mặc định) | "first_cue": lấy câu phụ đề đầu của phần (từ SRT/
    /// ASR), cắt ≤ 60 ký tự, làm {tieu_de_phan}; thiếu thì dùng mẫu.
    #[serde(default)]
    pub auto_titles: String,
    /// Tuỳ chỉnh từng phần: tiêu đề / ảnh riêng.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub per_part: Vec<PartTitlePart>,
}

impl Default for PartTitleOptions {
    fn default() -> Self {
        Self {
            enabled: false,
            seconds: pt_seconds(),
            fade: pt_fade(),
            position: pt_position(),
            text_template: pt_template(),
            bg: Default::default(),
            end_card: Default::default(),
            auto_titles: String::new(),
            per_part: Vec::new(),
        }
    }
}

fn pt_seconds() -> f64 {
    3.0
}
fn pt_fade() -> f64 {
    0.4
}
fn pt_position() -> TextPosition {
    TextPosition::Middle
}
fn pt_template() -> String {
    "{ten} — Phần {phan}/{tong_phan}".into()
}

impl PartTitleOptions {
    /// Có thẻ nào để dựng không (khi chia ≥ 2 phần).
    pub fn active(&self, total_parts: usize) -> bool {
        self.enabled && total_parts >= 2
    }

    /// Kiểm tra khoảng + giá trị lạ (khi bật). Ảnh upload kiểm riêng ở
    /// create_job (đọc được, đúng định dạng, ≤ 10 MB).
    pub fn validate(&self) -> Result<(), String> {
        if !self.enabled {
            return Ok(());
        }
        if !(1.0..=10.0).contains(&self.seconds) {
            return Err("Thời lượng thẻ tiêu đề phải từ 1 đến 10 giây.".into());
        }
        if !(0.0..=1.5).contains(&self.fade) {
            return Err("Độ mờ vào/ra của thẻ tiêu đề phải từ 0 đến 1.5 giây.".into());
        }
        if !matches!(self.bg.kind.as_str(), "image" | "blur_frame" | "color") {
            return Err("Nền thẻ tiêu đề chỉ nhận \"image\", \"blur_frame\" hoặc \"color\".".into());
        }
        if !matches!(self.auto_titles.as_str(), "" | "off" | "first_cue") {
            return Err("Tiêu đề tự động chỉ nhận \"off\" hoặc \"first_cue\".".into());
        }
        if !(1.0..=10.0).contains(&self.end_card.seconds) {
            return Err("Thời lượng thẻ kết phải từ 1 đến 10 giây.".into());
        }
        let hex = self.bg.color.trim().strip_prefix('#').unwrap_or(self.bg.color.trim());
        if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err("Màu nền thẻ tiêu đề phải là hex #RRGGBB.".into());
        }
        let mut seen = std::collections::HashSet::new();
        for p in &self.per_part {
            if p.index == 0 {
                return Err("Số phần trong tuỳ chỉnh thẻ phải ≥ 1.".into());
            }
            if !seen.insert(p.index) {
                return Err(format!("Tuỳ chỉnh thẻ có số phần {} lặp lại.", p.index));
            }
            if let Some(r) = &p.image_ref {
                let tail = r.strip_prefix("part_image_");
                let ok = tail.is_some_and(|n| n.parse::<usize>().is_ok());
                if !ok {
                    return Err(format!(
                        "Tham chiếu ảnh thẻ \"{r}\" không hợp lệ (phải là \"part_image_<số phần>\")."
                    ));
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
/// C2: tuỳ chọn trộn nhạc nền + ducking + loudnorm (`mix` trong options).
/// Nhạc nền là file upload riêng (field multipart `bgm`); struct này chỉ mô
/// tả cách trộn nó với radio. Mặc định = "hợp lý" cho radio + nhạc nhẹ:
/// nhạc nền 15%, ducking ngưỡng −26 dB / tỉ lệ 6 / attack 20 ms / release
/// 400 ms (tắt), loudnorm I = −14 (tắt).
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

/// K5: phần đã xong hợp lệ từ lần chạy trước, gắn vào job NGAY lúc tạo (CLI
/// `batch --resume` sau khi tắt máy — job store không còn gì của lần trước).
/// `skip` = khoá các phần bỏ qua render; `outputs` = (khoá, file đã xuất).
#[derive(Debug, Clone, Default)]
pub struct ResumeSeed {
    pub skip: Vec<String>,
    pub outputs: Vec<(String, PathBuf)>,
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
    /// K3: khoá các phần đã xong + còn hợp lệ của job "Tiếp tục" — không
    /// render lại (route đã ffprobe kiểm file trong kho).
    #[allow(clippy::type_complexity)]
    pub resume_skip: Option<Arc<Vec<String>>>,
    /// K3: (khoá, đường dẫn workspace đã hardlink về) của các phần đã xong
    /// từ lần chạy trước — nạp thẳng vào bộ output để vào zip.
    #[allow(clippy::type_complexity)]
    pub resume_outputs: Option<Vec<(String, PathBuf)>>,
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
