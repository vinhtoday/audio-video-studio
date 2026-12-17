//! Test khung (cover/pad/blur), chuẩn hoá clip (kể cả video xoay),
//! concat/xfade, đơn vị lặp có crossfade (nguyên văn từ `ffmpeg.rs`).


use super::*;

use std::path::{Path, PathBuf};

// ==== build_filter_complex: preset × chế độ khớp khung =================

/// Nguồn cùng tỷ lệ khung: cover scale đúng WxH.
#[test]
fn fit_cover_scales_to_exact_target() {
    let f = build_filter_complex("[0:v]", "[v]", 1080, 1920, FitMode::Cover);
    assert!(f.starts_with("[0:v]scale="), "{f}");
    assert!(f.contains("force_original_aspect_ratio=increase"), "{f}");
    assert!(f.contains("crop=1080:1920[v]"), "{f}");
    assert!(f.contains("force_divisible_by=2"), "{f}");
    assert!(!f.contains("pad="), "{f}");
    assert!(!f.contains("boxblur"), "{f}");
}

#[test]
fn fit_pad_pads_with_black_bars() {
    let f = build_filter_complex("[0:v]", "[v]", 1080, 1350, FitMode::Pad);
    assert!(f.contains("force_original_aspect_ratio=decrease"), "{f}");
    assert!(f.contains("pad=1080:1350:(ow-iw)/2:(oh-ih)/2:color=black[v]"), "{f}");
    assert!(!f.contains("crop="), "{f}");
    assert!(!f.contains("boxblur"), "{f}");
}

#[test]
fn fit_blur_splits_background_and_foreground() {
    let f = build_filter_complex("[0:v]", "[v]", 1080, 1080, FitMode::Blur);
    assert!(f.contains("[0:v]split[va][vb]"), "{f}");
    // Nền: cover + blur + hạ sáng.
    assert!(f.contains("[va]scale="), "{f}");
    assert!(f.contains("force_original_aspect_ratio=increase"), "{f}");
    assert!(f.contains("boxblur"), "{f}");
    assert!(f.contains("eq=brightness=-0.15"), "{f}");
    // Ảnh chính: fit trong khung.
    assert!(f.contains("[vb]scale="), "{f}");
    assert!(f.contains("force_original_aspect_ratio=decrease"), "{f}");
    // Ghép lại đúng nhãn out.
    assert!(f.ends_with("[vbg][vfg]overlay=(W-w)/2:(H-h)/2[v]"), "{f}");
}

/// Mỗi preset cố định kích thước × mỗi fit: filter luôn chốt đúng W×H.
#[test]
fn every_preset_x_fit_mentions_target_size() {
    // (tên, W, H) theo bảng yêu cầu giai đoạn 2.
    let targets = [
        ("tiktok_9x16", 1080u32, 1920u32),
        ("fb_feed_4x5", 1080, 1350),
        ("fb_yt_16x9", 1920, 1080),
        ("ig_feed_1x1", 1080, 1080),
        ("threads_4x5", 1080, 1350),
        ("x_16x9", 1280, 720),
    ];
    for (name, w, h) in targets {
        for fit in [FitMode::Cover, FitMode::Pad, FitMode::Blur] {
            let f = build_filter_complex("[0:v]", "[v]", w, h, fit);
            assert!(
                f.contains(&format!("crop={w}:{h}")) || f.contains(&format!("pad={w}:{h}")),
                "{name} x {:?} thiếu đích {w}x{h}: {f}",
                fit
            );
        }
    }
}

/// Kích thước tuỳ chỉnh: W/H vào đã được presets.rs làm chẵn; filter dùng
/// đúng giá trị nhận vào.
#[test]
fn fit_custom_size_uses_given_dimensions() {
    for fit in [FitMode::Cover, FitMode::Pad, FitMode::Blur] {
        let f = build_filter_complex("[0:v]", "[v]", 720, 720, fit);
        assert!(f.contains("720"));
        assert!(!f.contains("1080"));
    }
}

/// Nhãn trung gian phái sinh từ out → 2 filter trong cùng graph không đụng nhau.
#[test]
fn blur_labels_derived_from_out_label() {
    let f1 = build_filter_complex("[0:v]", "[v1]", 1080, 1080, FitMode::Blur);
    let f2 = build_filter_complex("[1:v]", "[v2]", 1080, 1080, FitMode::Blur);
    assert!(f1.contains("[v1a]") && f1.contains("[v1bg]") && f1.contains("[v1fg]"), "{f1}");
    assert!(f2.contains("[v2a]") && f2.contains("[v2bg]") && f2.contains("[v2fg]"), "{f2}");
}

