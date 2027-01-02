//! Lệnh cho audio (hàm thuần): trim/ghép file audio, trộn nhạc nền +
//! ducking + loudnorm và đọc kết quả đo loudnorm.


use std::path::{Path, PathBuf};

use anyhow::{Result};
use serde::{Deserialize, Serialize};

use crate::jobs::{AudioTrim};

/// B2: fade-in ở đầu mỗi phần chia (trừ phần đầu) — không bị "bụp".
pub(super) const CUT_FADE_IN: f64 = crate::split::CUT_FADE_IN_SEC;
/// B2: fade-out ở điểm cắt (phần không cuối) — không bị "bụp".
pub(super) const CUT_FADE_OUT: f64 = crate::split::CUT_FADE_OUT_SEC;

// ---------------------------------------------------------------------------
// B4: trim audio — atrim/asetpts (+ fade tại điểm trim) TRƯỚC khi nối
// ---------------------------------------------------------------------------

/// Fade-in tại điểm trim đầu (không áp khi trim sát đầu file gốc).
pub const TRIM_FADE_IN_SEC: f64 = 0.15;
/// Fade-out tại điểm trim cuối (không áp khi trim sát cuối file gốc).
pub const TRIM_FADE_OUT_SEC: f64 = 0.3;
/// Trim trong khoảng này tính từ mép file gốc coi là "sát mép" → không fade.
const TRIM_EDGE_EPS: f64 = 0.1;
/// Đoạn trim ngắn hơn mức này là không hợp lệ.
pub const TRIM_MIN_SEC: f64 = 1.0;
/// Dung sai khi client gửi start/end lệch nhẹ ngoài file (độ dài đo bởi
/// trình duyệt và ffprobe khác nhau vài chục ms) → tự kẹp về mép.
const TRIM_TOLERANCE: f64 = 0.05;

/// B4: chuỗi filter áp lên MỘT input audio trước khi nối. `None` (không
/// trim) → rỗng; `Some` → `atrim=start=S:end=E,asetpts=PTS-STARTPTS` + fade-in
/// 0.15s khi `start > 0.1s` và fade-out 0.3s khi `end < duration - 0.1s`
/// (không fade khi trim nằm sát đầu/cuối file gốc). `duration` = độ dài file gốc.
pub fn trim_filter_chain(trim: Option<&AudioTrim>, duration: f64) -> String {
    let Some(t) = trim else { return String::new() };
    let len = (t.end - t.start).max(0.0);
    let mut parts = vec![
        format!("atrim=start={:.3}:end={:.3}", t.start.max(0.0), t.end),
        "asetpts=PTS-STARTPTS".to_string(),
    ];
    if t.start > TRIM_EDGE_EPS {
        parts.push(format!("afade=t=in:st=0:d={:.3}", TRIM_FADE_IN_SEC.min(len / 2.0)));
    }
    if t.end < duration - TRIM_EDGE_EPS {
        let d = TRIM_FADE_OUT_SEC.min(len / 2.0);
        parts.push(format!("afade=t=out:st={:.3}:d={d:.3}", (len - d).max(0.0)));
    }
    parts.join(",")
}

/// B4: độ dài SAU trim của file thứ `index` (không có trim → trọn file).
pub fn trimmed_len(trims: &[AudioTrim], index: usize, duration: f64) -> f64 {
    trims
        .iter()
        .find(|t| t.index == index)
        .map_or(duration, |t| (t.end - t.start).max(0.0))
}

/// Dạng file trung gian của bước ghép/trim (`audio_intermediate` trong options):
/// `flac` (mặc định — không nén lại, tránh một thế hệ AAC nữa), `wav` (PCM,
/// to nhất), `aac` (cách cũ: AAC 192k rồi pass cuối nén AAC tiếp).
pub const AUDIO_INTERMEDIATES: [&str; 3] = ["flac", "wav", "aac"];

/// Dạng trung gian hợp lệ? Giá trị lạ → "aac" (hành vi cũ).
fn normalize_intermediate(raw: &str) -> &str {
    if AUDIO_INTERMEDIATES.contains(&raw) {
        raw
    } else {
        "aac"
    }
}

