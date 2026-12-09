//! Lệnh dựng video: chuẩn hoá clip, khớp khung, ghép concat/xfade, lặp
//! crossfade, thông số encoder — toàn bộ là hàm thuần của `ffmpeg.rs`.

/// Viết tắt cho đường dẫn giả lập trong các case.
fn p(s: &str) -> &Path {
    Path::new(s)
}

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{args, text, value};
use crate::ffmpeg::{
    build_concat_args, build_filter_complex, build_fit_filter, build_loop_unit_args, build_normalize_args,
    build_xfade_args, concat_list_content, encode_profile, loop_crossfade_sec, loop_unit_filter, needs_loop,
    out_duration, validate_xfade, validate_xfade_transition, with_final_scale, with_x264_preset, FitMode,
    XFADE_TRANSITIONS,
};

const FITS: [(FitMode, &str); 3] = [(FitMode::Cover, "cover"), (FitMode::Pad, "pad"), (FitMode::Blur, "blur")];

pub(crate) fn cases() -> Vec<Value> {
    let mut out = Vec::new();

    // 1. Chuẩn hoá clip: 3 chế độ khung × 4 chiều quay, và không scale.
    for (fit, nhat) in FITS {
        for rot in [0, 90, 180, 270] {
            out.push(args(
                format!("normalize/{nhat}/quay-{rot}"),
                build_normalize_args(p("work/clip_01.mp4"), p("work/norm_01.mp4"), Some(1080), Some(1920), 30, fit, rot),
            ));
        }
        out.push(text(
            format!("filter-complex/{nhat}"),
            build_filter_complex("work/clip_02.mp4", "work/norm_02.mp4", 1280, 720, fit),
        ));
        out.push(text(format!("fit-filter/{nhat}"), build_fit_filter(1080, 1920, fit, "fit_base")));
        out.push(text(format!("fit-filter/{nhat}/16x9"), build_fit_filter(1920, 1080, fit, "fit_x16x9")));
    }
    out.push(args(
        "normalize/khong-scale",
        build_normalize_args(p("work/clip_03.mp4"), p("work/norm_03.mp4"), None, None, 25, FitMode::Cover, 0),
    ));
    out.push(args(
        "normalize/le-chan",
        build_normalize_args(p("work/clip_04.mp4"), p("work/norm_04.mp4"), Some(1079), Some(1919), 60, FitMode::Pad, 270),
    ));

    // 2. Ghép concat.
    let clips: Vec<PathBuf> = ["work/norm_01.mp4", "work/norm_02.mp4", "work/norm_03.mp4"]
        .iter()
        .map(PathBuf::from)
        .collect();
    out.push(args("concat/3-clip", build_concat_args(p("work/list.txt"), p("work/chain.mp4"))));
    out.push(text("concat/list-txt", concat_list_content(&clips)));
    out.push(text("concat/list-txt-1-clip", concat_list_content(&clips[..1])));
    out.push(text("concat/list-txt-khong-clip", concat_list_content(&[])));

    // 3. Nhiều clip + xfade: mọi transition với 2 clip, vài transition với 3 clip.
    for t in XFADE_TRANSITIONS {
        out.push(args(
            format!("xfade/2-clip/{t}"),
            build_xfade_args(&clips[..2], p("work/chain.mp4"), t, 0.5, &[12.0, 9.5]),
        ));
    }
    for (t, dur) in [("fade", 0.8), ("slideleft", 0.3), ("circleopen", 1.0)] {
        out.push(args(
            format!("xfade/3-clip/{t}"),
            build_xfade_args(&clips, p("work/chain.mp4"), t, dur, &[12.0, 9.5, 30.25]),
        ));
    }
    out.push(args(
        "xfade/3-clip/khong-transition",
        build_xfade_args(&clips, p("work/chain.mp4"), "none", 0.0, &[12.0, 9.5, 30.25]),
    ));
    for (name, r) in [
        ("fade", validate_xfade_transition("fade")),
        ("NONE-viet-hoa", validate_xfade_transition(" NONE ")),
        ("khong-ho-tro", validate_xfade_transition("vuot-cheo")),
    ] {
        out.push(value(
            format!("xfade/kiem-tra-transition/{name}"),
            json!(r.map_or_else(|e| format!("Err: {e}"), |()| "Ok".to_string())),
        ));
    }
    for (name, dur, n, ds) in [
        ("hop-le", 0.5, 2, vec![12.0, 9.5]),
        ("qua-1s", 1.5, 2, vec![12.0, 9.5]),
        ("clip-ngan-hon-transition", 0.5, 2, vec![0.4, 9.5]),
        ("1-clip", 0.5, 1, vec![12.0]),
        ("tat", 0.0, 2, vec![12.0, 9.5]),
    ] {
        out.push(value(
            format!("xfade/kiem-tra/{name}"),
            json!(validate_xfade(dur, n, &ds).map_or_else(|e| format!("Err: {e}"), |()| "Ok".to_string())),
        ));
    }

    // 4. Lặp có crossfade ở điểm nối.
    for (name, d, f, fps) in [("4s-0.5s-30fps", 4.0, 0.5, 30), ("10.4s-1s-25fps", 10.4, 1.0, 25), ("chu-ngan", 1.2, 0.35, 30)] {
        out.push(text(format!("loop-unit/filter/{name}"), loop_unit_filter(d, f, fps)));
    }
    for (name, d, f, fps) in [("4s-0.5s-30fps", 4.0, 0.5, 30), ("10.4s-1s-25fps", 10.4, 1.0, 25)] {
        out.push(args(
            format!("loop-unit/args/{name}"),
            build_loop_unit_args(p("work/chain.mp4"), p("work/loop_unit.mp4"), d, f, fps),
        ));
    }
    for (name, d, req) in [
        ("chu-4s-xin-0.5s", 4.0, 0.5),
        ("chu-4s-xin-2s-tu-giam", 4.0, 2.0),
        ("chu-duoi-1s", 0.8, 0.5),
        ("tat", 4.0, 0.0),
        ("chu-vua-1s", 1.0, 0.5),
        ("duoi-0.1s", 1.0, 0.05),
    ] {
        out.push(value(format!("loop-crossfade/{name}"), json!(loop_crossfade_sec(d, req))));
    }
    for (name, chain, dur) in [("phai-lap", 10.0, 60.0), ("khong-lap", 60.0, 60.0), ("dai-hon-nhieu", 10.0, 1850.25)] {
        out.push(value(format!("can-lap/{name}"), json!(needs_loop(chain, dur))));
    }

    // 5. Độ dài ra + thông số encoder.
    for (name, audio, max) in [
        ("khong-gioi-han", 1850.25, None),
        ("gioi-han-600s", 1850.25, Some(600)),
        ("gioi-han-0-nghia-la-khong-gioi-han", 1850.25, Some(0)),
        ("audio-ngan-hon-gioi-han", 30.0, Some(600)),
    ] {
        out.push(value(format!("out-duration/{name}"), json!(out_duration(audio, max))));
    }
    for (nhat, q) in [
        ("fast", "fast"),
        ("balanced", "balanced"),
        ("high", "high"),
        ("rong", ""),
        ("hoa-khoang-trang", "  HIGH  "),
        ("khong-ro", "la"),
    ] {
        let e = encode_profile(q);
        out.push(args(format!("encode-profile/{nhat}"), vec![e.preset.into(), e.crf, e.audio_rate]));
    }
    let base = vec![
        "-c:v".to_string(),
        "libx264".to_string(),
        "-preset".to_string(),
        "veryfast".to_string(),
        "-crf".to_string(),
        "23".to_string(),
    ];
    out.push(args(
        "x264-preset/ultrafast",
        with_x264_preset(base.clone(), "ultrafast"),
    ));
    out.push(args("x264-preset/khong-co-x264", with_x264_preset(vec!["-c:v".into(), "h264_nvenc".into()], "ultrafast")));
    out.push(text("scale-cuoi/540x960", with_final_scale("[0:v]scale=1080:1920[vout]", 540, 960)));
    out.push(text("scale-cuoi/khong-doi", with_final_scale("[0:v]null[vout]", 1080, 1920)));

    out
}
