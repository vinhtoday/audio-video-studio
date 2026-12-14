//! Chọn font (`FontChoice` → `ResolvedFont`: file + family + metric) và
//! đổi màu hex sang màu drawtext / ASS (nguyên văn từ `textover.rs`).


use std::collections::HashMap;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::fontconfig;
use crate::fontinfo::FontMetrics;

use super::escape_filter_path;

// ---------------------------------------------------------------------------
// Font
// ---------------------------------------------------------------------------

/// Font cho chữ/watermark/phụ đề: mặc định, font hệ thống (family) hoặc font
/// người dùng upload (id file trong job dir).
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FontChoice {
    #[default]
    Default,
    System {
        family: String,
    },
    Upload {
        id: String,
    },
}

/// Font đã phân giải — thứ duy nhất các builder cần.
#[derive(Debug, Clone, Default)]
pub struct ResolvedFont {
    /// File font đưa thẳng vào drawtext bằng `fontfile` (chính xác tuyệt đối).
    pub file: Option<PathBuf>,
    /// Tên family cho ASS (libass chỉ tra font theo tên + `fontsdir`).
    pub family: Option<String>,
    /// Thư mục để libass nạp font upload (`fontsdir`).
    pub fonts_dir: Option<PathBuf>,
    /// Metric để chọn ký tự giãn chữ (xem `fontinfo`).
    pub metrics: Option<FontMetrics>,
}

impl FontChoice {
    /// Phân giải font với danh sách file upload `id → đường dẫn`.
    ///
    /// Đây là bước DUY NHẤT chạm đĩa (đọc metric/namedata của font); mọi
    /// builder sau đó thuần. Font upload không tồn tại → rơi về font mặc định.
    pub fn resolve(&self, uploads: &HashMap<String, PathBuf>) -> ResolvedFont {
        match self {
            Self::Default => ResolvedFont::default_font(),
            Self::System { family } => {
                let clean: String = family
                    .chars()
                    .filter(|c| *c != '\'' && !c.is_control())
                    .collect::<String>()
                    .trim()
                    .to_string();
                if clean.is_empty() {
                    return ResolvedFont::default_font();
                }
                let file = fontconfig::system_font_file(&clean);
                ResolvedFont {
                    metrics: file.as_deref().and_then(crate::fontinfo::from_file),
                    file,
                    family: Some(clean),
                    fonts_dir: None,
                }
            }
            Self::Upload { id } => match uploads.get(id).filter(|p| p.is_file()) {
                Some(path) => ResolvedFont {
                    metrics: crate::fontinfo::from_file(path),
                    file: Some(path.clone()),
                    family: fontconfig::font_family_name(path).or_else(|| Some("Arial".into())),
                    fonts_dir: path.parent().map(Path::to_path_buf),
                },
                None => ResolvedFont::default_font(),
            },
        }
    }
}

impl ResolvedFont {
    /// Font mặc định của nền tảng — tính một lần rồi cache cho cả tiến trình.
    pub fn default_font() -> Self {
        static CACHE: OnceLock<ResolvedFont> = OnceLock::new();
        CACHE
            .get_or_init(|| {
                let file = fontconfig::default_font_path();
                let family = file.as_deref().and_then(fontconfig::font_family_name);
                let metrics = file.as_deref().and_then(crate::fontinfo::from_file);
                Self { file, family, metrics, fonts_dir: None }
            })
            .clone()
    }

    /// Tuỳ chọn font cho drawtext: ưu tiên `fontfile=` (FreeType nạp thẳng,
    /// không phụ thuộc fontconfig), không có file thì `font=<family>`.
    pub fn drawtext_options(&self) -> String {
        if let Some(f) = &self.file {
            return format!(":fontfile='{}'", escape_filter_path(f));
        }
        match &self.family {
            Some(fam) if !fam.is_empty() => format!(":font='{fam}'"),
            _ => String::new(),
        }
    }

    /// Tên font ghi vào `Style:` của ASS.
    pub fn ass_fontname(&self) -> String {
        self.family.clone().unwrap_or_else(|| "Arial".into())
    }
}

// ---------------------------------------------------------------------------
// Màu
// ---------------------------------------------------------------------------

/// "#RRGGBB" → (R, G, B). None nếu không đúng dạng.
pub fn parse_hex_color(s: &str) -> Option<(u8, u8, u8)> {
    let hex = s.trim().strip_prefix('#')?;
    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some((r, g, b))
}

/// Màu + alpha cho `fontcolor`/`bordercolor` của drawtext.
/// Hex "#RRGGBB" → "0xRRGGBB"; giá trị khác rơi về TRẮNG — không bao giờ
/// đưa chuỗi gốc vào filtergraph (kể cả template cũ chưa qua validate:
/// `red,drawtext=…` có thể chấm dứt filter này và chèn filter mới).
pub fn drawtext_color(color: &str, alpha: f64) -> String {
    let base = match parse_hex_color(color) {
        Some((r, g, b)) => format!("0x{r:02X}{g:02X}{b:02X}"),
        None => "0xFFFFFF".to_string(),
    };
    if (alpha - 1.0).abs() < f64::EPSILON {
        base
    } else {
        format!("{base}@{alpha:.3}")
    }
}

/// Màu cho ASS `PrimaryColour`: "#RRGGBB" → "&H00BBGGRR&".
/// Kịch bản cảnh chữ: backend sẵn sàng, chưa có nút UI — dành cho bản sau.
#[allow(dead_code)]
pub fn ass_color(color: &str) -> String {
    match parse_hex_color(color) {
        Some((r, g, b)) => format!("&H00{b:02X}{g:02X}{r:02X}&"),
        None => "&H00FFFFFF&".to_string(),
    }
}