/// Tên file trung gian theo dạng: `audio_merged.flac` / `.wav` / `.m4a`.
pub fn merge_output_name(intermediate: &str) -> &'static str {
    match normalize_intermediate(intermediate) {
        "flac" => "audio_merged.flac",
        "wav" => "audio_merged.wav",
        _ => "audio_merged.m4a",
    }
}

/// Ước lượng byte/giây của file trung gian (cho kiểm tra chỗ trên đĩa): WAV
/// 16-bit stereo 44,1k = 176 400 B/s; AAC 192k = 24 000 B/s; FLAC ~900 kbit/s
/// (~140 000 B/s) cho nhạc + tiếng nói radio (nhiều nhiễu có thể tới ~1,4 Mbit/s
/// — đo trong scripts/e2e_audio_intermediate.py).
pub fn intermediate_bytes_per_sec(intermediate: &str) -> f64 {
    match normalize_intermediate(intermediate) {
        "flac" => 140_000.0,
        "wav" => 176_400.0,
        _ => 24_000.0,
    }
}

/// B4: args nối các file audio (có thể trim từng file) thành MỘT file — dạng
/// cũ AAC (giữ cho các lệnh không có `options`, vd bản xem điểm chia).
pub fn build_audio_merge_args(
    inputs: &[PathBuf],
    trims: &[AudioTrim],
    durations: &[f64],
    output: &Path,
) -> Vec<String> {
    let expected: f64 = (0..inputs.len()).map(|i| trimmed_len(trims, i, durations.get(i).copied().unwrap_or(0.0))).sum();
    build_audio_merge_args_with(inputs, trims, durations, output, "aac", expected)
}

/// Như [`build_audio_merge_args`] nhưng chọn codec trung gian
/// ([`AUDIO_INTERMEDIATES`]). `expected_sec` (độ dài sau trim) dùng để bật
/// RF64 cho WAV vượt 4 GiB (≈ 6,7 giờ).
pub fn build_audio_merge_args_with(
    inputs: &[PathBuf],
    trims: &[AudioTrim],
    durations: &[f64],
    output: &Path,
    intermediate: &str,
    expected_sec: f64,
) -> Vec<String> {
    let mut args: Vec<String> = vec!["-hide_banner".into(), "-loglevel".into(), "error".into()];
    for p in inputs {
        args.push("-i".into());
        args.push(p.to_string_lossy().into_owned());
    }
    let mut filter = String::new();
    for (i, _) in inputs.iter().enumerate() {
        let trim = trims.iter().find(|t| t.index == i);
        let chain = trim_filter_chain(trim, durations.get(i).copied().unwrap_or(f64::INFINITY));
        let chain = if chain.is_empty() { chain } else { format!(",{chain}") };
        filter.push_str(&format!("[{i}:a]aresample=44100,aformat=channel_layouts=stereo{chain}[a{i}];"));
    }
    let map_label = if inputs.len() > 1 {
        for i in 0..inputs.len() {
            filter.push_str(&format!("[a{i}]"));
        }
        filter.push_str(&format!("concat=n={}:v=0:a=1[aout]", inputs.len()));
        "[aout]"
    } else {
        filter.pop(); // bỏ dấu `;` cuối khi không có concat
        "[a0]"
    };
    args.push("-filter_complex".into());
    args.push(filter);
    args.push("-map".into());
    args.push(map_label.into());
    let codec: &[&str] = match normalize_intermediate(intermediate) {
        // FLAC: nén không mất dữ liệu (mặc định `-compression_level 5`), pass
        // cuối nhận đúng mẫu 44,1k stereo đã resample của bước ghép.
        "flac" => &["-c:a", "flac"],
        "wav" => &["-c:a", "pcm_s16le"],
        _ => &["-c:a", "aac", "-b:a", "192k"],
    };
    for a in codec {
        args.push((*a).into());
    }
    if normalize_intermediate(intermediate) == "wav" && expected_sec * 176_400.0 >= f64::from(u32::MAX) - 65_536.0 {
        args.push("-rf64".into());
        args.push("auto".into());
    }
    args.push("-y".into());
    args.push(output.to_string_lossy().into_owned());
    args
}

