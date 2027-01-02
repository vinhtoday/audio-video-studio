//! Test audio: trim/ghép file, nhạc nền + ducking + loudnorm, đọc kết quả
//! đo loudnorm (nguyên văn từ `ffmpeg.rs`).


use super::*;

use std::path::{Path, PathBuf};

use crate::jobs::{AudioOptions, AudioTrim};

// ==== B4: trim audio =====================================================

fn trim(index: usize, start: f64, end: f64) -> AudioTrim {
    AudioTrim { index, start, end }
}

#[test]
fn trim_filter_chain_without_trim_is_empty() {
    assert_eq!(trim_filter_chain(None, 25.0), "");
}

#[test]
fn trim_filter_chain_full_range_has_no_fade() {
    // Trim đúng toàn file (0 → duration): không fade vì sát cả hai mép.
    assert_eq!(trim_filter_chain(Some(&trim(0, 0.0, 25.0)), 25.0), "atrim=start=0.000:end=25.000,asetpts=PTS-STARTPTS");
    // Sát mép trong 0.1s cũng coi là ở mép.
    assert_eq!(
        trim_filter_chain(Some(&trim(0, 0.05, 24.95)), 25.0),
        "atrim=start=0.050:end=24.950,asetpts=PTS-STARTPTS"
    );
}

#[test]
fn trim_filter_chain_inner_trim_fades_both_ends() {
    assert_eq!(
        trim_filter_chain(Some(&trim(0, 5.0, 17.0)), 25.0),
        "atrim=start=5.000:end=17.000,asetpts=PTS-STARTPTS,afade=t=in:st=0:d=0.150,afade=t=out:st=11.700:d=0.300"
    );
}

#[test]
fn trim_filter_chain_skips_fade_at_file_edges() {
    // Cắt ở đầu file (start = 0) → không fade-in, nhưng có fade-out.
    assert_eq!(
        trim_filter_chain(Some(&trim(0, 0.0, 12.0)), 25.0),
        "atrim=start=0.000:end=12.000,asetpts=PTS-STARTPTS,afade=t=out:st=11.700:d=0.300"
    );
    // Cắt ở cuối file (end = duration) → có fade-in, không fade-out.
    assert_eq!(
        trim_filter_chain(Some(&trim(0, 13.0, 25.0)), 25.0),
        "atrim=start=13.000:end=25.000,asetpts=PTS-STARTPTS,afade=t=in:st=0:d=0.150"
    );
}

#[test]
fn trimmed_len_uses_trim_only_for_matching_index() {
    let trims = vec![trim(1, 5.0, 17.0), trim(0, 2.0, 3.0)];
    assert_eq!(trimmed_len(&trims, 0, 25.0), 1.0);
    assert_eq!(trimmed_len(&trims, 1, 25.0), 12.0);
    assert_eq!(trimmed_len(&trims, 2, 30.0), 30.0, "không trim → trọn file");
    assert_eq!(trimmed_len(&[], 0, 25.0), 25.0);
}

#[test]
fn audio_merge_single_file_with_trim_maps_a0_without_concat() {
    let args = build_audio_merge_args(
        &[PathBuf::from("/w/a.wav")],
        &[trim(0, 5.0, 17.0)],
        &[25.0],
        Path::new("/w/audio_merged.m4a"),
    );
    assert_eq!(args.iter().filter(|a| *a == "-i").count(), 1);
    let fc = args.iter().position(|a| a == "-filter_complex").unwrap();
    assert_eq!(
        args[fc + 1],
        "[0:a]aresample=44100,aformat=channel_layouts=stereo,atrim=start=5.000:end=17.000,asetpts=PTS-STARTPTS,afade=t=in:st=0:d=0.150,afade=t=out:st=11.700:d=0.300[a0]"
    );
    let m = args.iter().position(|a| a == "-map").unwrap();
    assert_eq!(args[m + 1], "[a0]");
    assert!(args.join(" ").contains("-c:a aac -b:a 192k"));
    assert_eq!(args.last().unwrap(), "/w/audio_merged.m4a");
}

