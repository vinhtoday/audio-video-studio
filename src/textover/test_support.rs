//! Helper dùng chung của các module test của `textover/` (nguyên văn từ
//! module `tests` của `textover.rs`).


use super::*;

use std::path::{Path, PathBuf};

use crate::presets::SafeZone;

pub(super) fn frame_tiktok() -> FrameCtx {
    FrameCtx::new(1080, 1920, Some(SafeZone { top: 140, bottom: 440, left: 40, right: 180 }))
}

pub(super) fn frame_720p() -> FrameCtx {
    FrameCtx::new(1280, 720, None)
}

pub(super) fn clean_path() -> PathBuf {
    PathBuf::from("/job/text_a1b2.txt")
}

/// Font không có file (chỉ family) để chuỗi filter ổn định trên mọi máy.
pub(super) fn test_font() -> ResolvedFont {
    ResolvedFont { family: Some("DejaVu Sans".into()), ..Default::default() }
}

pub(super) fn text_opts(content: &str) -> TextOverlayOptions {
    TextOverlayOptions { enabled: true, content: content.into(), ..Default::default() }
}

pub(super) fn build(t: &TextOverlayOptions, frame: &FrameCtx, layout: &TextLayout) -> String {
    let font = test_font();
    let items = text_items(t, &font, frame);
    assert!(!items.is_empty(), "phải có ít nhất 1 lớp chữ");
    build_text_filter(&items[0], t, &clean_path(), &font, frame, layout).unwrap()
}

pub(super) fn find_font(name: &str) -> Option<PathBuf> {
    fn rec(dir: &Path, name: &str, depth: u8) -> Option<PathBuf> {
        if depth == 0 {
            return None;
        }
        for e in std::fs::read_dir(dir).ok()?.flatten() {
            let p = e.path();
            if p.is_dir() {
                if let Some(hit) = rec(&p, name, depth - 1) {
                    return Some(hit);
                }
            } else if p.file_name().map(|f| f == name).unwrap_or(false) {
                return Some(p);
            }
        }
        None
    }
    ["/usr/share/fonts", "/usr/local/share/fonts"].iter().find_map(|r| rec(Path::new(r), name, 4))
}
