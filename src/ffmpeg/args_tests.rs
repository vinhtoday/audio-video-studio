//! Test pass cuối: encoder, chia phần, fade, lặp chuỗi, bản MP3
//! (nguyên văn từ `ffmpeg.rs`).


use super::*;

use std::path::{Path};

use crate::jobs::{AudioOptions};

// Hồi quy: preset `max_duration_sec = 0` (fb_feed_4x5, threads_4x5 trong
// presets_config.json = không giới hạn) từng bị render thành clip 0 giây.
#[test]
fn out_duration_0_la_khong_gioi_han() {
    assert_eq!(out_duration(500.0, Some(0)), 500.0, "0 = không giới hạn");
    assert_eq!(out_duration(30.0, Some(180)), 30.0, "dưới giới hạn: giữ nguyên audio");
    assert_eq!(out_duration(500.0, Some(180)), 180.0, "cắt còn đúng giới hạn");
    assert_eq!(out_duration(500.0, None), 500.0);
}

// ==== compose_filter_complex với pre_scale ===============================

#[test]
fn compose_with_pre_scale_and_chain_and_logo() {
    use crate::textover::{compose_filter_complex, OverlaySpec};
    let spec = OverlaySpec {
        pre_scale: Some("scale=1080:1920,crop=1080:1920".into()),
        chain: vec!["drawtext=textfile='x'".into()],
        logo_prep: Some("[2:v]scale=100:-2[wm]".into()),
        logo_xy: Some(("10".into(), "20".into())),
        ..Default::default()
    };
    assert!(spec.needs_logo_input());
    let s = compose_filter_complex(&spec);
    assert!(s.starts_with("[0:v]scale=1080:1920,crop=1080:1920,drawtext="), "{s}");
    assert!(s.contains("[v0];[2:v]scale=100:-2[wm];"), "{s}");
    assert!(s.ends_with("[v0][wm]overlay=x='10':y='20'[vout]"), "{s}");
}

#[test]
fn compose_with_pre_scale_only() {
    use crate::textover::{compose_filter_complex, OverlaySpec};
    let spec = OverlaySpec { pre_scale: Some("crop=1080:1080".into()), ..Default::default() };
    let s = compose_filter_complex(&spec);
    assert_eq!(s, "[0:v]crop=1080:1080[vout]");
}

#[test]
fn final_args_reencodes_with_pre_scale_even_without_chain() {
    use crate::textover::OverlaySpec;
    let overlay = OverlaySpec { pre_scale: Some("crop=1080:1080".into()), ..Default::default() };
    let args = build_final_args(
        Path::new("/tmp/chain.mp4"),
        Path::new("/tmp/a.mp3"),
        Path::new("/tmp/out.mp4"),
        8.0,
        None,
        &AudioOptions::default(),
        &overlay,
        None,
    );
    let s = args.join(" ");
    assert!(s.contains("-c:v libx264"), "pre_scale buộc re-encode: {s}");
    assert!(s.contains("crop=1080:1080"));
}

// ==== build_final_args (giữ hành vi giai đoạn 1) ========================

fn aopts(volume: f64, fade_out: f64, fast_mode: bool) -> AudioOptions {
    AudioOptions { volume, fade_out, fast_mode, ..Default::default() }
}

fn final_args_for(options: &AudioOptions) -> Vec<String> {
    build_final_args(
        Path::new("/tmp/chain.mp4"),
        Path::new("/tmp/a.mp3"),
        Path::new("/tmp/out.mp4"),
        120.0,
        None,
        options,
        &crate::textover::OverlaySpec::default(),
        None,
    )
}

/// Overlay chỉ có 1 drawtext trong chain.
fn overlay_chain_only() -> crate::textover::OverlaySpec {
    crate::textover::OverlaySpec {
        chain: vec!["drawtext=textfile='/job/t.txt':fontsize=28".into()],
        ..Default::default()
    }
}