#[test]
fn audio_merge_two_files_different_trims_each_in_own_chain() {
    let args = build_audio_merge_args(
        &[PathBuf::from("/w/a.wav"), PathBuf::from("/w/b.mp3")],
        &[trim(1, 2.0, 10.0), trim(0, 0.8, 15.0)],
        &[24.8, 40.0],
        Path::new("/w/audio_merged.m4a"),
    );
    assert_eq!(args.iter().filter(|a| *a == "-i").count(), 2);
    let fc = args.iter().position(|a| a == "-filter_complex").unwrap();
    let f = &args[fc + 1];
    // File 0: trim 0.8–15 của file dài 24.8 → fade cả hai đầu (fade-out từ 14.2 - 0.3 = 13.9).
    assert!(f.contains("[0:a]aresample=44100,aformat=channel_layouts=stereo,atrim=start=0.800:end=15.000,asetpts=PTS-STARTPTS,afade=t=in:st=0:d=0.150,afade=t=out:st=13.900:d=0.300[a0];"), "{f}");
    // File 1: trim 2–10 của file dài 40 → fade cả hai đầu.
    assert!(f.contains("[1:a]aresample=44100,aformat=channel_layouts=stereo,atrim=start=2.000:end=10.000,asetpts=PTS-STARTPTS,afade=t=in:st=0:d=0.150,afade=t=out:st=7.700:d=0.300[a1];"), "{f}");
    assert!(f.ends_with("[a0][a1]concat=n=2:v=0:a=1[aout]"), "{f}");
    let m = args.iter().position(|a| a == "-map").unwrap();
    assert_eq!(args[m + 1], "[aout]");
    // Độ dài sau trim của từng file.
    assert!((trimmed_len(&[trim(1, 2.0, 10.0), trim(0, 0.8, 15.0)], 0, 24.8) - 14.2).abs() < 1e-9);
    assert!((trimmed_len(&[trim(1, 2.0, 10.0), trim(0, 0.8, 15.0)], 1, 40.0) - 8.0).abs() < 1e-9);
}

#[test]
fn audio_merge_two_files_without_trim_keeps_legacy_concat() {
    let args = build_audio_merge_args(
        &[PathBuf::from("/w/a.wav"), PathBuf::from("/w/b.mp3")],
        &[],
        &[10.0, 20.0],
        Path::new("/w/out.m4a"),
    );
    let fc = args.iter().position(|a| a == "-filter_complex").unwrap();
    assert_eq!(
        args[fc + 1],
        "[0:a]aresample=44100,aformat=channel_layouts=stereo[a0];[1:a]aresample=44100,aformat=channel_layouts=stereo[a1];[a0][a1]concat=n=2:v=0:a=1[aout]"
    );
}

#[test]
fn validate_audio_trim_accepts_and_clamps_to_file() {
    let ok = validate_audio_trim(&[trim(0, 5.0, 17.0), trim(1, 0.0, 3.5)], &[25.0, 40.0]).unwrap();
    assert_eq!(ok, vec![trim(0, 5.0, 17.0), trim(1, 0.0, 3.5)]);
    // end vượt quá file 0.03s (dung sai) → kẹp về đúng duration.
    let clamped = validate_audio_trim(&[trim(0, 5.0, 25.03)], &[25.0]).unwrap();
    assert_eq!(clamped, vec![trim(0, 5.0, 25.0)]);
    // Đoạn đúng 1 giây là hợp lệ.
    assert!(validate_audio_trim(&[trim(0, 0.0, 1.0)], &[25.0]).is_ok());
}

#[test]
fn validate_audio_trim_rejects_clear_errors() {
    assert!(validate_audio_trim(&[trim(2, 0.0, 5.0)], &[25.0, 30.0])
        .unwrap_err()
        .contains("không có file audio thứ 3"));
    assert!(validate_audio_trim(&[trim(0, 0.0, 5.0), trim(0, 6.0, 9.0)], &[25.0])
        .unwrap_err()
        .contains("trim 2 lần"));
    assert!(validate_audio_trim(&[trim(0, 12.0, 12.0)], &[25.0]).unwrap_err().contains("phải nhỏ hơn end"));
    assert!(validate_audio_trim(&[trim(0, 12.0, 11.0)], &[25.0]).unwrap_err().contains("phải nhỏ hơn end"));
    assert!(validate_audio_trim(&[trim(0, 5.0, 5.5)], &[25.0]).unwrap_err().contains("tối thiểu 1 giây"));
    assert!(validate_audio_trim(&[trim(0, -1.0, 5.0)], &[25.0]).unwrap_err().contains("nằm ngoài file"));
    assert!(validate_audio_trim(&[trim(0, 5.0, 30.0)], &[25.0]).unwrap_err().contains("nằm ngoài file"));
    assert!(validate_audio_trim(&[trim(0, f64::NAN, 5.0)], &[25.0]).unwrap_err().contains("số giây hợp lệ"));
}

fn duck() -> Ducking {
    Ducking { threshold_db: -26.0, ratio: 6.0, attack_ms: 20.0, release_ms: 400.0 }
}

fn measured() -> LoudnormMeasured {
    LoudnormMeasured { input_i: -20.1, input_tp: -2.3, input_lra: 7.0, input_thresh: -30.2, target_offset: 0.3 }
}

