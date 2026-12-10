//! Bố cục chữ: ngữ cảnh khung + safe-zone (`FrameCtx`, `Reserves`),
//! toạ độ thời gian của layout (`TextLayout`), giãn chữ và xuống dòng
//! (nguyên văn từ `textover.rs`).


use std::borrow::Cow;

use crate::fontinfo::FontMetrics;
use crate::presets::SafeZone;
use crate::subtitle;

use super::TextOverlayOptions;

// ---------------------------------------------------------------------------
// Ngữ cảnh khung + safe-zone
// ---------------------------------------------------------------------------

/// Kích thước khung đích + safe-zone của preset.
#[derive(Debug, Clone, Copy)]
pub struct FrameCtx {
    pub width: u32,
    pub height: u32,
    pub safe: Option<SafeZone>,
    pub fps: u32,
    /// `false` = bỏ qua safe-zone (người dùng tự chịu trách nhiệm với nền
    /// tảng che chữ).
    pub respect_safe_zone: bool,
}

impl FrameCtx {
    pub fn new(width: u32, height: u32, safe: Option<SafeZone>) -> Self {
        Self { width, height, safe, fps: 30, respect_safe_zone: true }
    }

    /// Hệ số co giãn kích thước chữ/lề: min(W,H)/1080.
    pub fn scale_factor(&self) -> f64 {
        self.width.min(self.height) as f64 / 1080.0
    }

    /// Vùng an toàn cần né ở từng cạnh (top, bottom, left, right) — px của
    /// khung. Zero khi preset không có safe-zone hoặc người dùng tắt.
    pub fn insets(&self) -> (f64, f64, f64, f64) {
        let s = self.safe.unwrap_or(SafeZone { top: 0, bottom: 0, left: 0, right: 0 });
        if !self.respect_safe_zone {
            return (0.0, 0.0, 0.0, 0.0);
        }
        let k = self.scale_factor();
        (s.top as f64 * k, s.bottom as f64 * k, s.left as f64 * k, s.right as f64 * k)
    }

    /// Lề hiệu dụng từng cạnh cho watermark: margin người dùng + vùng an toàn
    /// và vùng bị chiếm (visualizer/thanh tiến độ), để watermark không bị
    /// nền tảng che và không đè lên visualizer. Trả (top, bottom, left, right).
    pub(super) fn wm_edges(&self, margin_px: u32, reserve: Reserves) -> (f64, f64, f64, f64) {
        let (top, bottom, left, right) = self.insets();
        let m = margin_px as f64 * self.scale_factor();
        (top + m + reserve.top, bottom + m + reserve.bottom, left + m, right + m)
    }
}

/// Vùng đã bị chiếm (visualizer, thanh tiến độ…) mà chữ/watermark phải né.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Reserves {
    pub top: f64,
    pub bottom: f64,
}

/// Ngữ cảnh thời gian của phần video đang render.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TextLayout {
    /// Dời thời gian: `t` của phần video → timeline của audio gốc (chia phần).
    pub offset: f64,
    /// Thời lượng phần video — để làm mờ dần chữ chính ở cuối (None = không).
    pub duration: Option<f64>,
    /// Vùng bị chiếm (phụ đề, visualizer) tính từ mép trên/dưới.
    pub reserve: Reserves,
}

impl TextLayout {
    /// Biến thời gian trong biểu thức: `t` hoặc `(t+offset)`.
    pub(super) fn t_expr(&self) -> String {
        if self.offset.abs() < 1e-6 {
            "t".into()
        } else {
            format!("(t+{:.3})", self.offset)
        }
    }
}

// ---------------------------------------------------------------------------
// Nội dung chữ: giãn chữ, xuống dòng, kịch bản nhiều cảnh
// ---------------------------------------------------------------------------

/// Ký tự "dính" vào ký tự trước (dấu kết hợp, ZWJ, variation selector) —
/// không được chèn khoảng cách ngay trước hay ngay sau nó.
pub fn is_combining(c: char) -> bool {
    matches!(c as u32, 0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x20D0..=0x20FF | 0xFE00..=0xFE0F | 0x200D)
}

