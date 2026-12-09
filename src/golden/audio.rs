//! Lệnh dựng âm thanh: ghép + trim, trộn nhạc nền + ducking + loudnorm, bản
//! xem thử có cửa sổ trộn, MP3 — toàn bộ là hàm thuần của `ffmpeg.rs`.

/// Viết tắt cho đường dẫn giả lập trong các case.
fn p(s: &str) -> &Path {
    Path::new(s)
}

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{args, text, value};
use crate::ffmpeg::{
    bgm_filter_chain, bgm_filters, bgm_window_chain, build_audio_merge_args, build_audio_mix_args,
    build_audio_mix_measure_args, build_mp3_args, db_to_linear, ducking_filter, loudnorm_filter,
    audio_mix_filter_complex, mix_duration, parse_loudnorm_measure, radio_filter_chain, trimmed_len,
    trim_filter_chain, validate_audio_trim, AudioMixSpec, Ducking, Loudnorm, LoudnormMeasured, MixWindow,
};
use crate::jobs::{AudioOptions, AudioTrim, MixOptions};
use crate::preview::{bgm_phase, window_audio_args};

const AUDIO_DURATION: f64 = 1850.25;

/// Khối JSON loudnorm in ra ở lượt đo (stderr của ffmpeg).
const LOUDNORM_STDERR: &str = "[Parsed_loudnorm_0 @ 0x55d5a1a2b4c0] \n{\n\t\"input_i\" : \"-19.53\",\n\t\"input_tp\" : \"-2.00\",\n\t\"input_lra\" : \"7.21\",\n\t\"input_thresh\" : \"-30.15\",\n\t\"output_i\" : \"-16.00\",\n\t\"output_tp\" : \"-1.50\",\n\t\"output_lra\" : \"11.00\",\n\t\"output_thresh\" : \"-26.32\",\n\t\"normalization_type\" : \"dynamic\",\n\t\"target_offset\" : \"0.46\"\n}\n";

fn mix(
    bgm_volume: f64,
    ducking: bool,
    loudnorm: bool,
    loudnorm_i: f64,
    precise: bool,
) -> MixOptions {
    MixOptions {
        bgm_volume,
        ducking,
        loudnorm,
        loudnorm_i,
        loudnorm_precise: precise,
        ..MixOptions::default()
    }
}

fn spec_of(m: &MixOptions, has_bgm: bool, radio_volume_pct: f64, measured: Option<LoudnormMeasured>) -> AudioMixSpec {
    m.mix_spec(has_bgm, radio_volume_pct, AUDIO_DURATION, measured)
}

/// Ghi cờ của đặc tả trộn (struct không có Serialize) cho dễ đọc diff.
fn flags(s: &AudioMixSpec) -> Value {
    json!([
        s.radio_volume_pct,
        s.bgm_volume_pct,
        s.ducking.map(|d| [d.threshold_db, d.ratio, d.attack_ms, d.release_ms]),
        s.loudnorm.map(|l| [Some(l.target_i), l.measured.map(|m| m.input_i)]),
        s.duration,
        s.window.map(|w| json!([w.start, w.len, w.bgm_offset])),
    ])
}

