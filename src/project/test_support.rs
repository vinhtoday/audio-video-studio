//! Helper dùng chung của các module test của `project/` (nguyên văn từ
//! module `tests` của `project.rs`).


use std::path::{Path, PathBuf};

pub(super) fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("rvm_project_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

pub(super) fn touch(p: &Path) {
    std::fs::write(p, b"x").unwrap();
}

pub(super) const PRESETS: &str = r#"[{"id":"tiktok_9x16"},{"id":"custom","custom_width":1080,"custom_height":1080}]"#;

pub(super) fn default_options() -> String {
    format!("{{\"presets\": {PRESETS}}}")
}

pub(super) fn doc(inputs: &str, options: &str) -> String {
    format!(
        "{{\"version\":1,\"name\":\"Kênh Radio Đêm\",\
             \"created_at\":\"2026-12-01T00:00:00Z\",\"updated_at\":\"2026-12-05T00:00:00Z\",\
             \"inputs\":{inputs},\"options\":{options}}}"
    )
}

/// Thư mục dự án mẫu có đủ mọi loại file trong `media/`.
pub(super) fn sample_dir(tag: &str) -> PathBuf {
    let root = tmp(tag);
    let media = root.join("media");
    std::fs::create_dir_all(&media).unwrap();
    for f in ["video_000.mp4", "video_001.mp4", "audio_000.mp3", "bgm.mp3", "sub.srt", "logo.png", "Roboto.ttf"] {
        touch(&media.join(f));
    }
    root
}

pub(super) fn sample_inputs() -> String {
    r#"{"videos":[{"path":"media/video_000.mp4","label":"Quảng cáo.mp4"},{"path":"media/video_001.mp4"}],
           "audios":[{"path":"media/audio_000.mp3","label":"Tập 1.mp3"}],
           "bgm":{"path":"media/bgm.mp3"},"subtitle":{"path":"media/sub.srt"},
           "logo":{"path":"media/logo.png"},"font":{"path":"media/Roboto.ttf"}}"#
        .replace('\n', "")
}