#[test]
fn final_overlay_adds_filter_complex_and_maps_vout() {
    let args = build_final_args(
        Path::new("/tmp/chain.mp4"),
        Path::new("/tmp/a.mp3"),
        Path::new("/tmp/out.mp4"),
        120.0,
        None,
        &aopts(100.0, 0.0, false),
        &overlay_chain_only(),
        None,
    );
    let s = args.join(" ");
    let fc = args.iter().position(|a| a == "-filter_complex").expect("thiếu filter_complex");
    assert!(args[fc + 1].contains("[0:v]drawtext=textfile='/job/t.txt':fontsize=28[vout]"), "{}", args[fc + 1]);
    assert!(args.windows(2).any(|w| w[0] == "-map" && w[1] == "[vout]"));
    // Không còn map 0:v:0.
    assert!(!args.windows(2).any(|w| w[0] == "-map" && w[1] == "0:v:0"));
    // Overlay buộc re-encode kể cả fast_mode.
    assert!(s.contains("-c:v libx264"));
    assert!(!s.contains("-c:v copy"));
}

/// C3: PassTweaks mặc định → lệnh pass cuối của bản xuất không đổi, khối
/// encoder libx264 giữ đúng như trước C3.
#[test]
fn tweaks_mac_dinh_khong_doi_lenh_ban_xuat() {
    let seg = Some(AudioSegment::new(10.0, 30.0, false, false));
    let ov = overlay_chain_only();
    let a = build_final_args_with_segment(
        Path::new("/tmp/chain.mp4"),
        Path::new("/tmp/a.mp3"),
        Path::new("/tmp/out.mp4"),
        120.0,
        None,
        &aopts(100.0, 0.0, false),
        &ov,
        None,
        seg,
        None,
    );
    let b = build_final_args_tweaked(
        Path::new("/tmp/chain.mp4"),
        Path::new("/tmp/a.mp3"),
        Path::new("/tmp/out.mp4"),
        120.0,
        None,
        &aopts(100.0, 0.0, false),
        &ov,
        None,
        seg,
        PassTweaks::default(),
        None,
    );
    assert_eq!(a, b);
    let s = a.join(" ");
    assert!(s.contains("-c:v libx264 -preset veryfast -crf 23 -pix_fmt yuv420p"), "{s}");
}

/// C3 bản xem thử: ultrafast + co khung hình SAU overlay (nhánh ra
/// `[vprev]`), copy bị tắt kể cả fast_mode + không có overlay.
#[test]
fn tweaks_ban_xem_thu_ultrafast_va_co_khung() {
    let seg = Some(AudioSegment::new(10.0, 20.0, false, false));
    let opts = AudioOptions { quality: "fast".into(), ..aopts(100.0, 0.0, true) };
    let tweaks = PassTweaks { x264_preset: Some("ultrafast"), out_size: Some((540, 960)) };
    let args = build_final_args_tweaked(
        Path::new("/tmp/chain.mp4"),
        Path::new("/tmp/a.mp3"),
        Path::new("/tmp/out.mp4"),
        120.0,
        None,
        &opts,
        &overlay_chain_only(),
        None,
        seg,
        tweaks,
        None,
    );
    let s = args.join(" ");
    let fc = args.iter().position(|a| a == "-filter_complex").expect("thiếu filter_complex");
    assert_eq!(
        args[fc + 1],
        "[0:v]drawtext=textfile='/job/t.txt':fontsize=28[vout];[vout]scale=540:960[vprev]"
    );
    assert!(args.windows(2).any(|w| w[0] == "-map" && w[1] == "[vprev]"));
    assert!(!args.windows(2).any(|w| w[0] == "-map" && w[1] == "[vout]"));
    assert!(s.contains("-c:v libx264 -preset ultrafast -crf 26 -pix_fmt yuv420p"), "{s}");
    assert!(!s.contains("-c:v copy"), "{s}");
    assert!(s.ends_with("-t 10.000000 -movflags +faststart -y /tmp/out.mp4"), "{s}");

    // Không overlay + fast_mode: co khung hình vẫn buộc re-encode.
    let args = build_final_args_tweaked(
        Path::new("/tmp/chain.mp4"),
        Path::new("/tmp/a.mp3"),
        Path::new("/tmp/out.mp4"),
        120.0,
        None,
        &opts,
        &crate::textover::OverlaySpec::default(),
        None,
        seg,
        tweaks,
        None,
    );
    let s = args.join(" ");
    assert!(s.contains("-filter_complex [0:v:0]null[vout];[vout]scale=540:960[vprev] -map [vprev] -map 1:a:0"), "{s}");
    assert!(!s.contains("-c:v copy"), "{s}");
}