#[test]
fn mix_needed_only_with_bgm_or_loudnorm() {
    let base = AudioMixSpec { radio_volume_pct: 100.0, bgm_volume_pct: None, ducking: None, loudnorm: None, duration: 20.0, window: None };
    assert!(!base.needed(), "không bgm, không loudnorm → không cần bước trộn");
    assert!(AudioMixSpec { bgm_volume_pct: Some(15.0), ..base }.needed());
    assert!(AudioMixSpec { loudnorm: Some(Loudnorm { target_i: -14.0, measured: None }), ..base }.needed());
    // Ducking mà không có nhạc nền → không tạo bước trộn (không có gì để hạ).
    assert!(!AudioMixSpec { ducking: Some(duck()), ..base }.needed());
}

#[test]
fn radio_chain_resamples_to_stereo_and_applies_volume() {
    assert_eq!(radio_filter_chain(100.0), "aresample=44100,aformat=channel_layouts=stereo");
    assert_eq!(radio_filter_chain(50.0), "aresample=44100,aformat=channel_layouts=stereo,volume=0.5000");
    assert_eq!(radio_filter_chain(0.0), "aresample=44100,aformat=channel_layouts=stereo,volume=0.0000");
    assert_eq!(radio_filter_chain(175.0), "aresample=44100,aformat=channel_layouts=stereo,volume=1.7500");
}

#[test]
fn bgm_chain_fades_at_absolute_times_and_clamps_to_short_radio() {
    assert_eq!(
        bgm_filter_chain(15.0, 20.0),
        "[1:a]aresample=44100,aformat=channel_layouts=stereo,volume=0.1500,afade=t=in:st=0:d=1.000,afade=t=out:st=18.000:d=2.000[bgm]"
    );
    // Radio 1.5s: fade-in 1s, fade-out 1.5s (không quá file) từ 0s.
    assert_eq!(
        bgm_filter_chain(15.0, 1.5),
        "[1:a]aresample=44100,aformat=channel_layouts=stereo,volume=0.1500,afade=t=in:st=0:d=1.000,afade=t=out:st=0.000:d=1.500[bgm]"
    );
    // Radio 0.5s: cả hai fade co bằng 0.5s.
    assert!(bgm_filter_chain(15.0, 0.5).contains("afade=t=in:st=0:d=0.500,afade=t=out:st=0.000:d=0.500[bgm]"));
    // 0% → volume=0 (im lặng hoàn toàn, vẫn giữ nhánh để graph ổn định).
    assert!(bgm_filter_chain(0.0, 20.0).contains("volume=0.0000,"));
}

#[test]
fn ducking_filter_uses_linear_threshold_and_units() {
    // -26 dB → 10^(-26/20) = 0.05012 → "0.0501".
    assert!((db_to_linear(-26.0) - 0.050119).abs() < 1e-5);
    assert_eq!(db_to_linear(0.0), 1.0);
    assert_eq!(
        ducking_filter(&duck()),
        "sidechaincompress=threshold=0.0501:ratio=6.000:attack=20.0:release=400.0"
    );
    assert_eq!(
        ducking_filter(&Ducking { threshold_db: -18.0, ratio: 4.0, attack_ms: 5.0, release_ms: 250.0 }),
        "sidechaincompress=threshold=0.1259:ratio=4.000:attack=5.0:release=250.0"
    );
}

#[test]
fn loudnorm_filter_single_two_pass_and_measure_variants() {
    let single = Loudnorm { target_i: -14.0, measured: None };
    assert_eq!(loudnorm_filter(&single, false), "loudnorm=I=-14.0:TP=-1.5:LRA=11.0");
    // I chỉnh được (vd. -16 cho podcast), TP/LRA cố định.
    assert_eq!(loudnorm_filter(&Loudnorm { target_i: -16.0, measured: None }, false), "loudnorm=I=-16.0:TP=-1.5:LRA=11.0");
    // Lượt đo: kèm print_format=json, KHÔNG có measured/linear.
    assert_eq!(loudnorm_filter(&single, true), "loudnorm=I=-14.0:TP=-1.5:LRA=11.0:print_format=json");
    // Lượt 2: đủ 5 giá trị đo + offset + linear=true.
    let two = loudnorm_filter(&Loudnorm { target_i: -14.0, measured: Some(measured()) }, false);
    assert_eq!(
        two,
        "loudnorm=I=-14.0:TP=-1.5:LRA=11.0:measured_I=-20.10:measured_TP=-2.30:measured_LRA=7.00:measured_thresh=-30.20:offset=0.30:linear=true"
    );
}

/// Vị trí của một chuỗi con trong filter graph (để kiểm thứ tự các bước).
fn pos(hay: &str, needle: &str) -> usize {
    hay.find(needle).unwrap_or_else(|| panic!("thiếu \"{needle}\" trong:\n{hay}"))
}

