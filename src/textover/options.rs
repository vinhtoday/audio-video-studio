//! Tuỳ chọn từng lớp phủ: kiểu vị trí / animation (chữ, watermark),
//! struct tuỳ chọn chữ, phụ đề, watermark và giá trị mặc định
//! (nguyên văn từ `textover.rs`).


use serde::{Deserialize, Serialize};

use crate::subtitle::{SubtitleStyleKind};

use super::FontChoice;

// ---------------------------------------------------------------------------
// Vị trí
// ---------------------------------------------------------------------------

/// Vị trí chữ overlay: trên / giữa / dưới (căn ngang giữa).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TextPosition {
    Top,
    Middle,
    #[default]
    Bottom,
}

/// Vị trí watermark: 4 góc + giữa.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WmPosition {
    TopLeft,
    TopRight,
    BottomLeft,
    #[default]
    BottomRight,
    Center,
}

/// Watermark dạng chữ hay logo ảnh.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WmKind {
    #[default]
    Text,
    Logo,
}

/// Hiệu ứng vào/ra của chữ overlay.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TextAnimation {
    /// Mờ dần vào lúc đầu, mờ dần ra lúc cuối (mặc định).
    #[default]
    Fade,
    /// Không hiệu ứng.
    #[serde(rename = "none")]
    Off,
    /// Trượt vào từ phía ngoài khung.
    Slide,
    /// Nảy bật vào (ease-out-back).
    Pop,
}

// ---------------------------------------------------------------------------
// Tuỳ chọn từng lớp
// ---------------------------------------------------------------------------

/// Chữ overlay (tiêu đề, câu chat radio...).
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TextOverlayOptions {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub font: FontChoice,
    /// Cỡ chữ theo baseline 1080px — tự co giãn theo preset (min(W,H)/1080).
    #[serde(default = "default_text_size")]
    pub size_px: u32,
    #[serde(default = "default_white")]
    pub color: String,
    #[serde(default = "default_border_w")]
    pub border_w: u32,
    #[serde(default = "default_black")]
    pub border_color: String,
    #[serde(default)]
    pub position: TextPosition,
    /// None = hiện từ đầu phần video.
    #[serde(default)]
    pub start_sec: Option<f64>,
    /// None = hiện đến hết phần video.
    #[serde(default)]
    pub end_sec: Option<f64>,
    // ---- Style nâng cao (bản 0.3 — thư viện template) ----
    /// Nền sau chữ: màu hex. None/rỗng = không nền.
    #[serde(default)]
    pub box_color: Option<String>,
    /// Độ mờ nền chữ 0–100 (mặc định 80).
    #[serde(default = "default_box_opacity")]
    pub box_opacity: u32,
    /// Đệm nền chữ (padding) theo baseline 1080px, mặc định 16.
    #[serde(default = "default_box_padding")]
    pub box_padding: u32,
    /// Bóng đổ: None = không; Some(x) = offset scaled.
    #[serde(default)]
    pub shadow_offset: Option<f64>,
    /// Màu bóng đổ (mặc định đen).
    #[serde(default = "default_black")]
    pub shadow_color: String,
    /// Khoảng cách THẬT giữa các ký tự, px @1080 (drawtext không có option
    /// tracking nên phải chèn ký tự khoảng cách mảnh — xem `style_text`).
    #[serde(default)]
    pub letter_spacing: f64,
    /// VIẾT HOA toàn bộ nội dung.
    #[serde(default)]
    pub uppercase: bool,
    /// Lớp chữ thứ 2 (đổ màu lệch 1–2px) tạo hiệu ứng 3D/neon.
    #[serde(default)]
    pub accent_layer: Option<AccentLayer>,
    // ---- Bản 0.4 ----
    /// Hiệu ứng vào/ra.
    #[serde(default)]
    pub animation: TextAnimation,
    /// Thời lượng hiệu ứng (giây), kẹp 0.1–3.0.
    #[serde(default = "default_anim_duration")]
    pub anim_duration: f64,
    /// Kịch bản nhiều cảnh: có cảnh thì thay chữ chính `content`.
    #[serde(default)]
    pub scenes: Vec<TextScene>,
}