/// B4: kiểm tra `audio_trim` do client gửi; trả về danh sách đã chuẩn hoá
/// (start/end kẹp về trong file). `durations` = độ dài ffprobe từng file theo
/// thứ tự upload. Lỗi là câu tiếng Việt rõ ràng để trả 400.
pub fn validate_audio_trim(trims: &[AudioTrim], durations: &[f64]) -> Result<Vec<AudioTrim>, String> {
    let n = durations.len();
    let mut seen: Vec<usize> = Vec::new();
    let mut out = Vec::with_capacity(trims.len());
    for t in trims {
        let ord = t.index.saturating_add(1);
        if t.index >= n {
            return Err(format!(
                "audio_trim: không có file audio thứ {ord} (job chỉ có {n} file)."
            ));
        }
        if seen.contains(&t.index) {
            return Err(format!("audio_trim: file audio thứ {ord} bị khai báo trim 2 lần."));
        }
        seen.push(t.index);
        if !t.start.is_finite() || !t.end.is_finite() {
            return Err(format!(
                "audio_trim file thứ {ord}: start/end phải là số giây hợp lệ (đang start={}, end={}).",
                t.start, t.end
            ));
        }
        let dur = durations[t.index];
        if !dur.is_finite() || dur <= 0.0 {
            return Err(format!("audio_trim file thứ {ord}: thời lượng nguồn không hợp lệ."));
        }
        if t.start < -TRIM_TOLERANCE || t.end > dur + TRIM_TOLERANCE {
            return Err(format!(
                "audio_trim file thứ {ord}: khoảng [{:.2}s – {:.2}s] nằm ngoài file (file dài {:.2}s).",
                t.start, t.end, dur
            ));
        }
        let (s, e) = (t.start.max(0.0), t.end.min(dur));
        if e <= s {
            return Err(format!(
                "audio_trim file thứ {ord}: start ({:.2}s) phải nhỏ hơn end ({:.2}s).",
                t.start, t.end
            ));
        }
        if e - s < TRIM_MIN_SEC {
            return Err(format!(
                "audio_trim file thứ {ord}: đoạn trim phải dài tối thiểu {TRIM_MIN_SEC:.0} giây (đang {:.2}s).",
                e - s
            ));
        }
        out.push(AudioTrim { index: t.index, start: s, end: e });
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// C2: trộn nhạc nền + ducking + loudnorm — hàm THUẦN dựng lệnh
// ---------------------------------------------------------------------------
//
// Thứ tự chuỗi âm thanh của job (bước [0] đã có từ B4):
//   [0]  ghép + trim (build_audio_merge_args)             → audio_merged.m4a
//   [0b] TRỘN (build_audio_mix_args, MỘT lần cho cả job)  → audio_mix.wav
//        radio volume → nhạc nền (lặp/cắt, fade 1s/2s, ducking) → amix
//        → loudnorm (1 lượt, hoặc 2 lượt "chính xác": đo rồi áp dụng)
//   [4]  pass cuối (build_final_args / build_mp3_args): fade-out cuối + encode.
// Radio luôn là input 0; nhạc nền (nếu có) là input 1, lặp vô hạn bằng
// `-stream_loop -1`; `amix=duration=first` + `-t` cắt nó đúng bằng radio.
// Mọi nguồn (mono/stereo, sample rate bất kỳ) được đưa về stereo 44,1k ngay
// đầu mỗi nhánh nên kết quả trộn luôn stereo.

/// C2: fade-in nhạc nền đầu file (giây).
pub const BGM_FADE_IN_SEC: f64 = 1.0;
/// C2: fade-out nhạc nền tại cuối radio (giây).
pub const BGM_FADE_OUT_SEC: f64 = 2.0;
/// C2: true peak mục tiêu của loudnorm (dBTP) — cố định theo yêu cầu.
pub const LOUDNORM_TP: f64 = -1.5;
/// C2: khoảng động mục tiêu của loudnorm (LU) — cố định theo yêu cầu.
pub const LOUDNORM_LRA: f64 = 11.0;
/// Sample rate chuẩn của bản trộn (trùng bước ghép B4).
const MIX_SAMPLE_RATE: u32 = 44100;

/// C2: tham số ducking (`sidechaincompress`) đã kiểm tra khoảng. Threshold
/// tính bằng dB (âm so với full scale), các giá trị khác theo đúng đơn vị
/// của ffmpeg.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ducking {
    /// Ngưỡng kích hoạt (dB): radio to hơn ngưỡng thì nhạc nền bị hạ.
    pub threshold_db: f64,
    /// Tỷ lệ nén; 1 = không đổi.
    pub ratio: f64,
    /// Thời gian áp nén (ms).
    pub attack_ms: f64,
    /// Thời gian hồi phục (ms).
    pub release_ms: f64,
}

/// C2: kết quả đo của lượt 1 loudnorm (`print_format=json`) — đầu vào của lượt 2.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LoudnormMeasured {
    pub input_i: f64,
    pub input_tp: f64,
    pub input_lra: f64,
    pub input_thresh: f64,
    pub target_offset: f64,
}