/// C3: encoder GPU của job đi thẳng vào lệnh pass cuối với tham số riêng
/// (`-pix_fmt` theo encoder: qsv chỉ nhận nv12).
#[test]
fn final_args_dung_encoder_cua_job() {
    let nv = AudioOptions { encoder: "h264_nvenc".into(), quality: "high".into(), ..Default::default() };
    let s = final_args_for(&nv).join(" ");
    assert!(s.contains("-c:v h264_nvenc -preset p7 -rc vbr -cq 18 -b:v 0 -pix_fmt yuv420p"), "{s}");
    assert!(!s.contains("libx264") && !s.contains("-crf"), "{s}");
    let qsv = AudioOptions { encoder: "h264_qsv".into(), quality: "fast".into(), ..Default::default() };
    let s = final_args_for(&qsv).join(" ");
    assert!(s.contains("-c:v h264_qsv -preset veryfast -global_quality 30 -pix_fmt nv12"), "{s}");
    // fast_mode + không filter → vẫn copy, encoder không tác động.
    assert!(final_args_for(&aopts(100.0, 0.0, true)).join(" ").contains("-c:v copy"));
}

#[test]
fn limit_va_preset_cho_ban_xem_thu() {
    let a = limit_args_duration(vec!["-i".into(), "in.mp4".into(), "-y".into(), "out.mp4".into()], 11.0);
    assert_eq!(a, vec!["-i", "in.mp4", "-y", "-t", "11.000", "out.mp4"]);
    let norm = build_normalize_args(Path::new("/in.mp4"), Path::new("/out.mp4"), Some(540), Some(960), 30, FitMode::Cover, 0);
    let limited = limit_args_duration(with_x264_preset(norm, "ultrafast"), 11.0);
    let s = limited.join(" ");
    assert!(s.contains("-c:v libx264 -preset ultrafast -crf 23"), "{s}");
    assert!(s.ends_with("-t 11.000 /out.mp4"), "{s}");
    // Không phải libx264 → giữ nguyên.
    let nv = build_final_args_tweaked(
        Path::new("/tmp/chain.mp4"),
        Path::new("/tmp/a.mp3"),
        Path::new("/tmp/out.mp4"),
        120.0,
        None,
        &AudioOptions { encoder: "h264_nvenc".into(), ..Default::default() },
        &crate::textover::OverlaySpec::default(),
        None,
        None,
        PassTweaks::default(),
        None,
    );
    assert_eq!(with_x264_preset(nv.clone(), "ultrafast"), nv);
}

#[test]
fn with_final_scale_gan_sau_nhan_vout() {
    // Nhãn [vout] phải còn nguyên để ffmpeg nối chuỗi cũ với bước scale.
    assert_eq!(
        with_final_scale("[0:v]drawbox=x=1:y=1:w=10:h=10[vout]", 540, 960),
        "[0:v]drawbox=x=1:y=1:w=10:h=10[vout];[vout]scale=540:960[vprev]"
    );
    assert_eq!(with_final_scale("[0:v]null[vout]  ", 432, 540), "[0:v]null[vout];[vout]scale=432:540[vprev]");
    // Chuỗi chưa có nhãn kết thúc → gắn nhãn vào filter cuối rồi mới scale.
    assert_eq!(with_final_scale("[0:v]null", 304, 540), "[0:v]null[vout];[vout]scale=304:540[vprev]");
}