/// Chèn `reps` ký tự `spacer` giữa các cặp ký tự liền nhau. Bỏ qua: sau ký tự
/// cuối cùng, hai bên khoảng trắng/xuống dòng, hai bên dấu kết hợp.
fn space_out(s: &str, spacer: char, reps: usize) -> String {
    let gap: String = std::iter::repeat(spacer).take(reps).collect();
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len() + chars.len() * reps * 4);
    for (i, &c) in chars.iter().enumerate() {
        out.push(c);
        // ZWJ / variation selector dính vào ký tự SAU (emoji ghép) — không được
        // chèn gì sau chúng nếu không emoji bị tách rời.
        let joins_next = |c: char| matches!(c as u32, 0x200D | 0xFE00..=0xFE0F);
        if c == '\n' || c == '\r' || joins_next(c) || (c.is_whitespace() && !is_combining(c)) {
            continue;
        }
        match chars.get(i + 1) {
            // Có khoảng giãn TRƯỚC khoảng trắng (các từ cách nhau rộng hơn,
            // giống letter-spacing của CSS) nhưng KHÔNG sau nó — để khi xuống
            // dòng, đầu dòng không bị thụt vào một ký tự khoảng cách. Dấu
            // kết hợp thì dính vào chữ TRƯỚC, nên khoảng giãn nằm sau cả cụm.
            Some(&n) if !is_combining(n) && n != '\n' && n != '\r' => out.push_str(&gap),
            _ => {}
        }
    }
    out
}

/// VIẾT HOA + giãn chữ. `spacing_px` = khoảng cách thật giữa hai ký tự với cỡ
/// `font_px`; chỉ chèn khi font CÓ ký tự khoảng cách hẹp đủ (xem
/// `FontMetrics::spacer`) — font thiếu glyph sẽ không bị vẽ ô vuông.
pub fn style_text(
    content: &str,
    uppercase: bool,
    spacing_px: f64,
    font_px: f64,
    metrics: Option<&FontMetrics>,
) -> String {
    let text: Cow<str> = if uppercase { Cow::Owned(content.to_uppercase()) } else { Cow::Borrowed(content) };
    let (spacer, reps) = match metrics {
        Some(m) if spacing_px > 0.0 => m.spacer(spacing_px, font_px),
        _ => (None, 0),
    };
    match spacer {
        Some(ch) if reps > 0 => space_out(&text, ch, reps),
        _ => text.into_owned(),
    }
}

/// Bề rộng ước lượng theo em (bảng `char_width_em` của module subtitle).
pub(super) fn width_em(s: &str) -> f64 {
    s.chars().map(subtitle::char_width_em).sum()
}

/// Tự xuống dòng các đoạn dài hơn `max_width_px` tại khoảng trắng. Xuống
/// dòng do người dùng gõ (`\n`) được giữ nguyên.
pub fn wrap_text(text: &str, max_width_px: f64, font_px: f64, uppercase: bool) -> String {
    // Chữ hoa rộng hơn trung bình → cộng thêm 15% để không ước lượng thiếu.
    let factor = if uppercase { 1.15 } else { 1.0 };
    let mut out = String::new();
    for (i, para) in text.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let fits = |s: &str| width_em(s) * font_px * factor <= max_width_px;
        if fits(para) || !para.contains(' ') {
            out.push_str(para);
            continue;
        }
        let mut line = String::new();
        for word in para.split(' ') {
            let candidate = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if line.is_empty() || fits(&candidate) {
                line = candidate;
            } else {
                out.push_str(&line);
                out.push('\n');
                line = word.to_string();
            }
        }
        out.push_str(&line);
    }
    out
}

/// Bề rộng khả dụng cho một dòng chữ: khung trừ vùng an toàn hai bên, trừ lề
/// 4% mỗi cạnh, trừ đệm nền chữ (nếu có nền).
pub(super) fn usable_text_width(t: &TextOverlayOptions, frame: &FrameCtx) -> f64 {
    let (_, _, left, right) = frame.insets();
    let w = frame.width as f64;
    let mut usable = w - left - right - w * 0.08;
    if t.box_color.as_deref().is_some_and(|c| !c.is_empty()) {
        usable -= 2.0 * t.box_padding as f64 * frame.scale_factor();
    }
    usable.max(w * 0.3)
}
