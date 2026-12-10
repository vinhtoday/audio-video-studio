//! Phụ đề (ASS do app sinh — xem module `subtitle`): `build_subtitle_filter`
//! và `subtitle_style` (nguyên văn từ `textover.rs`).


use std::path::{Path};

use crate::subtitle::{self, AssStyle, SubtitleStyleKind};

use super::{FrameCtx, Reserves, ResolvedFont, SubtitleOptions, TextPosition, escape_filter_path};

// ---------------------------------------------------------------------------
// Phụ đề (ASS do app sinh — xem module `subtitle`)
// ---------------------------------------------------------------------------

/// Filter burn-in file ASS. `fonts_dir` = thư mục chứa font upload để libass
/// nạp được (libass chỉ tra font theo TÊN, không nhận `fontfile`).
pub fn build_subtitle_filter(ass_path: &Path, fonts_dir: Option<&Path>) -> String {
    let mut f = format!("subtitles=filename='{}'", escape_filter_path(ass_path));
    if let Some(d) = fonts_dir {
        f.push_str(&format!(":fontsdir='{}'", escape_filter_path(d)));
    }
    f
}

/// Style ASS cho phụ đề: cỡ chữ = px thật của khung (PlayRes = khung), lề né
/// vùng an toàn + vùng bị chiếm (visualizer, thanh tiến độ).
pub fn subtitle_style(
    s: &SubtitleOptions,
    font: &ResolvedFont,
    frame: &FrameCtx,
    reserve: Reserves,
) -> AssStyle {
    let (top, bottom, left, right) = frame.insets();
    let (w, h) = (frame.width as f64, frame.height as f64);
    let kind = s.kind();
    let outline_color = match kind {
        SubtitleStyleKind::Neon => subtitle::ass_style_color(&s.outline_color),
        // BorderStyle 3 lấy màu nền từ OutlineColour (alpha 0x40 = mờ 25%).
        SubtitleStyleKind::Box => "&H40000000".into(),
        _ => "&H00000000".into(),
    };
    let (alignment, margin_v) = match s.position {
        TextPosition::Bottom => (2u8, (h * 0.06).max(bottom).max(reserve.bottom)),
        TextPosition::Top => (8u8, (h * 0.06).max(top).max(reserve.top)),
        TextPosition::Middle => (5u8, 0.0),
    };
    AssStyle {
        fontname: font.ass_fontname(),
        fontsize: (s.font_size as f64 * frame.scale_factor()).round().max(8.0) as u32,
        primary: subtitle::ass_style_color(&s.color),
        // Karaoke dùng SecondaryColour làm màu phần CHƯA đọc; mặc định đen
        // như mọi bản render trước.
        secondary: "&H000000FF".into(),
        outline_color,
        bold: true,
        alignment,
        margin_l: (w * 0.05).max(left).round() as u32,
        margin_r: (w * 0.05).max(right).round() as u32,
        margin_v: margin_v.round() as u32,
        kind,
        play_res_x: frame.width,
        play_res_y: frame.height,
    }
}