pub(crate) fn cases() -> Vec<Value> {
    let mut out = Vec::new();

    // 1. MP3 (preset "Tách âm thanh").
    for (name, o, max) in [
        ("mac-dinh", AudioOptions::default(), None),
        ("fade-3s", AudioOptions { fade_out: 3.0, ..AudioOptions::default() }, None),
        ("am-luong-80", AudioOptions { volume: 80.0, ..AudioOptions::default() }, None),
        ("fade-5s-am-luong-150", AudioOptions { fade_out: 5.0, volume: 150.0, ..AudioOptions::default() }, None),
        ("gioi-han-90s", AudioOptions::default(), Some(90)),
        ("gioi-han-0-khong-gioi-han", AudioOptions::default(), Some(0)),
    ] {
        out.push(args(
            format!("mp3/{name}"),
            build_mp3_args(p("work/audio_mix.wav"), p("work/radio_audio_only.mp3"), AUDIO_DURATION, max, &o),
        ));
    }

    // 2. Ghép nhiều file audio + trim.
    let inputs: Vec<PathBuf> = ["work/up_01.mp3", "work/up_02.m4a", "work/up_03.wav"].iter().map(PathBuf::from).collect();
    let durations = [125.5, 300.0, 42.25];
    let t0 = AudioTrim { index: 0, start: 5.0, end: 20.0 };
    let t2 = AudioTrim { index: 2, start: 0.0, end: 10.0 };
    let merge_sets: Vec<(&str, Vec<AudioTrim>)> = vec![
        ("khong-trim", vec![]),
        ("trim-file-1", vec![t0]),
        ("trim-file-1-va-3", vec![t0, t2]),
        ("trim-nguyen-file-2", vec![AudioTrim { index: 1, start: 0.0, end: 300.0 }]),
    ];
    for (name, trims) in &merge_sets {
        out.push(args(
            format!("merge/{name}"),
            build_audio_merge_args(&inputs, trims, &durations, p("work/audio_merged.m4a")),
        ));
    }
    for (name, trim, dur) in [
        ("khong-trim", None, 125.5),
        ("trim-giua-file", Some(AudioTrim { index: 0, start: 5.0, end: 20.0 }), 125.5),
        ("trim-tu-dau", Some(AudioTrim { index: 0, start: 0.0, end: 20.0 }), 125.5),
        ("trim-den-cuoi", Some(AudioTrim { index: 0, start: 5.0, end: 125.5 }), 125.5),
        ("trim-nap-vao-dau-file", Some(AudioTrim { index: 0, start: -0.02, end: 20.0 }), 125.5),
    ] {
        out.push(text(format!("trim-filter/{name}"), trim_filter_chain(trim.as_ref(), dur)));
    }
    let trims = vec![t0, t2];
    for (name, idx, dur) in [("file-1", 0, 125.5), ("file-2-khong-trim", 1, 300.0), ("file-3", 2, 42.25)] {
        out.push(value(format!("trimmed-len/{name}"), json!(trimmed_len(&trims, idx, dur))));
    }
    let show = |r: Result<Vec<AudioTrim>, String>| match r {
        Ok(v) => json!(v.iter().map(|t| format!("{}:[{},{}]", t.index, t.start, t.end)).collect::<Vec<_>>()),
        Err(e) => json!(format!("Err: {e}")),
    };
    let check_sets: Vec<(&str, Vec<AudioTrim>)> = vec![
        ("hop-le", vec![t0, t2]),
        ("file-khong-co", vec![AudioTrim { index: 3, start: 0.0, end: 5.0 }]),
        ("trim-2-lan", vec![t0, AudioTrim { index: 0, start: 1.0, end: 2.0 }]),
        ("ngoai-file", vec![AudioTrim { index: 0, start: 5.0, end: 999.0 }]),
        ("start-lon-hon-end", vec![AudioTrim { index: 0, start: 20.0, end: 5.0 }]),
        ("qua-ngan", vec![AudioTrim { index: 0, start: 5.0, end: 6.0 }]),
        ("nap-vao-mep", vec![AudioTrim { index: 0, start: -0.02, end: 125.6 }]),
    ];
    for (name, trims) in &check_sets {
        out.push(value(format!("validate-audio-trim/{name}"), show(validate_audio_trim(trims, &durations))));
    }

    // 3. Chuỗi filter âm thanh.
    for v in [100.0, 80.0, 150.0] {
        out.push(text(format!("radio-chain/am-luong-{v}"), radio_filter_chain(v)));
    }
    out.push(text("bgm-chain/co-ban", bgm_filter_chain(15.0, AUDIO_DURATION)));
    for (name, vol, dur, fade_in) in [
        ("fade-in", 15.0, 100.0, true),
        ("khong-fade-in", 15.0, 100.0, false),
        ("am-luong-40", 40.0, 12.5, true),
    ] {
        out.push(text(format!("bgm-filters/{name}"), bgm_filters(vol, dur, fade_in)));
    }
    for (name, vol, offset, remaining, fade_in) in [
        ("cua-so-thuong", 15.0, 120.0, 10.0, false),
        ("tu-dau-bai-nhac", 15.0, 0.0, 10.0, true),
        ("nhac-ngan-hon-cua-so", 30.0, 195.0, 10.0, false),
    ] {
        out.push(text(format!("bgm-window/{name}"), bgm_window_chain(vol, offset, remaining, fade_in)));
    }
    for (name, d) in [
        ("mac-dinh", Ducking { threshold_db: -30.0, ratio: 4.0, attack_ms: 20.0, release_ms: 300.0 }),
        ("nghiem", Ducking { threshold_db: -18.0, ratio: 8.0, attack_ms: 5.0, release_ms: 1000.0 }),
    ] {
        out.push(text(format!("ducking/{name}"), ducking_filter(&d)));
    }
    let measured = parse_loudnorm_measure(LOUDNORM_STDERR);
    for (name, l, print_json) in [
        ("mot-luot", Loudnorm { target_i: -16.0, measured: None }, false),
        ("hai-luot", Loudnorm { target_i: -16.0, measured }, true),
        ("luot-do", Loudnorm { target_i: -14.0, measured: None }, true),
    ] {
        out.push(text(format!("loudnorm/{name}"), loudnorm_filter(&l, print_json)));
    }
    // `powf` có thể lệch chữ số cuối giữa các lần biên dịch/nền tảng → ghi
    // 6 số lẻ (đủ để phát hiện sai công thức, không bắt nhiễu ulp).
    for db in [-60.0, -20.0, -6.0, -0.1, 0.0, 6.0] {
        out.push(text(format!("db-sang-tuyen-tinh/{db}"), format!("{:.6}", db_to_linear(db))));
    }

    // 4. Trộn nhạc nền + ducking + loudnorm.
    let radio = p("work/audio_merged.m4a");
    let bgm = p("work/bgm.mp3");
    let o = p("work/audio_mix.wav");
    let combos: [(&str, MixOptions, bool); 9] = [
        ("khong-nhac-nen", mix(15.0, false, false, -16.0, false), false),
        ("nhac-nen", mix(15.0, false, false, -16.0, false), true),
        ("nhac-nen-am-luong-0", mix(0.0, true, true, -16.0, true), true),
        ("nhac-nen-ducking", mix(15.0, true, false, -16.0, false), true),
        ("nhac-nen-loudnorm", mix(15.0, false, true, -16.0, false), true),
        ("nhac-nen-loudnorm-chinh-xac-luot-1", mix(15.0, false, true, -14.0, true), true),
        ("nhac-nen-loudnorm-chinh-xac-luot-2", mix(15.0, false, true, -14.0, true), true),
        ("khong-nhac-nen-loudnorm", mix(15.0, true, true, -16.0, false), false),
        ("tat-ca", mix(35.0, true, true, -23.0, true), true),
    ];
    for (name, m, has_bgm) in &combos {
        let spec = if *name == "nhac-nen-loudnorm-chinh-xac-luot-2" || *name == "tat-ca" {
            spec_of(m, *has_bgm, 100.0, measured)
        } else {
            spec_of(m, *has_bgm, 100.0, None)
        };
        out.push(value(format!("mix-spec/{name}"), flags(&spec)));
        out.push(text(format!("mix-filter/{name}"), audio_mix_filter_complex(&spec, false)));
        out.push(text(format!("mix-filter-do/{name}"), audio_mix_filter_complex(&spec, true)));
        out.push(args(
            format!("mix-args/{name}"),
            build_audio_mix_args(radio, (*has_bgm).then_some(bgm), o, &spec),
        ));
        out.push(args(
            format!("mix-do-args/{name}"),
            build_audio_mix_measure_args(radio, (*has_bgm).then_some(bgm), &spec),
        ));
        out.push(value(format!("mix-duration/{name}"), json!(mix_duration(&spec))));
    }
    // Radio to hơn trước khi trộn (ducking/loudnorm thấy đúng mức radio).
    {
        let spec = spec_of(&mix(15.0, true, true, -16.0, false), true, 80.0, None);
        out.push(text("mix-filter/radio-80", audio_mix_filter_complex(&spec, false)));
    }
    // Bản xem thử 10 giây: chỉ trộn một cửa sổ của radio, nhạc nền dời pha.
    {
        let base = spec_of(&mix(15.0, true, true, -16.0, false), true, 100.0, None);
        for (name, start, len, off) in [
            ("giay-30", 30.0, 10.0, Some(bgm_phase(200.0, 30.0))),
            ("tu-dau", 0.0, 10.0, None),
            ("chan-cuoi", 1845.25, 5.0, Some(184.0)),
        ] {
            let spec = AudioMixSpec { window: Some(MixWindow { start, len, bgm_offset: off }), ..base };
            out.push(value(format!("mix-window-spec/{name}"), flags(&spec)));
            out.push(text(format!("mix-window-filter/{name}"), audio_mix_filter_complex(&spec, false)));
            out.push(args(format!("mix-window-args/{name}"), build_audio_mix_args(radio, Some(bgm), o, &spec)));
        }
    }
    out.push(args(
        "window-audio/args",
        window_audio_args(p("work/audio_merged.m4a"), p("work/window.wav"), 30.0, 10.0),
    ));
    for (name, len, start) in [("nhac-dai", 200.0, 30.0), ("tu-dau", 200.0, 0.0), ("nhac-ngan", 8.0, 30.0)] {
        out.push(value(format!("bgm-phase/{name}"), json!(bgm_phase(len, start))));
    }

    out
}