/// C2: loudnorm. `measured = Some` → lượt 2 của chế độ "chính xác" (tuyến
/// tính khi ffmpeg chấp nhận); `None` → 1 lượt (động) hoặc lượt 1 đo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Loudnorm {
    /// Độ ồn tích hợp mục tiêu (LUFS).
    pub target_i: f64,
    pub measured: Option<LoudnormMeasured>,
}

/// C2: đặc tả MỘT lượt trộn — hàm thuần chỉ nhận struct này, không làm IO.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AudioMixSpec {
    /// Âm lượng radio, % (0–200; 100 = giữ nguyên). Áp TRƯỚC khi trộn để
    /// ngưỡng ducking và loudnorm thấy đúng mức radio thực tế.
    pub radio_volume_pct: f64,
    /// `Some(% 0–100)` → có nhạc nền; `None` → không.
    pub bgm_volume_pct: Option<f64>,
    /// Chỉ có ý nghĩa khi có nhạc nền.
    pub ducking: Option<Ducking>,
    /// `None` → không chuẩn hoá.
    pub loudnorm: Option<Loudnorm>,
    /// Độ dài radio (giây) = độ dài bản trộn.
    pub duration: f64,
    /// C3 bản xem thử: chỉ trộn một cửa sổ của radio; `None` → cả bài.
    pub window: Option<MixWindow>,
}

/// C3: cửa sổ trộn cho bản xem thử — chỉ trộn đoạn `[start, start+len)` của
/// radio. Nhạc nền dời đến pha `bgm_offset` (giây) để đúng đoạn nhạc của bài.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MixWindow {
    /// Điểm bắt đầu trên radio gốc (giây).
    pub start: f64,
    /// Độ dài đoạn trộn (giây).
    pub len: f64,
    /// Vị trí nhạc nền bắt đầu (giây); `None` → từ đầu bài nhạc.
    pub bgm_offset: Option<f64>,
}

impl AudioMixSpec {
    /// C2: bước trộn có việc phải làm không (có nhạc nền hoặc bật loudnorm).
    pub fn needed(&self) -> bool {
        self.bgm_volume_pct.is_some() || self.loudnorm.is_some()
    }
}