/// Test tổ hợp: có/không bgm × ducking × loudnorm (không/1 lượt/2 lượt) ×
/// trim × mono/stereo. Mỗi tổ hợp dựng ĐỦ chuỗi lệnh của pipeline
/// (ghép+trim → đo → trộn → pass cuối video + MP3) rồi kiểm thứ tự và
/// tính chất bắt buộc. Mono/stereo không đổi lệnh (aformat chuẩn hoá ở
/// đầu mỗi nhánh) — test xác nhận điều đó tường minh.
#[test]
fn mix_combinations_build_consistent_pipeline() {
    #[derive(Clone, Copy, PartialEq)]
    enum Ln {
        None,
        Single,
        TwoPass,
    }
    let mut combos = 0usize;
    // Duyệt đầy đủ 2×2×3×2×2 = 48 tổ hợp.
    for has_bgm in [false, true] {
        for has_duck in [false, true] {
            for ln in [Ln::None, Ln::Single, Ln::TwoPass] {
                for has_trim in [false, true] {
                    for mono in [false, true] {
                        combos += 1;
                        let src = Path::new(if mono { "/in/mono.wav" } else { "/in/stereo.m4a" });
                        let bgm = Path::new("/in/bgm.mp3");
                        let merged = Path::new("/job/audio_merged.m4a");
                        let radio: &Path = if has_trim {
                            // Bước [0]: 1 file có trim → vẫn qua merge (atrim).
                            let m = build_audio_merge_args(&[src.to_path_buf()], &[AudioTrim { index: 0, start: 2.0, end: 18.0 }], &[20.0], merged);
                            let ms = m.join(" ");
                            let f = pos(&ms, "-filter_complex");
                            assert!(ms[f..].contains("atrim=start=2.000:end=18.000"), "{ms}");
                            merged
                        } else {
                            src
                        };
                        let mix = Path::new("/job/audio_mix.wav");
                        let ducking = (has_bgm && has_duck).then(duck);
                        let loud = match ln {
                            Ln::None => None,
                            Ln::Single => Some(Loudnorm { target_i: -14.0, measured: None }),
                            Ln::TwoPass => Some(Loudnorm { target_i: -14.0, measured: Some(measured()) }),
                        };
                        let spec = AudioMixSpec {
                            radio_volume_pct: 80.0,
                            bgm_volume_pct: has_bgm.then_some(15.0),
                            ducking,
                            loudnorm: loud,
                            duration: 16.0,
                            window: None,
                        };
                        if !spec.needed() {
                            // Không nhạc nền, không loudnorm → pipeline GIỮ đường cũ:
                            // pass cuối đọc thẳng radio (đã ghép/trim) và áp volume ở đó.
                            assert!(!has_bgm && ln == Ln::None);
                            let audio_opts = AudioOptions { volume: 80.0, fade_out: 0.0, fast_mode: false, quality: "fast".into(), encoder: Default::default() };
                            let overlay = crate::textover::OverlaySpec::default();
                            let fin = build_final_args(Path::new("/job/chain.mp4"), radio, Path::new("/job/out.mp4"), 16.0, None, &audio_opts, &overlay, None);
                            assert!(fin.join(" ").contains("-af volume=0.8000"), "{fin:?}");
                            continue;
                        }

                        // --- lượt đo (chỉ chế độ chính xác) ---
                        if ln == Ln::TwoPass {
                            let meas = build_audio_mix_measure_args(radio, has_bgm.then_some(bgm), &spec);
                            let j = meas.join(" ");
                            assert!(j.starts_with("-hide_banner -loglevel info "), "đo phải dùng loglevel info để in JSON: {j}");
                            assert!(j.contains("print_format=json"), "{j}");
                            assert!(!j.contains("linear=true"), "lượt đo chưa có số đo: {j}");
                            assert!(j.ends_with("-map [aout] -t 16.000000 -f null -"), "{j}");
                            assert_eq!(meas.iter().filter(|a| *a == "-i").count(), if has_bgm { 2 } else { 1 }, "{j}");
                        }

                        // --- lượt áp dụng ---
                        let args = build_audio_mix_args(radio, has_bgm.then_some(bgm), mix, &spec);
                        let j = args.join(" ");
                        let f = args.iter().position(|a| a == "-filter_complex").expect("có -filter_complex");
                        let graph = args[f + 1].clone();
                        // Đầu vào: radio là input 0; bgm là input 1 với -stream_loop -1 TRƯỚC -i.
                        assert!(j.starts_with(&format!("-hide_banner -loglevel error -i {} ", radio.display())), "{j}");
                        assert_eq!(j.contains(&format!("-stream_loop -1 -i {} ", bgm.display())), has_bgm, "{j}");
                        assert_eq!(args.iter().filter(|a| *a == "-i").count(), if has_bgm { 2 } else { 1 }, "{j}");
                        // Nhánh radio: luôn stereo 44,1k + volume 80% (đứng TRƯỚC asplit/amix).
                        let radio_prefix = "[0:a]aresample=44100,aformat=channel_layouts=stereo,volume=0.8000[";
                        assert!(graph.starts_with(radio_prefix), "{graph}");
                        // Nhánh nhạc nền chỉ khi có bgm; fade theo thời điểm tuyệt đối.
                        let bgm_branch = "[1:a]aresample=44100,aformat=channel_layouts=stereo,volume=0.1500,afade=t=in:st=0:d=1.000,afade=t=out:st=14.000:d=2.000[bgm]";
                        assert_eq!(graph.contains(bgm_branch), has_bgm, "{graph}");
                        assert_eq!(graph.contains("asplit=2[rmix][rkey]"), has_bgm && has_duck, "{graph}");
                        assert_eq!(graph.contains("sidechaincompress=threshold=0.0501:ratio=6.000:attack=20.0:release=400.0"), has_bgm && has_duck, "{graph}");
                        assert_eq!(graph.contains("amix=inputs=2:duration=first:normalize=0"), has_bgm, "{graph}");
                        assert_eq!(graph.contains("loudnorm=I=-14.0:TP=-1.5:LRA=11.0"), ln != Ln::None, "{graph}");
                        assert_eq!(graph.contains("linear=true"), ln == Ln::TwoPass, "{graph}");
                        assert!(!graph.contains("print_format"), "lượt áp dụng không in JSON: {graph}");
                        // Thứ tự các bước: radio → (nhạc nền → ducking → amix) → loudnorm → aresample.
                        let p_radio = pos(&graph, "[0:a]");
                        if has_bgm {
                            let p_bgm = pos(&graph, "[1:a]");
                            assert!(p_radio < p_bgm, "{graph}");
                            if has_duck {
                                let p_sc = pos(&graph, "sidechaincompress");
                                assert!(p_bgm < p_sc, "{graph}");
                                assert!(graph.contains("[bgm][rkey]sidechaincompress"), "sidechain = radio: {graph}");
                                assert!(graph.contains("[rmix][music]amix"), "{graph}");
                            } else {
                                assert!(graph.contains("[radio][bgm]amix"), "{graph}");
                            }
                            let p_amix = pos(&graph, "amix=");
                            assert!(p_bgm < p_amix, "{graph}");
                            if ln != Ln::None {
                                assert!(p_amix < pos(&graph, "loudnorm"), "{graph}");
                            }
                        } else {
                            assert!(!graph.contains("[1:a]") && !graph.contains("amix"), "{graph}");
                            // Không bgm: loudnorm (nếu có) đọc thẳng radio.
                            if ln != Ln::None {
                                assert!(graph.contains("volume=0.8000[mix];[mix]loudnorm"), "{graph}");
                            }
                        }
                        // Kết thúc graph luôn [aout], stereo: loudnorm đi kèm aresample 44,1k.
                        assert!(graph.ends_with("[aout]"), "{graph}");
                        assert_eq!(graph.contains(",aresample=44100[aout]"), ln != Ln::None, "{graph}");
                        // Output: map [aout], WAV 16-bit, stereo, cắt đúng độ dài radio, ghi ra mix.
                        assert!(j.ends_with(&format!("-map [aout] -t 16.000000 -c:a pcm_s16le -ac 2 -y {}", mix.display())), "{j}");

                        // --- pass cuối đọc bản trộn với volume 100 (đã áp ở bước trộn) ---
                        let audio_opts = AudioOptions { volume: 100.0, fade_out: 0.0, fast_mode: false, quality: "fast".into(), encoder: Default::default() };
                        let overlay = crate::textover::OverlaySpec::default();
                        let fin = build_final_args(Path::new("/job/chain.mp4"), mix, Path::new("/job/out.mp4"), 16.0, None, &audio_opts, &overlay, None);
                        let fj = fin.join(" ");
                        assert!(fj.contains(&format!("-i {} -map 0:v:0 -map 1:a:0", mix.display())), "{fj}");
                        assert!(fj.contains("-map 1:a:0") && fj.contains("-c:a aac"), "{fj}");
                        assert!(!fj.contains("volume="), "volume radio chỉ áp MỘT lần (ở bước trộn): {fj}");
                        assert!(fj.contains("-ac 2 -t 16.000000"), "{fj}");
                        let mp3 = build_mp3_args(mix, Path::new("/job/out.mp3"), 16.0, None, &audio_opts);
                        let mj = mp3.join(" ");
                        assert!(mj.contains("-map 0:a:0 -c:a libmp3lame -b:a 320k -ar 44100 -ac 2 -t 16.000000"), "{mj}");
                        assert!(!mj.contains("volume="), "{mj}");
                    }
                }
            }
        }
    }
    assert_eq!(combos, 48);
}