#[test]
fn fit_mode_serializes_snake_case() {
    assert_eq!(serde_json::to_string(&FitMode::Cover).unwrap(), "\"cover\"");
    assert_eq!(serde_json::to_string(&FitMode::Pad).unwrap(), "\"pad\"");
    assert_eq!(serde_json::to_string(&FitMode::Blur).unwrap(), "\"blur\"");
    assert_eq!(serde_json::from_str::<FitMode>("\"blur\"").unwrap(), FitMode::Blur);
    // Giá trị lạ → lỗi parse rõ ràng (UI chỉ gửi 3 giá trị hợp lệ).
    assert!(serde_json::from_str::<FitMode>("\"xyz\"").is_err());
}

// ==== build_normalize_args ==============================================

#[test]
fn normalize_drops_audio_and_sets_fps() {
    let args = build_normalize_args(
        Path::new("/tmp/in.mp4"),
        Path::new("/tmp/n.mp4"),
        Some(1080),
        Some(1920),
        30,
        FitMode::Cover,
        0,
    );
    let s = args.join(" ");
    assert!(s.contains("-an"), "phải bỏ audio: {s}");
    assert!(!s.contains("-c:a"), "không encode audio: {s}");
    assert!(s.contains("-r 30"), "thiếu fps: {s}");
    assert!(s.contains("-pix_fmt yuv420p"));
    assert!(s.contains("-video_track_timescale 15360"));
    assert!(s.contains("-filter_complex"));
    assert!(s.contains("crop=1080:1920"));
    assert!(s.contains("-map [v]"));
}

#[test]
fn normalize_original_preset_has_no_scale_filter() {
    let args = build_normalize_args(
        Path::new("/tmp/in.mp4"),
        Path::new("/tmp/n.mp4"),
        None,
        None,
        30,
        FitMode::Cover,
        0,
    );
    let s = args.join(" ");
    assert!(!s.contains("-filter_complex"), "giữ nguyên gốc không scale: {s}");
    assert!(s.contains("-map 0:v:0"));
    assert!(s.contains("-r 30"));
}

// ==== Q1: concat list chuẩn hoá \ → / ====================================

#[test]
fn concat_list_windows_path_dung_gach_cheo_xuoi() {
    let content = concat_list_content(&[PathBuf::from(r"C:\job\norm_0.mp4")]);
    assert_eq!(content, "file 'C:/job/norm_0.mp4'\n", "{content}");
}

#[test]
fn concat_list_unix_path_giu_nguyen() {
    let content = concat_list_content(&[PathBuf::from("/tmp/job/norm_0.mp4")]);
    assert_eq!(content, "file '/tmp/job/norm_0.mp4'\n");
}

#[test]
fn concat_list_escape_quote() {
    let content = concat_list_content(&[PathBuf::from("/tmp/it's.mp4")]);
    assert_eq!(content, "file '/tmp/it'\\''s.mp4'\n", "{content}");
}

// ==== build_fit_filter (chain chung 1 lần cho nhiều preset) ==============

#[test]
fn fit_filter_cover_has_no_labels_and_targets_size() {
    let f = build_fit_filter(1080, 1920, FitMode::Cover, "fit_tiktok");
    assert!(!f.starts_with('['), "không label input: {f}");
    assert!(f.contains("crop=1080:1920"));
    assert!(!f.ends_with(']'), "không label output: {f}");
}

#[test]
fn fit_filter_pad_pads_black() {
    let f = build_fit_filter(1080, 1080, FitMode::Pad, "x");
    assert!(f.contains("pad=1080:1080:(ow-iw)/2:(oh-ih)/2:color=black"), "{f}");
}

#[test]
fn fit_filter_blur_uses_unique_labels() {
    let f = build_fit_filter(1280, 720, FitMode::Blur, "fit_x_16x9");
    assert!(f.contains("[fit_x_16x9a]"), "{f}");
    assert!(f.contains("[fit_x_16x9fg]overlay=(W-w)/2:(H-h)/2"), "{f}");
}