/// dB → biên độ tuyến tính: `sidechaincompress` nhận threshold dạng tuyến
/// tính, còn UI cho người dùng nhập dB.
pub fn db_to_linear(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

/// Chuỗi filter áp lên radio: resample + stereo + volume (100% → bỏ lọc).
pub fn radio_filter_chain(volume_pct: f64) -> String {
    let mut parts = vec![
        format!("aresample={MIX_SAMPLE_RATE}"),
        "aformat=channel_layouts=stereo".to_string(),
    ];
    if (volume_pct - 100.0).abs() > f64::EPSILON {
        parts.push(format!("volume={:.4}", volume_pct / 100.0));
    }
    parts.join(",")
}

/// Nhánh nhạc nền (input 1): resample + stereo + volume + fade-in 1s +
/// fade-out 2s tại cuối radio. Nhạc lặp vô hạn nên fade-out đặt theo thời
/// điểm tuyệt đối trên dòng thời gian; amix/`-t` cắt phần còn lại.
pub fn bgm_filter_chain(volume_pct: f64, duration: f64) -> String {
    format!("[1:a]{}[bgm]", bgm_filters(volume_pct, duration, true))
}

/// Phần filter của nhánh nhạc nền (không có nhãn vào/ra). `fade_in = false`
/// cho cửa sổ bắt đầu giữa bài (C3): bài đã vào rồi thì không fade-in lại;
/// fade-out vẫn tính theo mốc tuyệt đối của bài (`duration` = phần bài còn
/// lại kể từ đầu cửa sổ).
pub fn bgm_filters(volume_pct: f64, duration: f64, fade_in: bool) -> String {
    let d = duration.max(0.0);
    let fin = if fade_in { BGM_FADE_IN_SEC.min(d) } else { 0.0 };
    let fout = BGM_FADE_OUT_SEC.min(d);
    let mut parts = vec![
        format!("aresample={MIX_SAMPLE_RATE}"),
        "aformat=channel_layouts=stereo".to_string(),
        format!("volume={:.4}", volume_pct / 100.0),
    ];
    if fin > 0.0 {
        parts.push(format!("afade=t=in:st=0:d={fin:.3}"));
    }
    if fout > 0.0 {
        parts.push(format!("afade=t=out:st={:.3}:d={fout:.3}", (d - fout).max(0.0)));
    }
    parts.join(",")
}

/// Nhánh nhạc nền của cửa sổ trộn (C3): cắt từ `bgm_offset` của bài (input
/// nhạc nền lặp vô hạn, đã có timestamp liên tục) rồi dời về 0 để khớp mốc
/// radio — dùng `atrim` trong filter thay vì `-ss` trên input để không phụ
/// thuộc cách `-stream_loop` tua lại giữa các vòng lặp.
pub fn bgm_window_chain(volume_pct: f64, offset: f64, remaining: f64, fade_in: bool) -> String {
    format!(
        "[1:a]atrim=start={:.3},asetpts=PTS-STARTPTS,{}[bgm]",
        offset.max(0.0),
        bgm_filters(volume_pct, remaining, fade_in)
    )
}

/// Filter ducking: nhạc nền là luồng chính, radio (đã có volume) là sidechain.
pub fn ducking_filter(d: &Ducking) -> String {
    format!(
        "sidechaincompress=threshold={:.4}:ratio={:.3}:attack={:.1}:release={:.1}",
        db_to_linear(d.threshold_db),
        d.ratio,
        d.attack_ms,
        d.release_ms
    )
}

/// Filter loudnorm. `print_json` → kèm `print_format=json` (lượt 1 đo).
pub fn loudnorm_filter(l: &Loudnorm, print_json: bool) -> String {
    let mut s = format!("loudnorm=I={:.1}:TP={LOUDNORM_TP:.1}:LRA={LOUDNORM_LRA:.1}", l.target_i);
    if let Some(m) = l.measured {
        s.push_str(&format!(
            ":measured_I={:.2}:measured_TP={:.2}:measured_LRA={:.2}:measured_thresh={:.2}:offset={:.2}:linear=true",
            m.input_i, m.input_tp, m.input_lra, m.input_thresh, m.target_offset
        ));
    }
    if print_json {
        s.push_str(":print_format=json");
    }
    s
}

/// `filter_complex` hoàn chỉnh của một lượt trộn. `measure = true` → lượt 1
/// của chế độ chính xác (loudnorm kèm `print_format=json`, kết quả in ở
/// stderr mức INFO — xem [`build_audio_mix_measure_args`]).
pub fn audio_mix_filter_complex(spec: &AudioMixSpec, measure: bool) -> String {
    let has_bgm = spec.bgm_volume_pct.is_some();
    // Nhãn ra của phần trộn: có loudnorm thì vào [mix], không thì thẳng [aout].
    let mix_out = if spec.loudnorm.is_some() { "mix" } else { "aout" };
    let mut stages: Vec<String> = Vec::new();
    if !has_bgm {
        stages.push(format!("[0:a]{}[{mix_out}]", radio_filter_chain(spec.radio_volume_pct)));
    } else {
        stages.push(format!("[0:a]{}[radio]", radio_filter_chain(spec.radio_volume_pct)));
        let vol = spec.bgm_volume_pct.unwrap_or_default();
        let bgm = match spec.window {
            // Cửa sổ giữa bài: fade-in chỉ khi cửa sổ bắt đầu từ đầu bài; fade-
            // out đặt theo phần bài còn lại (có mặt khi cửa sổ chạm cuối bài).
            Some(w) => bgm_window_chain(vol, w.bgm_offset.unwrap_or(0.0), spec.duration - w.start, w.start <= 0.0),
            None => bgm_filter_chain(vol, spec.duration),
        };
        stages.push(bgm);
        let mix_inputs = match spec.ducking {
            // Chia radio thành 2 nhánh: 1 vào amix, 1 làm sidechain (cùng đã
            // qua volume nên ngưỡng so với đúng mức radio nghe được).
            Some(d) => {
                stages.push("[radio]asplit=2[rmix][rkey]".to_string());
                stages.push(format!("[bgm][rkey]{}[music]", ducking_filter(&d)));
                "[rmix][music]"
            }
            None => "[radio][bgm]",
        };
        // normalize=0: cộng thẳng hai nguồn, không tự chia đôi âm lượng.
        stages.push(format!("{mix_inputs}amix=inputs=2:duration=first:normalize=0[{mix_out}]"));
    }
    if let Some(l) = spec.loudnorm {
        // Với đoạn im lặng ngắn hơn cửa sổ 3s, loudnorm có thể trả NaN
        // (PCM s16 chuyển thành -32768). Lọc ở 44,1 kHz trước khi lượng tử
        // hoá, chỉ ở lượt ghi đoạn ngắn. Chừa 250 ms cho padding codec.
        let guard = if !measure && mix_duration(spec) < 3.25 {
            ",aeval='if(isnan(val(ch))+isinf(val(ch)),0,val(ch))':c=same"
        } else {
            ""
        };
        stages.push(format!(
            "[mix]{},aresample={MIX_SAMPLE_RATE}{guard}[aout]",
            loudnorm_filter(&l, measure)
        ));
    }
    stages.join(";")
}

/// Phần đầu lệnh chung cho mọi lượt trộn: radio là input 0; nhạc nền (nếu có)
/// là input 1 với `-stream_loop -1` (lặp vô hạn, mọi container đều hỗ trợ).
fn audio_mix_input_args(radio: &Path, bgm: Option<&Path>, spec: &AudioMixSpec) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    // C3 cửa sổ: đọc đúng đoạn của radio (tua nhanh, không giải mã cả bài).
    if let Some(w) = spec.window {
        args.push("-ss".into());
        args.push(format!("{:.3}", w.start.max(0.0)));
        args.push("-t".into());
        args.push(format!("{:.3}", w.len.max(0.0)));
    }
    args.push("-i".into());
    args.push(radio.to_string_lossy().into_owned());
    if let Some(b) = bgm.filter(|_| spec.bgm_volume_pct.is_some()) {
        args.push("-stream_loop".into());
        args.push("-1".into());
        args.push("-i".into());
        args.push(b.to_string_lossy().into_owned());
    }
    args
}

