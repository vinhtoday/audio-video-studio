//! Test route xem trước: chọn preset/kích thước và mã hoá thời điểm bắt đầu
//! (nguyên văn từ `routes.rs`).


use super::*;

use crate::jobs::{JobOptions};
use crate::presets::{Registry};

fn registry() -> Registry {
    Registry::load(None)
}

fn opts(presets: &[&str]) -> JobOptions {
    // `PresetChoice` là object `{id, custom_width, custom_height}` trong JSON.
    let ids: Vec<String> = presets.iter().map(|s| format!("{{\"id\":\"{}\"}}", s)).collect();
    serde_json::from_str(&format!("{{\"presets\":[{}]}}", ids.join(","))).unwrap()
}

#[test]
fn start_sec_rong_la_khong_va_tu_choi_gia_tri_la() {
    assert_eq!(parse_start_sec("").unwrap(), 0.0);
    assert_eq!(parse_start_sec("  ").unwrap(), 0.0);
    assert!((parse_start_sec(" 45.5 ").unwrap() - 45.5).abs() < 1e-9);
    assert_eq!(parse_start_sec("120").unwrap(), 120.0);
    assert_eq!(parse_start_sec("0").unwrap(), 0.0);
    for bad in ["abc", "-3", "inf", "NaN", "1e999"] {
        assert!(parse_start_sec(bad).is_err(), "{bad} phải bị từ chối");
    }
}

/// Bỏ trống → preset video đầu tiên; ghi rõ thì lấy đúng; "Tách âm thanh" → 400.
#[test]
fn preview_target_chon_preset_video() {
    let reg = registry();
    let o = opts(&["audio_only", "tiktok_9x16"]);
    let t = preview_target(&reg, &o, None).unwrap();
    assert_eq!(t.preset_id, "tiktok_9x16");
    assert!(t.width.is_some() && t.height.is_some());
    assert_eq!(preview_target(&reg, &o, Some(" tiktok_9x16 ")).unwrap().preset_id, "tiktok_9x16");
    // Ghi rõ "Tách âm thanh" → không có video để xem thử.
    let err = preview_target(&reg, &o, Some("audio_only")).unwrap_err().to_string();
    assert!(err.contains("không có video để xem thử"), "{err}");
    // Id không có trong danh sách xuất → 400.
    let err = preview_target(&reg, &o, Some("khong_co")).unwrap_err().to_string();
    assert!(err.contains("không có trong danh sách xuất"), "{err}");
    // Chỉ chọn "Tách âm thanh" → không xem thử được.
    assert!(preview_target(&reg, &opts(&["audio_only"]), None).is_err());
    assert!(preview_target(&reg, &opts(&[]), None).is_err());
}

/// Custom size: resolve target đúng theo kích thước người dùng nhập.
#[test]
fn preview_target_custom_size() {
    let reg = registry();
    let o: JobOptions = serde_json::from_str(
        r#"{"presets":[{"id":"custom","custom_width":1234,"custom_height":5678}]}"#,
    )
    .unwrap();
    let t = preview_target(&reg, &o, None).unwrap();
    assert_eq!((t.preset_id.as_str(), t.width, t.height), ("custom_1234x5678", Some(1234), Some(5678)));
}