#[test]
fn normalize_pad_mode_pads() {
    let args = build_normalize_args(
        Path::new("/tmp/in.mp4"),
        Path::new("/tmp/n.mp4"),
        Some(1280),
        Some(720),
        30,
        FitMode::Pad,
        0,
    );
    let s = args.join(" ");
    assert!(s.contains("pad=1280:720"), "{s}");
}

#[test]
fn normalize_blur_mode_has_split_and_overlay() {
    let args = build_normalize_args(
        Path::new("/tmp/in.mp4"),
        Path::new("/tmp/n.mp4"),
        Some(1080),
        Some(1080),
        30,
        FitMode::Blur,
        0,
    );
    let s = args.join(" ");
    assert!(s.contains("split"), "{s}");
    assert!(s.contains("boxblur"), "{s}");
    assert!(s.contains("overlay=(W-w)/2:(H-h)/2"), "{s}");
    assert!(s.contains("-map [v]"), "{s}");
}

// ==== concat list + args ================================================

#[test]
fn concat_list_escapes_and_lists_all() {
    let content = concat_list_content(&[
        PathBuf::from("/tmp/a.mp4"),
        PathBuf::from("/tmp/b's c.mp4"),
    ]);
    assert!(content.starts_with("file '/tmp/a.mp4'\n"));
    assert!(content.contains("file '/tmp/b'\\''s c.mp4'\n"));
}

#[test]
fn concat_args_uses_copy_and_list_input() {
    let args = build_concat_args(Path::new("/tmp/list.txt"), Path::new("/tmp/chain.mp4"));
    let s = args.join(" ");
    assert!(s.contains("-f concat"));
    assert!(s.contains("-safe 0"));
    assert!(s.contains("-i /tmp/list.txt"));
    assert!(s.contains("-c copy"));
}

// ==== xfade =============================================================

#[test]
fn xfade_validates_range() {
    assert!(validate_xfade(0.0, 3, &[5.0, 5.0, 5.0]).is_ok());
    assert!(validate_xfade(0.5, 3, &[5.0, 5.0, 5.0]).is_ok());
    assert!(validate_xfade(1.0, 2, &[5.0, 5.0]).is_ok());
    assert!(validate_xfade(1.5, 2, &[5.0, 5.0]).is_err(), "> 1s phải lỗi");
    assert!(validate_xfade(-0.1, 2, &[5.0, 5.0]).is_ok(), "âm = tắt");
    assert!(validate_xfade(0.5, 1, &[5.0]).is_ok(), "1 clip không cần xfade");
}

#[test]
fn xfade_rejects_clip_shorter_than_transition() {
    assert!(validate_xfade(0.8, 2, &[5.0, 0.5]).is_err());
    assert!(validate_xfade(0.4, 2, &[5.0, 0.5]).is_ok());
}

#[test]
fn xfade_single_clip_is_passthrough() {
    let args = build_xfade_args(
        &[PathBuf::from("/tmp/only.mp4")],
        Path::new("/tmp/chain.mp4"),
        "fade",
        0.5,
        &[5.0],
    );
    let s = args.join(" ");
    assert!(s.contains("[0:v]null[vout]"), "{s}");
    assert!(!s.contains("xfade="), "1 clip không xfade: {s}");
}

#[test]
fn xfade_offsets_accumulate() {
    // 3 clip 5s, transition 0.5s:
    //   offset1 = 5 - 0.5 = 4.5
    //   offset2 = (5 - 0.5) + (5 - 0.5) = 9
    let args = build_xfade_args(
        &[
            PathBuf::from("/tmp/a.mp4"),
            PathBuf::from("/tmp/b.mp4"),
            PathBuf::from("/tmp/c.mp4"),
        ],
        Path::new("/tmp/chain.mp4"),
        "fade",
        0.5,
        &[5.0, 5.0, 5.0],
    );
    let s = args.join(" ");
    assert!(s.contains("[0:v][1:v]xfade=transition=fade:duration=0.500:offset=4.500"), "{s}");
    assert!(s.contains("[v0][2:v]xfade=transition=fade:duration=0.500:offset=9.000[vout]"), "{s}");
}

#[test]
fn xfade_transition_name_in_filter() {
    let args = build_xfade_args(
        &[PathBuf::from("/tmp/a.mp4"), PathBuf::from("/tmp/b.mp4")],
        Path::new("/tmp/chain.mp4"),
        "wipeleft",
        1.0,
        &[10.0, 10.0],
    );
    let s = args.join(" ");
    assert!(s.contains("transition=wipeleft"), "{s}");
    assert!(s.contains("duration=1.000"), "{s}");
    assert!(s.contains("offset=9.000"), "{s}");
}