/// Độ dài bản trộn: độ dài cửa sổ khi có (C3), không thì cả bài radio.
pub fn mix_duration(spec: &AudioMixSpec) -> f64 {
    spec.window.map(|w| w.len).unwrap_or(spec.duration)
}

fn mix_tail(duration: f64) -> Vec<String> {
    vec!["-map".into(), "[aout]".into(), "-t".into(), format!("{:.6}", duration.max(0.0))]
}

/// C2: args lượt trộn thật sự (lượt 2 nếu `measured = Some`, hoặc 1 lượt).
/// Output WAV 16-bit stereo — file trung gian không thêm thế hệ nén nào; pass
/// cuối đọc WAV này như audio radio duy nhất.
pub fn build_audio_mix_args(
    radio: &Path,
    bgm: Option<&Path>,
    output: &Path,
    spec: &AudioMixSpec,
) -> Vec<String> {
    let mut args: Vec<String> = vec!["-hide_banner".into(), "-loglevel".into(), "error".into()];
    args.extend(audio_mix_input_args(radio, bgm, spec));
    args.push("-filter_complex".into());
    args.push(audio_mix_filter_complex(spec, false));
    args.extend(mix_tail(mix_duration(spec)));
    // WAV cổ điển chỉ có 32 bit cho kích thước. Đặt trước chỗ cho RF64
    // khi bản PCM có thể vượt 4 GiB, kể cả header và làm tròn số mẫu.
    if mix_duration(spec) * f64::from(MIX_SAMPLE_RATE) * 4.0 >= f64::from(u32::MAX) - 65_536.0 {
        args.extend(["-rf64".into(), "auto".into()]);
    }
    for a in ["-c:a", "pcm_s16le", "-ac", "2", "-y"] {
        args.push(a.into());
    }
    args.push(output.to_string_lossy().into_owned());
    args
}

