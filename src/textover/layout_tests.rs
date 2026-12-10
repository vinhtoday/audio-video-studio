//! Test bố cục chữ: hệ số khung, inset theo safe-zone, giãn chữ và
//! xuống dòng (nguyên văn từ module `tests` của `textover.rs`).


use super::*;

use crate::fontinfo::FontMetrics;
use crate::presets::SafeZone;

// ==== FrameCtx =========================================================

#[test]
fn scale_factor_by_min_edge() {
    assert_eq!(frame_tiktok().scale_factor(), 1.0);
    assert!((frame_720p().scale_factor() - 720.0 / 1080.0).abs() < 1e-9);
    assert!((FrameCtx::new(720, 720, None).scale_factor() - 720.0 / 1080.0).abs() < 1e-9);
}

#[test]
fn insets_theo_safe_zone_va_co_the_tat() {
    let (t, b, l, r) = frame_tiktok().insets();
    assert_eq!((t, b, l, r), (140.0, 440.0, 40.0, 180.0));
    assert_eq!(frame_720p().insets(), (0.0, 0.0, 0.0, 0.0));
    let mut off = frame_tiktok();
    off.respect_safe_zone = false;
    assert_eq!(off.insets(), (0.0, 0.0, 0.0, 0.0));
    // Safe-zone tính theo px của preset, nhân hệ số khung nhỏ hơn.
    let small = FrameCtx::new(540, 960, Some(SafeZone { top: 140, bottom: 440, left: 40, right: 180 }));
    let (t, b, _, _) = small.insets();
    assert!((t - 70.0).abs() < 1e-9 && (b - 220.0).abs() < 1e-9, "{t} {b}");
}

#[test]
fn style_text_hoa_va_gian_chu_theo_metric_font() {
    let dejavu = FontMetrics { units_per_em: 2048, hair_space: Some(0.1), thin_space: Some(0.2), space: Some(0.318) };
    assert_eq!(style_text("Đài phát thanh", true, 0.0, 42.0, Some(&dejavu)), "ĐÀI PHÁT THANH");
    // 72px: hair = 7.2px. Giãn 7.2 → 1 hair giữa các ký tự, không sau ký tự cuối.
    assert_eq!(style_text("AB CD", false, 7.2, 72.0, Some(&dejavu)), "A\u{200A}B\u{200A} C\u{200A}D");
    // Giãn 30 → 4 hair; nhiều dòng: không chèn quanh xuống dòng.
    assert_eq!(style_text("AB\nCD", false, 30.0, 72.0, Some(&dejavu)), "A\u{200A}\u{200A}\u{200A}\u{200A}B\nC\u{200A}\u{200A}\u{200A}\u{200A}D");
    // Dấu kết hợp dính vào chữ trước, không bị chen khoảng cách.
    assert_eq!(style_text("a\u{301}b", false, 7.2, 72.0, Some(&dejavu)), "a\u{301}\u{200A}b");
    // Không biết metric / font không có hair space → KHÔNG giãn (không vẽ ô vuông).
    assert_eq!(style_text("AB CD", false, 7.2, 72.0, None), "AB CD");
    let no_hair = FontMetrics { units_per_em: 1000, hair_space: None, thin_space: None, space: Some(0.256) };
    assert_eq!(style_text("AB CD", false, 7.2, 72.0, Some(&no_hair)), "AB CD");
    // Font chỉ có thin space: 30px @72 → 0.2em*72 = 14.4 → 2 thin space.
    let thin = FontMetrics { units_per_em: 1000, hair_space: None, thin_space: Some(0.2), space: Some(0.25) };
    assert_eq!(style_text("AB", false, 30.0, 72.0, Some(&thin)), "A\u{2009}\u{2009}B");
}

#[test]
fn wrap_text_xuong_dong_tai_khoang_trang_giu_xuong_dong_cu() {
    let f = build(&text_opts("Dòng một\nDòng hai"), &frame_720p(), &TextLayout::default());
    assert!(f.contains("textfile="), "{f}");
    // text_items trả nội dung đã xuống dòng: đoạn ngắn giữ nguyên.
    let font = test_font();
    let items = text_items(&text_opts("Dòng một\nDòng hai"), &font, &frame_720p());
    assert_eq!(items[0].content, "Dòng một\nDòng hai");

    // Đoạn dài: mỗi dòng sau khi ngắt phải vừa bề rộng khả dụng.
    let long = "và đây là một câu rất dài để buộc phải tự xuống dòng khi vượt quá bề rộng của khung video ";
    let items = text_items(&text_opts(format!("{long}{long}{long}").trim()), &font, &frame_720p());
    let lines: Vec<&str> = items[0].content.lines().collect();
    assert!(lines.len() >= 2, "{lines:?}");
    let usable = 1280.0 - 1280.0 * 0.08;
    for l in &lines {
        assert!(width_em(l) * 28.0 <= usable + 0.5, "dòng quá rộng: {l:?}");
    }
    // Không mất chữ.
    assert_eq!(items[0].content.replace('\n', " "), format!("{long}{long}{long}").trim());

    // Từ đơn lẻ dài hơn cả dòng vẫn giữ nguyên (không cắt giữa từ).
    let word = "a".repeat(120);
    assert_eq!(wrap_text(&word, 100.0, 28.0, false), word);
}