#[test]
fn normalize_applies_transpose_for_rotated_video() {
    // Video xoay 90°: chèn transpose=1 trước scale trong filter_complex.
    let args = build_normalize_args(
        Path::new("/in.mp4"),
        Path::new("/n.mp4"),
        Some(1080),
        Some(1920),
        30,
        FitMode::Cover,
        90,
    );
    let s = args.join(" ");
    assert!(s.contains("transpose=1"), "{s}");
    // transpose đứng TRƯỚC scale.
    let tp = s.find("transpose=1").unwrap();
    let sc = s.find("scale=").unwrap();
    assert!(tp < sc, "transpose phải trước scale: {s}");
}

#[test]
fn normalize_270_uses_transpose_2() {
    let args = build_normalize_args(
        Path::new("/in.mp4"),
        Path::new("/n.mp4"),
        Some(1080),
        Some(1920),
        30,
        FitMode::Cover,
        270,
    );
    assert!(args.join(" ").contains("transpose=2"));
}

#[test]
fn normalize_180_double_transpose() {
    let args = build_normalize_args(
        Path::new("/in.mp4"),
        Path::new("/n.mp4"),
        Some(1080),
        Some(1920),
        30,
        FitMode::Cover,
        180,
    );
    assert!(args.join(" ").contains("transpose=1,transpose=1"));
}

#[test]
fn normalize_no_rotation_no_transpose() {
    let args = build_normalize_args(
        Path::new("/in.mp4"),
        Path::new("/n.mp4"),
        Some(1080),
        Some(1920),
        30,
        FitMode::Cover,
        0,
    );
    let s = args.join(" ");
    assert!(!s.contains("transpose"), "{s}");
    // 360 ≡ 0.
    let args360 = build_normalize_args(
        Path::new("/in.mp4"),
        Path::new("/n.mp4"),
        Some(1080),
        Some(1920),
        30,
        FitMode::Cover,
        360,
    );
    assert!(!args360.join(" ").contains("transpose"));
}

#[test]
fn normalize_original_preset_rotated_still_uprights() {
    // Preset giữ nguyên gốc + rotation 90 → -vf transpose + chẵn hoá size.
    let args = build_normalize_args(
        Path::new("/in.mp4"),
        Path::new("/n.mp4"),
        None,
        None,
        30,
        FitMode::Cover,
        90,
    );
    let s = args.join(" ");
    assert!(s.contains("-vf transpose=1,scale=trunc(iw/2)*2:trunc(ih/2)*2"), "{s}");
}