#[test]
fn final_overlay_logo_adds_third_input() {
    let spec = crate::textover::OverlaySpec {
        logo_prep: Some("[2:v]scale=100:-2[wm]".into()),
        logo_xy: Some(("main_w-overlay_w-10".into(), "main_h-overlay_h-10".into())),
        ..Default::default()
    };
    let args = build_final_args(
        Path::new("/tmp/chain.mp4"),
        Path::new("/tmp/a.mp3"),
        Path::new("/tmp/out.mp4"),
        120.0,
        None,
        &aopts(100.0, 0.0, true), // fast_mode bật nhưng logo buộc encode
        &spec,
        Some(Path::new("/tmp/logo.png")),
    );
    let s = args.join(" ");
    assert!(s.contains("-i /tmp/logo.mp3 -i /tmp/logo.png") || s.contains("-i /tmp/a.mp3 -i /tmp/logo.png"), "{s}");
    assert!(s.contains("-i /tmp/logo.png"), "{s}");
    assert!(s.contains("-c:v libx264"), "logo buộc re-encode: {s}");
    // Logo với filter khác: các nhãn trung gian nối tường minh, không còn
    // dựa vào auto-connect của ffmpeg (từng sinh graph 2 output → lỗi).
    assert!(s.contains("[v0][wm]overlay=x='main_w-overlay_w-10':y='main_h-overlay_h-10'[vout]"), "{s}");
}

#[test]
fn final_no_overlay_keeps_legacy_behavior() {
    let args = final_args_for(&aopts(100.0, 0.0, false));
    assert!(!args.contains(&"-filter_complex".to_string()));
    assert!(args.windows(2).any(|w| w[0] == "-map" && w[1] == "0:v:0"));
}

#[test]
fn final_stream_loop_before_chain_input() {
    let args = final_args_for(&aopts(100.0, 0.0, false));
    let s = args.join(" ");
    let loop_pos = s.find("-stream_loop -1").expect("thiếu -stream_loop -1");
    let input_pos = s.find("-i /tmp/chain.mp4").expect("thiếu -i chain");
    assert!(loop_pos < input_pos);
}

#[test]
fn final_maps_only_chain_video_and_radio_audio() {
    let args = final_args_for(&aopts(100.0, 0.0, false));
    assert!(args.windows(2).any(|w| w[0] == "-map" && w[1] == "0:v:0"));
    assert!(args.windows(2).any(|w| w[0] == "-map" && w[1] == "1:a:0"));
    assert_eq!(args.iter().filter(|a| *a == "-map").count(), 2);
}

#[test]
fn final_volume_fade_and_duration() {
    let args = final_args_for(&aopts(150.0, 2.0, false));
    let af = args.iter().position(|a| a == "-af").unwrap();
    assert!(args[af + 1].contains("volume=1.5"));
    assert!(args[af + 1].contains("afade=t=out:st=118.000:d=2.000"));
    let t = args.iter().position(|a| a == "-t").unwrap();
    assert_eq!(args[t + 1], "120.000000");
}

#[test]
fn mp3_args_encode_flac_to_mp3_320() {
    // A1: tách audio — không video, libmp3lame 320k, đúng duration + filter.
    let args = build_mp3_args(
        Path::new("/tmp/radio.flac"),
        Path::new("/tmp/out.mp3"),
        120.0,
        None,
        &aopts(150.0, 2.0, false),
    );
    let s = args.join(" ");
    assert!(s.contains("-i /tmp/radio.flac"), "{s}");
    assert!(s.contains("-vn"), "phải bỏ video: {s}");
    assert!(s.contains("-map 0:a:0"), "{s}");
    assert!(s.contains("-c:a libmp3lame"), "{s}");
    assert!(s.contains("-b:a 320k"), "{s}");
    assert!(s.contains("-ar 44100"), "{s}");
    assert!(!s.contains("-stream_loop"), "audio không lặp: {s}");
    let af = args.iter().position(|a| a == "-af").unwrap();
    assert!(args[af + 1].contains("volume=1.5"));
    assert!(args[af + 1].contains("afade=t=out:st=118.000:d=2.000"));
    let t = args.iter().position(|a| a == "-t").unwrap();
    assert_eq!(args[t + 1], "120.000000");
}

