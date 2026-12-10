//! Test escape đường dẫn cho FFmpeg (nguyên văn từ module `tests` của
//! `textover.rs`).


use super::*;

use std::path::{Path};

// ==== Q1: escape đường dẫn Windows trong filtergraph =====================

#[test]
fn escape_windows_drive_path() {
    // C:\job\overlay_text.txt → C\:/job/overlay_text.txt
    assert_eq!(escape_filter_path(Path::new(r"C:\job\overlay_text.txt")), "C\\:/job/overlay_text.txt");
}

#[test]
fn escape_unix_path_khong_doi() {
    assert_eq!(escape_filter_path(Path::new("/tmp/rvm/jobs/x/overlay_text.txt")), "/tmp/rvm/jobs/x/overlay_text.txt");
}

#[test]
fn escape_windows_unc_khong_co_colon() {
    // UNC \\server\share\f.txt → //server/share/f.txt (không có `:` để escape)
    assert_eq!(escape_filter_path(Path::new(r"\\server\share\f.txt")), "//server/share/f.txt");
}

#[test]
fn escape_quote_trong_ten_file() {
    assert_eq!(escape_filter_path(Path::new("/tmp/it's.txt")), "/tmp/it\\'s.txt");
}

#[test]
fn drawtext_textfile_windows_path_duoc_escape() {
    let t = TextOverlayOptions { enabled: true, content: "test".into(), ..Default::default() };
    let font = ResolvedFont::default_font();
    let frame = FrameCtx::new(1080, 1920, None);
    let items = text_items(&t, &font, &frame);
    let f = build_text_filter(&items[0], &t, Path::new(r"C:\job\overlay_text.txt"), &font, &frame, &TextLayout::default())
        .unwrap();
    assert!(f.contains("textfile='C\\:/job/overlay_text.txt'"), "{f}");
}