#[test]
fn mix_without_bgm_without_loudnorm_is_still_well_formed() {
    // Trường hợp biên (pipeline không gọi) vẫn ra graph hợp lệ: radio thẳng [aout].
    let spec = AudioMixSpec { radio_volume_pct: 100.0, bgm_volume_pct: None, ducking: None, loudnorm: None, duration: 5.0, window: None };
    assert_eq!(audio_mix_filter_complex(&spec, false), "[0:a]aresample=44100,aformat=channel_layouts=stereo[aout]");
    // Ducking khai báo nhưng không có bgm → bỏ qua, không tạo sidechain.
    let spec2 = AudioMixSpec { ducking: Some(duck()), ..spec };
    let g = audio_mix_filter_complex(&spec2, false);
    assert!(!g.contains("sidechaincompress") && !g.contains("asplit"), "{g}");
}

/// C3 cửa sổ trộn: radio đọc đúng đoạn, nhạc nền dời pha bằng atrim,
/// không fade-in giữa bài, `-t` = độ dài cửa sổ.
#[test]
fn mix_window_doc_doan_va_doi_pha_nhac_nen() {
    let radio = Path::new("/job/radio.wav");
    let bgm = Path::new("/job/bgm.mp3");
    let base = AudioMixSpec {
        radio_volume_pct: 100.0,
        bgm_volume_pct: Some(20.0),
        ducking: None,
        loudnorm: None,
        duration: 600.0,
        window: None,
    };
    let spec = AudioMixSpec { window: Some(MixWindow { start: 125.0, len: 10.0, bgm_offset: Some(65.0) }), ..base };
    let args = build_audio_mix_args(radio, Some(bgm), Path::new("/job/mix.wav"), &spec);
    let s = args.join(" ");
    assert!(
        s.starts_with("-hide_banner -loglevel error -ss 125.000 -t 10.000 -i /job/radio.wav -stream_loop -1 -i /job/bgm.mp3"),
        "{s}"
    );
    let fc = args.iter().position(|a| a == "-filter_complex").expect("thiếu filter_complex");
    // Giữa bài: không fade-in; fade-out vẫn đặt theo mốc cuối bài (còn 475s →
    // st = 473) nên nằm ngoài `-t 10` và không chạm vào bản xem thử.
    assert_eq!(
        args[fc + 1],
        "[0:a]aresample=44100,aformat=channel_layouts=stereo[radio];\
             [1:a]atrim=start=65.000,asetpts=PTS-STARTPTS,aresample=44100,aformat=channel_layouts=stereo,volume=0.2000,afade=t=out:st=473.000:d=2.000[bgm];\
             [radio][bgm]amix=inputs=2:duration=first:normalize=0[aout]"
    );
    assert!(s.contains(" -t 10.000000 -c:a pcm_s16le"), "{s}");
    // Cửa sổ từ đầu bài → có fade-in 1s, nhạc nền từ đầu; fade-out 2s ở st = 600−2.
    let spec = AudioMixSpec { window: Some(MixWindow { start: 0.0, len: 10.0, bgm_offset: None }), ..base };
    let s = build_audio_mix_args(radio, Some(bgm), Path::new("/job/mix.wav"), &spec).join(" ");
    assert!(
        s.contains(
            "[1:a]atrim=start=0.000,asetpts=PTS-STARTPTS,aresample=44100,aformat=channel_layouts=stereo,volume=0.2000,afade=t=in:st=0:d=1.000,afade=t=out:st=598.000:d=2.000[bgm]"
        ),
        "{s}"
    );
    // Cửa sổ chạm cuối bài (còn đúng 10s) → fade-out 2s đúng chỗ (giây 8 của cửa sổ).
    let spec = AudioMixSpec {
        duration: 135.0,
        window: Some(MixWindow { start: 125.0, len: 10.0, bgm_offset: None }),
        ..base
    };
    let s = build_audio_mix_args(radio, Some(bgm), Path::new("/job/mix.wav"), &spec).join(" ");
    assert!(s.contains("afade=t=out:st=8.000:d=2.000"), "{s}");
    assert!(!s.contains("afade=t=in"), "{s}");
    // Lượt đo loudnorm cũng dùng đúng cửa sổ đó.
    let spec = AudioMixSpec { loudnorm: Some(Loudnorm { target_i: -16.0, measured: None }), ..spec };
    let s = build_audio_mix_measure_args(radio, Some(bgm), &spec).join(" ");
    assert!(s.starts_with("-hide_banner -loglevel info -ss 125.000 -t 10.000 -i /job/radio.wav"), "{s}");
    assert!(s.ends_with("-t 10.000000 -f null -"), "{s}");
    assert_eq!(mix_duration(&spec), 10.0);
    // Không cửa sổ → giữ nguyên hành vi cũ (cả bài, fade-in, -t = độ dài bài).
    let s = build_audio_mix_args(radio, Some(bgm), Path::new("/job/mix.wav"), &base).join(" ");
    assert!(s.starts_with("-hide_banner -loglevel error -i /job/radio.wav -stream_loop -1 -i /job/bgm.mp3 -filter_complex "), "{s}");
    assert!(s.contains("afade=t=in:st=0:d=1.000"), "{s}");
    assert!(s.ends_with("-t 600.000000 -c:a pcm_s16le -ac 2 -y /job/mix.wav"), "{s}");
    assert_eq!(mix_duration(&base), 600.0);
}