/// Một cảnh chữ: nội dung + khoảng thời gian hiện (giây theo timeline audio).
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct TextScene {
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub start_sec: Option<f64>,
    /// None = hiện đến khi cảnh kế tiếp bắt đầu (hoặc hết video).
    #[serde(default)]
    pub end_sec: Option<f64>,
    /// None = dùng vị trí của lớp chữ.
    #[serde(default)]
    pub position: Option<TextPosition>,
}

/// Lớp accent vẽ dưới chữ chính (đúng thứ tự filter: accent trước, chính sau).
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AccentLayer {
    /// Màu lớp nền (đỏ neon, vàng, xanh...).
    pub color: String,
    /// Lệch theo trục x px @1080 (âm = trái).
    #[serde(default)]
    pub dx: f64,
    /// Lệch theo trục y px @1080 (âm = lên).
    #[serde(default)]
    pub dy: f64,
}

impl Default for TextOverlayOptions {
    fn default() -> Self {
        Self {
            enabled: false,
            content: String::new(),
            font: FontChoice::Default,
            size_px: default_text_size(),
            color: default_white(),
            border_w: default_border_w(),
            border_color: default_black(),
            position: TextPosition::Bottom,
            start_sec: None,
            end_sec: None,
            box_color: None,
            box_opacity: default_box_opacity(),
            box_padding: default_box_padding(),
            shadow_offset: None,
            shadow_color: default_black(),
            letter_spacing: 0.0,
            uppercase: false,
            accent_layer: None,
            animation: TextAnimation::default(),
            anim_duration: default_anim_duration(),
            scenes: Vec::new(),
        }
    }
}

/// Phụ đề burn-in: file .srt upload hoặc tự nhận diện (ASR), app sinh ASS.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SubtitleOptions {
    #[serde(default)]
    pub enabled: bool,
    /// Phụ đề Tự động: sinh .srt bằng ASR từ audio thay vì upload file.
    #[serde(default)]
    pub auto: bool,
    /// Cỡ chữ theo baseline 1080px (px THẬT của khung — PlayRes = khung).
    #[serde(default = "default_sub_size")]
    pub font_size: u32,
    #[serde(default = "default_white")]
    pub color: String,
    #[serde(default)]
    pub font: FontChoice,
    /// Kiểu: "classic" | "box" | "neon" | "soft".
    #[serde(default)]
    pub style: String,
    /// Vị trí: dưới / giữa / trên.
    #[serde(default)]
    pub position: TextPosition,
    /// Màu viền cho kiểu "neon" (mặc định xanh neon).
    #[serde(default = "default_neon")]
    pub outline_color: String,
    /// F3: engine ASR cho phụ đề tự động — "local" (whisper.cpp, mặc định,
    /// không gửi audio ra ngoài) hoặc "online" (dịch vụ z.ai).
    #[serde(default = "default_asr_engine")]
    pub asr_engine: String,
    /// F3: model whisper (tiny | base | small | medium), chỉ dùng cho local.
    #[serde(default = "default_asr_model")]
    pub asr_model: String,
    /// F3: ngôn ngữ nhận dạng ("vi" mặc định, "auto" = tự phát hiện).
    #[serde(default = "default_asr_lang")]
    pub asr_lang: String,
    /// F3: karaoke theo từ (cần mốc từ; không có → phụ đề thường + ghi chú).
    #[serde(default)]
    pub karaoke: bool,
    /// F3: màu phần đã đọc / chưa đọc của karaoke ("#rrggbb").
    #[serde(default = "default_karaoke_read")]
    pub karaoke_read_color: String,
    #[serde(default = "default_karaoke_unread")]
    pub karaoke_unread_color: String,
}

fn default_asr_engine() -> String {
    "local".into()
}

fn default_asr_model() -> String {
    crate::asr::DEFAULT_MODEL_ID.into()
}

fn default_asr_lang() -> String {
    crate::asr::DEFAULT_LANGUAGE.into()
}

fn default_karaoke_read() -> String {
    "#ffd500".into()
}

fn default_karaoke_unread() -> String {
    "#ffffff".into()
}

impl Default for SubtitleOptions {
    fn default() -> Self {
        Self {
            enabled: false,
            auto: false,
            font_size: default_sub_size(),
            color: default_white(),
            font: FontChoice::Default,
            style: String::new(),
            position: TextPosition::Bottom,
            outline_color: default_neon(),
            asr_engine: default_asr_engine(),
            asr_model: default_asr_model(),
            asr_lang: default_asr_lang(),
            karaoke: false,
            karaoke_read_color: default_karaoke_read(),
            karaoke_unread_color: default_karaoke_unread(),
        }
    }
}