#[test]
fn extract_json_object_brace_matching() {
    use crate::jobs::extract_json_object_for_test;
    // Text rác quanh JSON, có '}' trong chuỗi.
    let s = r#"rác {"a": 1} rác {"b": } } cuối"#;
    assert_eq!(extract_json_object_for_test(s), Some(r#"{"a": 1}"#));
    // Ngoặc kép chứa '{' và '}'.
    let s2 = r#"✅ done {"text": "has } brace", "n": 2}"#;
    assert_eq!(extract_json_object_for_test(s2), Some(r#"{"text": "has } brace", "n": 2}"#));
    // Không có object.
    assert_eq!(extract_json_object_for_test("no json"), None);
    // Object chứa chuỗi thoát \" — vẫn khớp đúng.
    let s3 = r#"x {"a": "quote\" inside", "b": [1,2]}"#;
    assert_eq!(extract_json_object_for_test(s3), Some(r#"{"a": "quote\" inside", "b": [1,2]}"#));
}

// ==== B4: loop mượt — đơn vị lặp có crossfade ==========================

#[test]
fn loop_crossfade_applies_when_chain_long_enough() {
    assert_eq!(loop_crossfade_sec(4.0, 0.5), Some(0.5));
    assert_eq!(loop_crossfade_sec(12.0, 2.0), Some(2.0), "D >= 2f + 0.5 → giữ f");
    assert_eq!(loop_crossfade_sec(4.5, 2.0), Some(2.0), "đúng biên 2f + 0.5");
}

#[test]
fn loop_crossfade_off_when_requested_zero_or_chain_too_short() {
    assert_eq!(loop_crossfade_sec(4.0, 0.0), None, "0 = tắt");
    assert_eq!(loop_crossfade_sec(4.0, -1.0), None);
    assert_eq!(loop_crossfade_sec(0.8, 0.5), None, "D < 1s → tắt");
    assert_eq!(loop_crossfade_sec(1.0, 0.0), None);
    assert_eq!(loop_crossfade_sec(f64::NAN, 0.5), None);
    assert_eq!(loop_crossfade_sec(4.0, f64::INFINITY), None, "giá trị vô hạn → tắt, không panic");
}

#[test]
fn loop_crossfade_auto_reduces_for_short_chain() {
    // D = 1.0 → f tối đa = (1.0 - 0.5) / 2 = 0.25
    assert_eq!(loop_crossfade_sec(1.0, 0.5), Some(0.25));
    // D = 2.0 → f tối đa = 0.75 (< 2.0 yêu cầu)
    assert!((loop_crossfade_sec(2.0, 2.0).unwrap() - 0.75).abs() < 1e-9);
    // D = 1.1 → f = 0.3
    assert!((loop_crossfade_sec(1.1, 1.0).unwrap() - 0.3).abs() < 1e-9);
    // Giảm còn dưới 0.1s → coi như tắt (D vừa đủ 1s nhưng f yêu cầu 0.05)
    assert_eq!(loop_crossfade_sec(1.0, 0.05), None);
}

#[test]
fn needs_loop_only_when_output_longer_than_chain() {
    assert!(needs_loop(4.0, 15.0));
    assert!(!needs_loop(10.0, 5.0), "chuỗi dài hơn audio: không lặp");
    assert!(!needs_loop(5.0, 5.0));
    assert!(needs_loop(5.0, 5.01));
}

#[test]
fn loop_unit_filter_trim_and_offset() {
    let f = loop_unit_filter(4.0, 0.5, 30);
    assert!(f.starts_with("[0:v]split=2[la][lb];"), "{f}");
    // f = 0.5s @30fps = 15 khung → cắt giữa khung 14 và 15 (0.483333); fade lùi 1 khung.
    assert!(f.contains("[la]trim=start=0.483333:end=4.000,setpts=PTS-STARTPTS,fps=30[la2];"), "{f}");
    assert!(f.contains("[lb]trim=start=0:end=0.483333,setpts=PTS-STARTPTS,fps=30[lb2];"), "{f}");
    // offset = D - 2f = 4 - 1 = 3.0; duration = f - 1/fps = 0.5 - 0.033333
    assert!(f.contains("[la2][lb2]xfade=transition=fade:duration=0.466667:offset=3.000[vout]"), "{f}");
    assert_eq!(f.matches("[vout]").count(), 1);
}

#[test]
fn loop_unit_filter_offset_varies_with_d_and_f() {
    assert!(loop_unit_filter(10.0, 1.0, 25).contains("offset=8.000"), "10 - 2*1");
    // 0.5s @25fps = 12.5 khung → làm tròn xuống 12 khung = 0.48s → offset = 10 - 0.96
    assert!(loop_unit_filter(10.0, 0.5, 25).contains("offset=9.040"), "f làm tròn xuống 12/25 s");
    assert!(loop_unit_filter(1.0, 0.25, 30).contains("offset=0.533"), "1 - 2*(7/30)");
    assert!(loop_unit_filter(2.0, 0.75, 30).contains("offset=0.533"), "2 - 2*(22/30)");
    assert!(loop_unit_filter(0.0, 0.0, 30).contains("offset=0.000"), "không âm");
}

#[test]
fn loop_unit_filter_snaps_f_to_whole_frames() {
    // f = 0.35s (tự giảm cho chuỗi 1.2s) @30fps = 10.5 khung → 10 khung: U dài đúng 1.2 - 10/30
    // = 26 khung nguyên → stream_loop không nhân/bỏ khung ở mỗi vòng.
    let f = loop_unit_filter(1.2, 0.35, 30);
    assert!(f.contains("trim=start=0.316667:end=1.200"), "{f}");
    assert!(f.contains("trim=start=0:end=0.316667"), "{f}");
    assert!(f.contains("duration=0.300000:offset=0.533"), "{f}");
    // f quá nhỏ → tối thiểu 2 khung (fade 1 khung) để xfade vẫn chạy.
    let tiny = loop_unit_filter(1.2, 0.05, 30);
    assert!(tiny.contains("trim=start=0.050000:end=1.200"), "{tiny}");
    assert!(tiny.contains("duration=0.033333:offset=1.067"), "{tiny}");
    // fps = 0 (probe lỗi) → coi như 1 fps, không chia cho 0.
    assert!(loop_unit_filter(4.0, 0.5, 0).contains("fps=0"), "fps giữ nguyên trong lệnh");
}

#[test]
fn loop_unit_args_single_input_and_maps_vout() {
    let args = build_loop_unit_args(Path::new("/w/chain.mp4"), Path::new("/w/loop.mp4"), 4.0, 0.5, 30);
    assert_eq!(args.iter().filter(|a| *a == "-i").count(), 1, "đúng 1 input là chuỗi");
    let i = args.iter().position(|a| a == "-i").unwrap();
    assert_eq!(args[i + 1], "/w/chain.mp4");
    let fc = args.iter().position(|a| a == "-filter_complex").unwrap();
    assert_eq!(args[fc + 1], loop_unit_filter(4.0, 0.5, 30));
    assert!(args.contains(&"-map".to_string()) && args.contains(&"[vout]".to_string()));
    assert!(args.contains(&"-an".to_string()), "đơn vị lặp không có audio");
    assert_eq!(args.last().unwrap(), "/w/loop.mp4");
    assert!(!args.iter().any(|a| a == "-stream_loop"), "lặp nằm ở pass cuối");
}

#[test]
#[allow(non_snake_case)] // giữ chữ hoa U đúng ký hiệu toán học
fn video_phase_boi_cua_U_va_cac_dac_biet() {
    use super::video_phase;
    // Phần đầu / s = 0 → 0.
    assert_eq!(video_phase(0.0, 47.5, 30), 0.0);
    // s là bội của U → 0 (kể cả bội lớn, không ra 47.499).
    assert_eq!(video_phase(47.5, 47.5, 30), 0.0);
    assert_eq!(video_phase(47.5 * 3.0, 47.5, 30), 0.0);
    assert_eq!(video_phase(47.5 * 40.0, 47.5, 30), 0.0, "bội lớn vẫn khớp mốc");
    // Lỗi dấu phẩy động kiểu 59.999: s = 3×U cho ra U − ε sau phép chia
    // (mô phỏng U chẵn 60, s = 179.99999999999997) → coi như khớp mốc.
    assert_eq!(video_phase(179.99999999999997, 60.0, 30), 0.0);
    assert_eq!(video_phase(59.99999999, 60.0, 30), 0.0, "sát cuối chu kỳ → 0");
    // s_k rất lớn (≥ 10^5 giây ≈ audio dài) — vẫn đúng modulo.
    let big = 100_000.0;
    let p = video_phase(big, 47.5, 30);
    assert!((p - (big % 47.5)).abs() < 1e-9 && p > 0.0, "pha của 1e5s trên U=47.5: {p}");
    assert_eq!(video_phase(100_000.0, 50.0, 30), 0.0, "1e5 chia hết cho 50");
    // U có crossfade (chuỗi 50s − crossfade 0.5s) → pha theo đúng U.
    assert_eq!(video_phase(30.0, 49.5, 30), 30.0);
    assert_eq!(video_phase(50.0, 49.5, 30), 0.5);
    // U không xác định / ≤ 0 → 0 (dựng từ đầu).
    assert_eq!(video_phase(125.0, f64::NAN, 30), 0.0);
    assert_eq!(video_phase(125.0, 0.0, 30), 0.0);
    assert_eq!(video_phase(125.0, -3.0, 30), 0.0);
    assert_eq!(video_phase(f64::INFINITY, 47.5, 30), 0.0);
    assert_eq!(video_phase(-5.0, 47.5, 30), 0.0, "s âm (kẹt mốc) → 0");
}

#[test]
fn video_phase_nho_hon_mot_khung_ve_0() {
    use super::video_phase;
    // φ < 1/fps → 0 (tránh lệch 1/100 giây vô nghĩa khi s_k sát mốc khung).
    assert_eq!(video_phase(0.004, 47.5, 30), 0.0, "φ < 1/30s");
    assert_eq!(video_phase(0.009, 47.5, 100), 0.0, "φ < 1/100s @100fps");
    // Đủ 1 khung trở lên → giữ nguyên.
    assert_eq!(video_phase(1.0 / 30.0, 47.5, 30), 1.0 / 30.0);
    // fps = 0 (probe lỗi) → coi như 1 fps: φ < 1 giây vẫn về 0 an toàn.
    assert_eq!(video_phase(0.5, 47.5, 0), 0.0);
}