#[test]
fn parse_loudnorm_measure_reads_json_block_from_realistic_stderr() {
    let stderr = "[Parsed_loudnorm_0 @ 0x5621a2a1e9c0] \n\
{\n\t\"input_i\" : \"-16.06\",\n\t\"input_tp\" : \"-1.50\",\n\t\"input_lra\" : \"7.20\",\n\t\
\"input_thresh\" : \"-26.60\",\n\t\"output_i\" : \"-14.00\",\n\t\"output_tp\" : \"-1.50\",\n\t\
\"output_lra\" : \"7.20\",\n\t\"output_thresh\" : \"-26.60\",\n\t\"normalization_type\" : \"dynamic\",\n\t\
\"target_offset\" : \"0.46\"\n}\nsize=N/A time=00:00:20.00 bitrate=N/A\n";
    let m = parse_loudnorm_measure(stderr).unwrap();
    assert_eq!(m, LoudnormMeasured { input_i: -16.06, input_tp: -1.5, input_lra: 7.2, input_thresh: -26.6, target_offset: 0.46 });
    // File im lặng hoàn toàn → input_i = "-inf" → None (caller rơi về 1 lượt).
    let silent = "[Parsed_loudnorm_0 @ 0x1] \n{\n\t\"input_i\" : \"-inf\",\n\t\"input_tp\" : \"-inf\",\n\t\
\"input_lra\" : \"0.00\",\n\t\"input_thresh\" : \"-70.00\",\n\t\"target_offset\" : \"0.00\"\n}\n";
    assert!(parse_loudnorm_measure(silent).is_none());
    assert!(parse_loudnorm_measure("không có gì ở đây").is_none());
    assert!(parse_loudnorm_measure("[x] {\"input_i\": \"-1.0\"}").is_none(), "thiếu field → None");
    // "{" lạ trong metadata trước khối JSON không làm lệch điểm bắt đầu.
    let noisy = format!("Input #0, mp3, from 'a{{b.mp3'\n{stderr}");
    assert_eq!(parse_loudnorm_measure(&noisy).unwrap().input_i, -16.06);
}