#[test]
fn mp3_args_respect_max_duration() {
    let args = build_mp3_args(
        Path::new("/tmp/a.wav"),
        Path::new("/tmp/o.mp3"),
        300.0,
        Some(60),
        &aopts(100.0, 0.0, false),
    );
    let t = args.iter().position(|a| a == "-t").unwrap();
    assert_eq!(args[t + 1], "60.000000");
}

#[test]
fn final_args_always_output_stereo() {
    // M8: audio nguồn mono → output vẫn stereo (-ac 2).
    let args = final_args_for(&aopts(100.0, 0.0, false));
    let s = args.join(" ");
    assert!(s.contains("-ac 2"), "phải có -ac 2 cho output stereo: {s}");
}

#[test]
fn final_fade_never_negative_start() {
    let args = build_final_args(
        Path::new("/tmp/chain.mp4"),
        Path::new("/tmp/a.mp3"),
        Path::new("/tmp/out.mp4"),
        2.0,
        None,
        &aopts(100.0, 5.0, false),
        &crate::textover::OverlaySpec::default(),
        None,
    );
    let af = args.iter().position(|a| a == "-af").unwrap();
    // Audio 2s + fade 5s: fade co bằng đúng độ dài file để về im lặng.
    assert!(args[af + 1].contains("afade=t=out:st=0.000:d=2.000"), "{}", args[af + 1]);
}

fn seg_args(seg: Option<AudioSegment>, fade_out: f64) -> Vec<String> {
    build_final_args_with_segment(
        Path::new("/tmp/chain.mp4"),
        Path::new("/tmp/a.mp3"),
        Path::new("/tmp/out.mp4"),
        25.0,
        Some(10),
        &aopts(100.0, fade_out, false),
        &crate::textover::OverlaySpec::default(),
        None,
        seg,
        None,
    )
}

fn val<'a>(args: &'a [String], flag: &str) -> &'a str {
    let i = args.iter().position(|a| a == flag).unwrap_or_else(|| panic!("thiếu {flag}: {args:?}"));
    &args[i + 1]
}

// B2: phần đầu (0–8.333 của audio 25s): -ss 0, -t = độ dài phần, chỉ có
// fade-out ở điểm cắt (không fade-in), video vẫn lặp từ đầu chuỗi.
#[test]
fn segment_first_part_has_cut_fade_out_only() {
    let args = seg_args(Some(AudioSegment::new(0.0, 8.333, true, false)), 0.0);
    assert_eq!(val(&args, "-ss"), "0.000");
    assert_eq!(val(&args, "-t"), "8.333000");
    assert_eq!(val(&args, "-af"), "afade=t=out:st=8.033:d=0.300");
    assert!(args.join(" ").contains("-stream_loop -1 -i /tmp/chain.mp4"));
}

// B2: phần giữa có cả fade-in 0.15s (đầu phần) và fade-out 0.3s (điểm cắt).
#[test]
fn segment_middle_part_has_fade_in_and_out() {
    let args = seg_args(Some(AudioSegment::new(8.333, 16.667, false, false)), 0.0);
    assert_eq!(val(&args, "-ss"), "8.333");
    assert_eq!(val(&args, "-t"), "8.334000");
    assert_eq!(val(&args, "-af"), "afade=t=in:st=0:d=0.150,afade=t=out:st=8.034:d=0.300");
}

// B2: phần cuối có fade-in, không fade-out điểm cắt; fade-out cuối bài
// của người dùng vẫn áp dụng như thường.
#[test]
fn segment_last_part_keeps_user_fade_out() {
    let args = seg_args(Some(AudioSegment::new(16.667, 25.0, false, true)), 1.0);
    assert_eq!(val(&args, "-ss"), "16.667");
    assert_eq!(val(&args, "-af"), "afade=t=in:st=0:d=0.150,afade=t=out:st=7.333:d=1.000");
}