impl SubtitleOptions {
    pub fn active(&self) -> bool {
        self.enabled
    }

    pub fn kind(&self) -> SubtitleStyleKind {
        SubtitleStyleKind::parse(&self.style)
    }
}

/// Watermark tên kênh / logo. Tên kênh để trống (kind=text) = ẩn hoàn toàn.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WatermarkOptions {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub kind: WmKind,
    /// Tên kênh (chế độ text). Rỗng = không watermark text.
    #[serde(default)]
    pub channel_name: String,
    #[serde(default)]
    pub font: FontChoice,
    #[serde(default = "default_wm_size")]
    pub size_px: u32,
    #[serde(default = "default_white")]
    pub color: String,
    #[serde(default = "default_wm_border_w")]
    pub border_w: u32,
    #[serde(default = "default_black")]
    pub border_color: String,
    /// Bóng đổ (chế độ text).
    #[serde(default)]
    pub shadow: bool,
    /// Độ mờ 0–100 (100 = đục).
    #[serde(default = "default_wm_opacity")]
    pub opacity_pct: u32,
    /// Lề từ mép khung, px theo baseline 1080.
    #[serde(default = "default_wm_margin")]
    pub margin_px: u32,
    #[serde(default)]
    pub position: WmPosition,
    /// Logo chiếm % chiều rộng video (chế độ logo).
    #[serde(default = "default_wm_logo_scale")]
    pub logo_scale_pct: u32,
    /// Chế độ di chuyển: đổi góc mỗi N giây (chống crop logo).
    #[serde(default)]
    pub moving: bool,
    #[serde(default = "default_wm_move_every")]
    pub move_every_sec: u32,
}

impl Default for WatermarkOptions {
    fn default() -> Self {
        Self {
            enabled: false,
            kind: WmKind::Text,
            channel_name: String::new(),
            font: FontChoice::Default,
            size_px: default_wm_size(),
            color: default_white(),
            border_w: default_wm_border_w(),
            border_color: default_black(),
            shadow: false,
            opacity_pct: default_wm_opacity(),
            margin_px: default_wm_margin(),
            position: WmPosition::BottomRight,
            logo_scale_pct: default_wm_logo_scale(),
            moving: false,
            move_every_sec: default_wm_move_every(),
        }
    }
}

impl WatermarkOptions {
    /// Watermark text có render không? (bật + kind=text + tên kênh khác rỗng)
    pub fn active_text(&self) -> bool {
        self.enabled && self.kind == WmKind::Text && !self.channel_name.trim().is_empty()
    }

    /// Watermark logo có render không? (bật + kind=logo — file do multipart
    /// cung cấp, jobs kiểm tra tồn tại.)
    pub fn active_logo(&self) -> bool {
        self.enabled && self.kind == WmKind::Logo
    }
}

impl TextOverlayOptions {
    /// Có lớp chữ để render không (bật + có nội dung hoặc có cảnh)?
    pub fn active(&self) -> bool {
        self.enabled && (!self.content.trim().is_empty() || !self.scenes.is_empty())
    }
}

fn default_box_opacity() -> u32 {
    80
}
fn default_box_padding() -> u32 {
    16
}
fn default_text_size() -> u32 {
    42
}
fn default_wm_size() -> u32 {
    36
}
fn default_white() -> String {
    "#FFFFFF".into()
}
fn default_black() -> String {
    "#000000".into()
}
fn default_border_w() -> u32 {
    3
}
fn default_wm_border_w() -> u32 {
    2
}
fn default_wm_opacity() -> u32 {
    70
}
fn default_wm_margin() -> u32 {
    24
}
fn default_wm_logo_scale() -> u32 {
    18
}
fn default_wm_move_every() -> u32 {
    5
}
/// 52px @1080 ≈ cỡ phụ đề YouTube — px thật của khung (bản 0.3 ghi "28" nhưng
/// libass phóng lên 105–187px tuỳ tỉ lệ khung).
fn default_sub_size() -> u32 {
    52
}
fn default_neon() -> String {
    "#39FF14".into()
}
fn default_anim_duration() -> f64 {
    0.6
}