#[test]
fn mix_muted_bgm_is_not_opened_and_long_wav_can_use_rf64() {
    let spec = AudioMixSpec {
        radio_volume_pct: 100.0,
        bgm_volume_pct: None,
        ducking: None,
        loudnorm: Some(Loudnorm { target_i: -14.0, measured: None }),
        duration: 25_000.0,
        window: None,
    };
    let radio = Path::new("radio.wav");
    let muted = Some(Path::new("muted.wav"));
    let args = build_audio_mix_args(radio, muted, Path::new("mix.wav"), &spec);
    assert!(args.windows(2).any(|pair| pair == ["-rf64", "auto"]));
    let measure = build_audio_mix_measure_args(radio, muted, &spec);
    for pass in [&args, &measure] {
        assert!(!pass.iter().any(|a| a == "muted.wav" || a == "-stream_loop"));
    }
}

#[test]
fn loudnorm_rejects_out_of_range_and_ignores_earlier_metadata() {
    let report = r#"{"input_i":"-15","input_tp":"-1","input_lra":"5","input_thresh":"-27","target_offset":"0"}"#;
    assert_eq!(parse_loudnorm_measure(&format!("\n{{bad}}\n{report}\nend")).unwrap().input_i, -15.0);
    for bad in ["1", "-100", "NaN", "inf"] {
        assert!(parse_loudnorm_measure(&report.replace("-15", bad)).is_none());
    }
}

#[test]
fn invalid_trim_index_and_non_finite_duration_are_rejected() {
    assert!(validate_audio_trim(&[trim(usize::MAX, 0.0, 2.0)], &[2.0]).is_err());
    assert!(validate_audio_trim(&[trim(0, 0.0, 2.0)], &[f64::NAN]).is_err());
}