// B2: -ss đứng TRƯỚC -i audio (input option của đúng input audio).
#[test]
fn segment_ss_precedes_audio_input() {
    let args = seg_args(Some(AudioSegment::new(5.0, 12.0, false, false)), 0.0);
    let s: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    let chain_i = s.iter().position(|a| *a == "/tmp/chain.mp4").unwrap();
    let ss = s.iter().position(|a| *a == "-ss").unwrap();
    let audio_i = s.iter().position(|a| *a == "/tmp/a.mp3").unwrap();
    assert!(chain_i < ss && ss < audio_i, "{s:?}");
    // -ss nằm ngay trước "-i <audio>": [-ss, "<start>", -i, <audio>]
    assert_eq!(s[ss + 2], "-i");
    assert_eq!(s[ss + 3], "/tmp/a.mp3");
}

/// HỒI QUY bản 0.3: có `volume=` thì fade-out KHÔNG được tính lại theo
/// điểm cắt (tìm chuỗi "afade=…" đứng đầu arg nên không khớp) — fade bắt
/// đầu ở 118s trong khi file dừng ở 60s, tức không nghe thấy fade nào.
#[test]
fn final_fade_recomputed_even_with_volume() {
    let args = build_final_args(
        Path::new("/tmp/chain.mp4"),
        Path::new("/tmp/a.mp3"),
        Path::new("/tmp/out.mp4"),
        120.0,
        Some(60),
        &aopts(150.0, 2.0, false),
        &crate::textover::OverlaySpec::default(),
        None,
    );
    let af = args.iter().position(|a| a == "-af").unwrap();
    assert_eq!(args[af + 1], "volume=1.5000,afade=t=out:st=58.000:d=2.000");
    let t = args.iter().position(|a| a == "-t").unwrap();
    assert_eq!(args[t + 1], "60.000000");
}

#[test]
fn final_quality_profile_changes_encoder() {
    let s = |q: &str| {
        let o = AudioOptions { quality: q.into(), ..Default::default() };
        build_final_args(
            Path::new("/c.mp4"),
            Path::new("/a.mp3"),
            Path::new("/o.mp4"),
            60.0,
            None,
            &o,
            &crate::textover::OverlaySpec::default(),
            None,
        )
        .join(" ")
    };
    let balanced = s("balanced");
    assert!(balanced.contains("-preset veryfast -crf 23 -pix_fmt yuv420p"), "{balanced}");
    assert!(balanced.ends_with("-b:a 192k -ac 2 -t 60.000000 -movflags +faststart -y /o.mp4"), "{balanced}");
    assert!(s("high").contains("-preset slow -crf 18"));
    assert!(s("FAST").contains("-crf 26"));
    assert!(s("").contains("-preset veryfast -crf 23"), "giá trị rỗng → mặc định");
}

#[test]
fn final_no_af_when_volume_100_no_fade() {
    let args = final_args_for(&aopts(100.0, 0.0, false));
    assert!(!args.contains(&"-af".to_string()));
}

#[test]
fn final_max_duration_trims_output() {
    // max 60s < audio 120s → -t 60.
    let args = build_final_args(
        Path::new("/tmp/chain.mp4"),
        Path::new("/tmp/a.mp3"),
        Path::new("/tmp/out.mp4"),
        120.0,
        Some(60),
        &aopts(100.0, 0.0, false),
        &crate::textover::OverlaySpec::default(),
        None,
    );
    let t = args.iter().position(|a| a == "-t").unwrap();
    assert_eq!(args[t + 1], "60.000000");
}

#[test]
fn final_max_duration_no_trim_when_audio_shorter() {
    // max 300s > audio 120s → giữ -t 120.
    let args = build_final_args(
        Path::new("/tmp/chain.mp4"),
        Path::new("/tmp/a.mp3"),
        Path::new("/tmp/out.mp4"),
        120.0,
        Some(300),
        &aopts(100.0, 0.0, false),
        &crate::textover::OverlaySpec::default(),
        None,
    );
    let t = args.iter().position(|a| a == "-t").unwrap();
    assert_eq!(args[t + 1], "120.000000");
}