/// C2: args lượt 1 đo loudnorm (chế độ chính xác): cùng chuỗi filter như lượt
/// áp dụng nhưng kết thúc bằng `loudnorm…:print_format=json` và không xuất
/// file (`-f null -`). `-loglevel info` vì ffmpeg in JSON đo ở mức INFO.
pub fn build_audio_mix_measure_args(radio: &Path, bgm: Option<&Path>, spec: &AudioMixSpec) -> Vec<String> {
    // Lượt đo chưa có số đo: bỏ `measured` nếu spec đã mang (đúng bằng cấu tạo).
    let spec = &AudioMixSpec { loudnorm: spec.loudnorm.map(|l| Loudnorm { measured: None, ..l }), ..*spec };
    let mut args: Vec<String> = vec!["-hide_banner".into(), "-loglevel".into(), "info".into()];
    args.extend(audio_mix_input_args(radio, bgm, spec));
    args.push("-filter_complex".into());
    args.push(audio_mix_filter_complex(spec, true));
    args.extend(mix_tail(mix_duration(spec)));
    for a in ["-f", "null", "-"] {
        args.push(a.into());
    }
    args
}

/// C2: đọc JSON loudnorm in trong stderr của lượt đo. Các giá trị trong JSON
/// là chuỗi; `"-inf"`/`"inf"` (file im lặng hoàn toàn) hoặc thiếu field →
/// `None` để caller rơi về chế độ 1 lượt thay vì chết job.
pub fn parse_loudnorm_measure(stderr: &str) -> Option<LoudnormMeasured> {
    // Khối đo nằm cuối stderr, phía trước có thể có metadata chứa JSON.
    let start = stderr.rfind("\n{").map(|i| i + 1).or_else(|| stderr.find('{'))?;
    let json_text = &stderr[start..];
    let v = serde_json::Deserializer::from_str(json_text).into_iter::<serde_json::Value>().next()?.ok()?;
    // File rất lớn tiếng có thể cho input_i > 0, ngoài miền measured_I.
    // Bỏ số đo để caller dùng 1 lượt thay vì làm hỏng cả lần xuất.
    let num = |k: &str, lo: f64, hi: f64| {
        v.get(k)?.as_str()?.parse::<f64>().ok().filter(|v| (lo..=hi).contains(v))
    };
    Some(LoudnormMeasured {
        input_i: num("input_i", -99.0, 0.0)?,
        input_tp: num("input_tp", -99.0, 99.0)?,
        input_lra: num("input_lra", 0.0, 99.0)?,
        input_thresh: num("input_thresh", -99.0, 0.0)?,
        target_offset: num("target_offset", -99.0, 99.0)?,
    })
}