#[test]
fn loudnorm_guards_short_silence_including_preview_windows() {
    let full = AudioMixSpec {
        radio_volume_pct: 100.0, bgm_volume_pct: None, ducking: None,
        loudnorm: Some(Loudnorm { target_i: -14.0, measured: None }),
        duration: 3600.0, window: None,
    };
    let preview = AudioMixSpec {
        window: Some(MixWindow { start: 3599.0, len: 1.0, bgm_offset: None }),
        ..full
    };
    assert!(!audio_mix_filter_complex(&full, false).contains("aeval"));
    assert!(!audio_mix_filter_complex(&preview, true).contains("aeval"));
    assert!(audio_mix_filter_complex(&preview, false).contains("aresample=44100,aeval="));
}

// ==== Codec trung gian của bước ghép ====================================

#[test]
fn merge_args_theo_codec_trung_gian() {
    let inputs = vec![PathBuf::from("/w/a.mp3"), PathBuf::from("/w/b.mp3")];
    // Cùng chuỗi filter cho mọi codec; chỉ phần codec + tên file đổi.
    let aac = build_audio_merge_args_with(&inputs, &[], &[30.0, 45.0], Path::new("/w/audio_merged.m4a"), "aac", 75.0);
    assert!(aac.join(" ").contains("-c:a aac -b:a 192k"));
    for (kind, out, tail) in [
        ("flac", "/w/audio_merged.flac", "-c:a flac"),
        ("wav", "/w/audio_merged.wav", "-c:a pcm_s16le"),
        ("aac", "/w/audio_merged.m4a", "-c:a aac -b:a 192k"),
    ] {
        let args = build_audio_merge_args_with(&inputs, &[], &[30.0, 45.0], Path::new(out), kind, 75.0);
        assert_eq!(args.last().unwrap(), out);
        let joined = args.join(" ");
        assert!(joined.ends_with(&format!("{tail} -y {out}")), "{joined}");
        assert_eq!(args.iter().filter(|a| *a == "-i").count(), 2);
        let fc = args.iter().position(|a| a == "-filter_complex").unwrap();
        assert_eq!(args[fc + 1], aac[fc + 1], "filter không phụ thuộc codec");
        assert!(!joined.contains("-rf64"), "dưới 4 GiB không cần RF64");
    }
    // Giá trị lạ → hành vi cũ (AAC), không chặn job vì một tuỳ chọn lạ.
    let odd = build_audio_merge_args_with(&inputs, &[], &[30.0, 45.0], Path::new("/w/x.m4a"), "ogg", 75.0);
    assert!(odd.join(" ").contains("-c:a aac -b:a 192k"));
    assert_eq!(merge_output_name("flac"), "audio_merged.flac");
    assert_eq!(merge_output_name("wav"), "audio_merged.wav");
    assert_eq!(merge_output_name("aac"), "audio_merged.m4a");
    assert_eq!(merge_output_name("lạ"), "audio_merged.m4a");
    assert_eq!(AUDIO_INTERMEDIATES, ["flac", "wav", "aac"]);
    // Ước lượng đĩa: WAV = 176 400 B/s, AAC = 24 000 B/s, FLAC lớn hơn AAC
    // nhiều (file tạm ~900 kbit/s) nhưng nhỏ hơn WAV.
    assert_eq!(intermediate_bytes_per_sec("wav"), 176_400.0);
    assert_eq!(intermediate_bytes_per_sec("aac"), 24_000.0);
    let flac = intermediate_bytes_per_sec("flac");
    assert!(flac > 100_000.0 && flac < 176_400.0, "{flac}");
    assert_eq!(intermediate_bytes_per_sec("lạ"), 24_000.0, "giá trị lạ = hành vi cũ");
}

#[test]
fn merge_wav_dai_bat_rf64() {
    let inputs = vec![PathBuf::from("/w/a.mp3")];
    // 7 giờ × 176 400 B/s > 4 GiB → WAV cần RF64; FLAC/AAC thì không.
    let seven_hours = 7.0 * 3600.0;
    let wav = build_audio_merge_args_with(&inputs, &[], &[seven_hours], Path::new("/w/audio_merged.wav"), "wav", seven_hours);
    assert!(wav.join(" ").contains("-rf64 auto"), "{wav:?}");
    let flac = build_audio_merge_args_with(&inputs, &[], &[seven_hours], Path::new("/w/audio_merged.flac"), "flac", seven_hours);
    assert!(!flac.join(" ").contains("-rf64"));
    let short = build_audio_merge_args_with(&inputs, &[], &[60.0], Path::new("/w/audio_merged.wav"), "wav", 60.0);
    assert!(!short.join(" ").contains("-rf64"));
}