#[test]
fn final_max_duration_fade_recomputed() {
    // fade 10s nhưng cắt ở 60s → afade bắt đầu 50 (60-10), không phải 110.
    let args = build_final_args(
        Path::new("/tmp/chain.mp4"),
        Path::new("/tmp/a.mp3"),
        Path::new("/tmp/out.mp4"),
        120.0,
        Some(60),
        &aopts(100.0, 10.0, false),
        &crate::textover::OverlaySpec::default(),
        None,
    );
    let af = args.iter().position(|a| a == "-af").unwrap();
    assert!(
        args[af + 1].contains("afade=t=out:st=50.000:d=10.000"),
        "{}",
        args[af + 1]
    );
    let t = args.iter().position(|a| a == "-t").unwrap();
    assert_eq!(args[t + 1], "60.000000");
}

#[test]
fn final_fast_mode_copies_video() {
    let args = final_args_for(&aopts(100.0, 0.0, true));
    assert!(args.windows(2).any(|w| w[0] == "-c:v" && w[1] == "copy"));
    assert!(!args.windows(2).any(|w| w[0] == "-c:v" && w[1] == "libx264"));
    assert!(args.windows(2).any(|w| w[0] == "-c:a" && w[1] == "aac"));
}

#[test]
fn final_faststart_present() {
    let args = final_args_for(&aopts(100.0, 0.0, false));
    assert!(args.windows(2).any(|w| w[0] == "-movflags" && w[1] == "+faststart"));
}

// M2: nền nối tiếp — phần k đọc chuỗi/lặp từ pha φ_k: `-ss φ` là input option
// của input CHUỖI (đứng trước -stream_loop -1 -i chain); -ss của audio vẫn
// riêng. φ = 0 → không thêm gì, lệnh giữ nguyên hệt bản trước (phần 1).
#[test]
fn segment_video_seek_precedes_stream_loop_and_zero_unchanged() {
    // φ = 2.5: "-ss 2.500 -stream_loop -1 -i /tmp/chain.mp4"
    let args = seg_args(Some(AudioSegment::new(10.0, 20.0, false, false).with_video_seek(2.5)), 0.0);
    let s: Vec<&str> = args.iter().map(|x| x.as_str()).collect();
    let ss_video = s.iter().position(|a| *a == "2.500").expect("thiếu -ss 2.500 của video");
    assert_eq!(s[ss_video - 1], "-ss", "-ss φ đứng trước -stream_loop: {s:?}");
    let loop_i = s.iter().position(|a| *a == "-stream_loop").unwrap();
    let chain_i = s.iter().position(|a| *a == "/tmp/chain.mp4").unwrap();
    assert!(ss_video < loop_i && loop_i + 3 == chain_i, "-ss → -stream_loop -1 -i chain: {s:?}");
    // -ss của audio (đoạn 10s) vẫn là input option riêng của audio.
    let audio_i = s.iter().position(|a| *a == "/tmp/a.mp3").unwrap();
    assert!(s[..audio_i].contains(&"10.000"), "audio -ss 10.000 vẫn có: {s:?}");
    // Hai -ss: một cho chuỗi, một cho audio.
    assert_eq!(s.iter().filter(|a| **a == "-ss").count(), 2, "{s:?}");

    // φ = 0 → KHÔNG thêm -ss cho chuỗi (lệnh của phần 1 không đổi).
    let zero = seg_args(Some(AudioSegment::new(0.0, 10.0, true, false)), 0.0);
    let zs: Vec<&str> = zero.iter().map(|x| x.as_str()).collect();
    let loop_z = zs.iter().position(|a| *a == "-stream_loop").unwrap();
    assert_eq!(&zs[..loop_z], ["-hide_banner", "-loglevel", "error"],
        "bắt đầu lệnh giữ nguyên hệt cũ (không -ss chen trước): {zs:?}");
}
