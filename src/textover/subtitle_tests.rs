//! Test phụ đề: filter ASS + fontsdir và các kiểu style
//! (nguyên văn từ module `tests` của `textover.rs`).


use super::*;

use std::path::{Path};

use crate::subtitle::{SubtitleStyleKind};

// ==== subtitles ========================================================

#[test]
fn subtitle_filter_ass_va_fontsdir() {
    assert_eq!(build_subtitle_filter(Path::new("/job/sub.ass"), None), "subtitles=filename='/job/sub.ass'");
    assert_eq!(
        build_subtitle_filter(Path::new("/job/sub.ass"), Some(Path::new("/job/fonts"))),
        "subtitles=filename='/job/sub.ass':fontsdir='/job/fonts'"
    );
    assert_eq!(
        build_subtitle_filter(Path::new(r"C:\job\sub.ass"), Some(Path::new(r"C:\job\fonts"))),
        "subtitles=filename='C\\:/job/sub.ass':fontsdir='C\\:/job/fonts'"
    );
}

#[test]
fn subtitle_style_px_that_cua_khung() {
    let s = SubtitleOptions { enabled: true, ..Default::default() };
    let st = subtitle_style(&s, &test_font(), &frame_tiktok(), Reserves::default());
    assert_eq!((st.fontsize, st.alignment, st.margin_v), (52, 2, 440)); // né safe-zone 440
    assert_eq!((st.margin_l, st.margin_r), (54, 180));
    assert_eq!((st.play_res_x, st.play_res_y), (1080, 1920));
    assert_eq!(st.fontname, "DejaVu Sans");
    assert_eq!(st.outline_color, "&H00000000");
    assert_eq!(st.kind, SubtitleStyleKind::Classic);

    // 16:9 không có safe-zone: lề 6% chiều cao; cỡ chữ co theo hệ số khung.
    let st = subtitle_style(&s, &test_font(), &frame_720p(), Reserves::default());
    assert_eq!((st.fontsize, st.margin_v, st.margin_l), (35, 43, 64));

    // Né visualizer ở đáy (386px) khi preset không có safe-zone.
    let st = subtitle_style(&s, &test_font(), &frame_720p(), Reserves { top: 0.0, bottom: 300.0 });
    assert_eq!(st.margin_v, 300);

    let top = SubtitleOptions { enabled: true, position: TextPosition::Top, ..Default::default() };
    assert_eq!(subtitle_style(&top, &test_font(), &frame_tiktok(), Reserves::default()).alignment, 8);
    assert_eq!(subtitle_style(&top, &test_font(), &frame_tiktok(), Reserves { top: 900.0, bottom: 0.0 }).margin_v, 900);
    let mid = SubtitleOptions { enabled: true, position: TextPosition::Middle, ..Default::default() };
    let st = subtitle_style(&mid, &test_font(), &frame_tiktok(), Reserves::default());
    assert_eq!((st.alignment, st.margin_v), (5, 0));
}

#[test]
fn subtitle_style_cac_kieu() {
    let neon = SubtitleOptions { enabled: true, style: "neon".into(), color: "#FFFF00".into(), ..Default::default() };
    let st = subtitle_style(&neon, &test_font(), &frame_tiktok(), Reserves::default());
    assert_eq!(st.kind, SubtitleStyleKind::Neon);
    assert_eq!(st.outline_color, "&H0014FF39"); // #39FF14 theo BGR
    assert_eq!(st.primary, "&H0000FFFF");

    let boxed = SubtitleOptions { enabled: true, style: "box".into(), ..Default::default() };
    let st = subtitle_style(&boxed, &test_font(), &frame_tiktok(), Reserves::default());
    assert_eq!(st.kind, SubtitleStyleKind::Box);
    assert_eq!(st.outline(), 7); // 52 * 0.14 — viền dày làm nền cho chữ
    assert_eq!(st.outline_color, "&H40000000"); // nền đen mờ
    assert_eq!(boxed.kind(), SubtitleStyleKind::Box);
    assert_eq!(SubtitleOptions::default().kind(), SubtitleStyleKind::Classic);
}
