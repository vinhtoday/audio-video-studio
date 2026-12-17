//! Dựng filter_complex/tham số cho video (hàm thuần): đưa nguồn về khung
//! đích (FitMode), chuẩn hoá clip, ghép chuỗi (concat/xfade) và
//! "đơn vị lặp" có crossfade tại điểm nối.


use std::path::{Path, PathBuf};

use anyhow::{Result};
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// FitMode
// ---------------------------------------------------------------------------

/// Cách đưa video nguồn vào khung đích.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FitMode {
    /// Crop lấp đầy: scale cho cạnh nhỏ chạm khung rồi cắt phần tràn.
    Cover,
    /// Giữ nguyên + viền đen: scale vừa trong khung, pad phần thiếu.
    Pad,
    /// Giữ nguyên + nền mờ: scale-to-fill + boxblur làm nền, overlay ảnh
    /// rõ nét cỡ vừa ở giữa (nguồn được nhân đôi bằng `split`).
    Blur,
}

// ---------------------------------------------------------------------------
// build_filter_complex — hàm thuần, trung tâm của việc khớp khung
// ---------------------------------------------------------------------------

/// Xây chuỗi lọc hình ảnh đưa luồng `input` (vd `[0:v]`) về khung `WxH`, ghi
/// kết quả vào nhãn `out` (vd `[v]`).
///
/// - `cover`: scale theo `force_original_aspect_ratio=increase` (lấp đầy) rồi
///   `crop` giữa đúng WxH.
/// - `pad`: scale theo `decrease` (vừa khung, không tràn) rồi `pad` đen quanh.
/// - `blur`: `split` nguồn làm 2 — nhánh A cover + `boxblur` + hạ sáng làm
///   nền, nhánh B scale vừa khung làm ảnh chính, `overlay` giữa nền.
///
/// Mọi kích thước trung gian được `force_divisible_by=2` làm chẵn (yuv420p).
pub fn build_filter_complex(input: &str, out: &str, width: u32, height: u32, fit: FitMode) -> String {
    // Chuẩn hoá nhãn: caller truyền "0:v" hoặc "[0:v]" đều được.
    let input = if input.starts_with('[') {
        input.to_string()
    } else {
        format!("[{input}]")
    };
    let out = if out.starts_with('[') {
        out.to_string()
    } else {
        format!("[{out}]")
    };
    // Nhãn trung gian cho blur: phái sinh từ out để chạy nhiều lần không đụng nhau.
    let base = out.trim_matches(|c| c == '[' || c == ']').to_string();
    match fit {
        FitMode::Cover => format!(
            "{input}scale=w='max({w},iw*{h}/ih)':h='max({h},ih*{w}/iw)':\
             force_original_aspect_ratio=increase:force_divisible_by=2,crop={w}:{h}{out}",
            w = width,
            h = height
        ),
        FitMode::Pad => format!(
            "{input}scale=w='min({w},iw*{h}/ih)':h='min({h},ih*{w}/iw)':\
             force_original_aspect_ratio=decrease:force_divisible_by=2,\
             pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=black{out}",
            w = width,
            h = height
        ),
        FitMode::Blur => format!(
            "{input}split[{base}a][{base}b];\
             [{base}a]scale=w='max({w},iw*{h}/ih)':h='max({h},ih*{w}/iw)':\
             force_original_aspect_ratio=increase:force_divisible_by=2,crop={w}:{h},\
             boxblur=luma_radius=32:luma_power=2:chroma_radius=16:chroma_power=2,\
             eq=brightness=-0.15[{base}bg];\
             [{base}b]scale=w='min({w},iw*{h}/ih)':h='min({h},ih*{w}/iw)':\
             force_original_aspect_ratio=decrease:force_divisible_by=2[{base}fg];\
             [{base}bg][{base}fg]overlay=(W-w)/2:(H-h)/2{out}",
            w = width,
            h = height
        ),
    }
}

/// Filter khớp khung `(width, height)` **không label input/output** — dùng để
/// chèn ĐẦU chuỗi filter_complex của pass cuối (chain chung 1 lần cho nhiều
/// preset: scale/crop/blur từ chuỗi ghép khung chung sang khung đích).
/// `base` đặt tên label trung gian riêng để chạy nhiều lần không đụng nhau.
pub fn build_fit_filter(width: u32, height: u32, fit: FitMode, base: &str) -> String {
    match fit {
        FitMode::Cover => format!(
            "scale=w='max({w},iw*{h}/ih)':h='max({h},ih*{w}/iw)':\
             force_original_aspect_ratio=increase:force_divisible_by=2,crop={w}:{h}",
            w = width,
            h = height
        ),
        FitMode::Pad => format!(
            "scale=w='min({w},iw*{h}/ih)':h='min({h},ih*{w}/iw)':\
             force_original_aspect_ratio=decrease:force_divisible_by=2,\
             pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=black",
            w = width,
            h = height
        ),
        FitMode::Blur => format!(
            "split[{b}a][{b}b];\
             [{b}a]scale=w='max({w},iw*{h}/ih)':h='max({h},ih*{w}/iw)':\
             force_original_aspect_ratio=increase:force_divisible_by=2,crop={w}:{h},\
             boxblur=luma_radius=32:luma_power=2:chroma_radius=16:chroma_power=2,\
             eq=brightness=-0.15[{b}bg];\
             [{b}b]scale=w='min({w},iw*{h}/ih)':h='min({h},ih*{w}/iw)':\
             force_original_aspect_ratio=decrease:force_divisible_by=2[{b}fg];\
             [{b}bg][{b}fg]overlay=(W-w)/2:(H-h)/2",
            w = width,
            h = height,
            b = base
        ),
    }
}

/// Args chuẩn hoá 1 clip video về `(width, height, fps)`: bỏ audio, bỏ metadata,
/// đúng pix_fmt, timescale đồng nhất — để concat demuxer ghép được.
///
/// `width/height = None` (preset "giữ nguyên gốc"): chỉ đặt fps + pix_fmt,
/// giữ nguyên kích thước từng clip. Nếu các clip khác kích thước, concat sẽ
/// lỗi và job hiển thị lỗi ffmpeg rõ ràng (caller đã cảnh báo trên UI).
pub fn build_normalize_args(
    input: &Path,
    output: &Path,
    width: Option<u32>,
    height: Option<u32>,
    fps: u32,
    fit: FitMode,
    rotation: i32,
) -> Vec<String> {
    let mut args: Vec<String> = vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-i".into(),
        input.to_string_lossy().into_owned(),
        "-an".into(),
    ];

    // B1: -filter_complex TẮT autorotate của ffmpeg → tự áp transpose theo
    // rotation metadata (video quay điện thoại) TRƯỚC khi scale/crop.
    let rotate_filter = match rotation.rem_euclid(360) {
        90 => Some("transpose=1"),
        180 => Some("transpose=1,transpose=1"),
        270 => Some("transpose=2"),
        _ => None,
    };

    if let (Some(w), Some(h)) = (width, height) {
        let mut filter = build_filter_complex("0:v", "[v]", w, h, fit);
        if let Some(rf) = rotate_filter {
            // Chèn ngay sau input label: [0:v]transpose=1,scale=...
            filter = filter.replacen("[0:v]", &format!("[0:v]{rf},"), 1);
        }
        args.push("-filter_complex".into());
        args.push(filter);
        args.push("-map".into());
        args.push("[v]".into());
    } else {
        // Giữ nguyên gốc nhưng VẪN xoay đúng chiều hiển thị (người dùng
        // thấy video dọc thì output phải dọc), chốt size chẵn cho yuv420p.
        if let Some(rf) = rotate_filter {
            args.push("-vf".into());
            args.push(format!("{rf},scale=trunc(iw/2)*2:trunc(ih/2)*2"));
        }
        args.push("-map".into());
        args.push("0:v:0".into());
    }

    args.push("-r".into());
    args.push(fps.to_string());
    args.push("-c:v".into());
    args.push("libx264".into());
    args.push("-preset".into());
    args.push("veryfast".into());
    args.push("-crf".into());
    args.push("23".into());
    args.push("-pix_fmt".into());
    args.push("yuv420p".into());
    args.push("-video_track_timescale".into());
    args.push("15360".into());
    args.push("-y".into());
    args.push(output.to_string_lossy().into_owned());
    args
}

// ---------------------------------------------------------------------------
// Bước 2: concat / xfade
// ---------------------------------------------------------------------------

/// Kiểm tra chuyển cảnh hợp lệ trước khi chạy ffmpeg (fail nhanh).
/// `dur <= 0` = tắt (dùng concat thường).
/// Các transition xfade an toàn — có mặt ổn định ở mọi bản ffmpeg 5.x/6.x/7.x.
pub const XFADE_TRANSITIONS: &[&str] = &[
    "fade", "dissolve", "smoothleft", "smoothright", "smoothup", "smoothdown",
    "circleopen", "circleclose", "rectcrop", "distance", "fadeblack", "fadewhite",
    "radial", "pixelize", "slideleft", "slideright", "slideup", "slidedown",
];

/// Kiểm tra tên transition do client gửi; "none"/rỗng = không chuyển cảnh.
pub fn validate_xfade_transition(name: &str) -> Result<(), String> {
    let n = name.trim();
    if n.is_empty() || n.eq_ignore_ascii_case("none") {
        return Ok(());
    }
    if XFADE_TRANSITIONS.contains(&n.to_ascii_lowercase().as_str()) {
        Ok(())
    } else {
        Err(format!(
            "Hiệu ứng chuyển cảnh \"{n}\" không hỗ trợ. Chọn một trong: {}.",
            XFADE_TRANSITIONS.join(", ")
        ))
    }
}

pub fn validate_xfade(dur: f64, clips: usize, clip_durations: &[f64]) -> Result<(), String> {
    if dur <= 0.0 || clips < 2 {
        return Ok(());
    }
    if !(0.0..=1.0).contains(&dur) {
        return Err(format!("Thời lượng chuyển cảnh phải từ 0 đến 1 giây (đang {dur}s)."));
    }
    // xfade cần mỗi clip (trừ cái cuối) dài hơn transition; kiểm đơn giản theo
    // clip ngắn nhất cho an toàn.
    if let Some(shortest) = clip_durations.iter().cloned().fold(None::<f64>, |acc, d| {
        Some(match acc { None => d, Some(m) => m.min(d) })
    }) {
        if shortest <= dur {
            return Err(format!(
                "Có clip ngắn hơn thời lượng chuyển cảnh ({shortest:.2}s ≤ {dur:.2}s) — \
                 giảm chuyển cảnh hoặc bỏ clip ngắn."
            ));
        }
    }
    Ok(())
}

/// Args ghép các clip ĐÃ CHUẨN HOÁ bằng concat demuxer (không xfade, `-c copy`).
/// Caller viết file list.txt bằng [`concat_list_content`] trước.
pub fn build_concat_args(list_txt: &Path, output: &Path) -> Vec<String> {
    vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-f".into(),
        "concat".into(),
        "-safe".into(),
        "0".into(),
        "-i".into(),
        list_txt.to_string_lossy().into_owned(),
        "-c".into(),
        "copy".into(),
        "-y".into(),
        output.to_string_lossy().into_owned(),
    ]
}

/// Args ghép các clip ĐÃ CHUẨN HOÁ bằng chuỗi `xfade` giữa từng cặp clip kề
/// nhau (re-encode x264). `clip_durations` là độ dài TƯƠNG ĐỐI của từng clip
/// sau chuẩn hoá — caller lấy bằng ffprobe.
///
/// Offset của xfade thứ i là thời điểm kết thúc trừ transition, cộng dồn theo
/// timeline đã ghép: `offset_i = Σ(dur_j) - (i+1) * dur`.
pub fn build_xfade_args(
    inputs: &[PathBuf],
    output: &Path,
    transition: &str,
    dur: f64,
    clip_durations: &[f64],
) -> Vec<String> {
    let mut args: Vec<String> = vec!["-hide_banner".into(), "-loglevel".into(), "error".into()];
    for p in inputs {
        args.push("-i".into());
        args.push(p.to_string_lossy().into_owned());
    }

    let filter = if inputs.len() <= 1 {
        "[0:v]null[vout]".to_string()
    } else {
        let mut f = String::new();
        let mut last_label = "0:v".to_string();
        let mut cumulative = 0.0; // tổng độ dài thô của các clip đã vào chuỗi
        for (i, d) in clip_durations.iter().enumerate().take(inputs.len() - 1) {
            cumulative += d;
            // Mỗi transition "ăn" mất `dur` giây: offset_i = Σdur - (i+1)*dur.
            let offset = cumulative - dur * (i as f64 + 1.0);
            let out = if i + 2 == inputs.len() { "vout" } else { &format!("v{i}") };
            f.push_str(&format!(
                "[{last_label}][{}:v]xfade=transition={transition}:duration={dur:.3}:offset={offset:.3}[{out}];",
                i + 1
            ));
            last_label = out.to_string();
        }
        f.trim_end_matches(';').to_string()
    };

    args.push("-filter_complex".into());
    args.push(filter);
    args.push("-map".into());
    args.push("[vout]".into());
    args.push("-c:v".into());
    args.push("libx264".into());
    args.push("-preset".into());
    args.push("veryfast".into());
    args.push("-crf".into());
    args.push("23".into());
    args.push("-pix_fmt".into());
    args.push("yuv420p".into());
    args.push("-y".into());
    args.push(output.to_string_lossy().into_owned());
    args
}

/// Nội dung file list.txt cho concat demuxer (escape quote theo format concat).
pub fn concat_list_content(paths: &[PathBuf]) -> String {
    let mut s = String::new();
    for p in paths {
        // Concat demuxer đọc path kiểu shell: `\` là escape sequence trên mọi
        // nền tảng → luôn chuẩn hoá sang `/` (Windows API chấp nhận `/`),
        // nháy đơn trong tên file escape kiểu shell `'…'\''…'`.
        let clean = p.to_string_lossy().replace('\\', "/");
        s.push_str(&format!("file '{}'\n", clean.replace('\'', "'\\''")));
    }
    s
}

// ---------------------------------------------------------------------------
// B4: loop mượt — "đơn vị lặp" có crossfade tại điểm nối
// ---------------------------------------------------------------------------

/// Chuỗi video ngắn hơn mức này thì tắt crossfade điểm nối (không đủ chỗ
/// cho một chuyển cảnh có nghĩa) — báo lên UI.
pub const LOOP_CROSSFADE_MIN_CHAIN_SEC: f64 = 1.0;
/// Dự phòng khi tính crossfade tối đa theo điều kiện `D >= 2f + 0.5`.
const LOOP_CROSSFADE_MARGIN: f64 = 0.5;
/// Crossfade ngắn hơn mức này coi như tắt (không thấy hiệu ứng).
const LOOP_CROSSFADE_MIN_SEC: f64 = 0.1;

/// B4: crossfade điểm nối thực sự áp dụng (giây) hay tắt.
///
/// `d` = độ dài chuỗi video đã ghép, `requested` = tuỳ chọn `loop_crossfade_sec`
/// (0 = tắt). `d < 1s` → tắt; điều kiện `d >= 2f + 0.5` không đủ → tự giảm
/// `f = (d - 0.5) / 2`; giảm còn dưới 0.1s → tắt.
pub fn loop_crossfade_sec(d: f64, requested: f64) -> Option<f64> {
    if !requested.is_finite() || !d.is_finite() || requested <= 0.0 {
        return None;
    }
    if d < LOOP_CROSSFADE_MIN_CHAIN_SEC {
        return None;
    }
    let f = requested.min((d - LOOP_CROSSFADE_MARGIN) / 2.0);
    (f >= LOOP_CROSSFADE_MIN_SEC).then_some(f)
}

/// B4: output dài hơn chuỗi video → chuỗi phải lặp (đây là lúc crossfade
/// điểm nối có tác dụng).
pub fn needs_loop(chain_duration: f64, out_duration: f64) -> bool {
    out_duration > chain_duration + 1e-3
}

/// M2: pha video nền của một phần chia khi bật "video nền nối tiếp".
///
/// Dòng thời gian đầu ra T = audio sau trim + nối; phần k phủ `[s_k, e_k)`.
/// Nền là vòng lặp vô hạn của đơn vị lặp `U` (chuỗi đã ghép, trừ crossfade
/// điểm nối nếu có) → lúc thời điểm `s_k`, vòng lặp đang phát vị trí
/// `s_k mod U`. Phần k dựng nền bắt đầu từ đúng vị trí đó rồi lặp tiếp —
/// như thể một video nền lặp liên tục bị cắt ra thành các phần.
///
/// - `U` không xác định / ≤ 0 / `start` không xác định → 0 (dựng từ đầu).
/// - Pha nhỏ hơn 1 khung hình (`1/fps`) → 0: phần đầu hoặc lệch dấu phẩy
///   động không đáng kể (kiểu 59.999 khi `s_k` là bội của `U`).
/// - Pha sát CUỐI chu kỳ (cách `U` dưới 1 khung) → 0: `3 × U` có thể ra
///   `U − ε` sau phép chia; coi là khớp mốc thay vì lệch cả một giây ảo.
///
/// Thuần (không gọi ffmpeg).
pub fn video_phase(start: f64, unit_len: f64, fps: u32) -> f64 {
    if !unit_len.is_finite() || unit_len <= 0.0 || !start.is_finite() {
        return 0.0;
    }
    let frame = 1.0 / fps.max(1) as f64;
    let s = start.max(0.0);
    if s < frame {
        return 0.0;
    }
    let p = s % unit_len;
    if p < frame || unit_len - p < frame {
        return 0.0;
    }
    p
}

/// B4: filter graph dựng "đơn vị lặp" U từ chuỗi C đã ghép (input 0, dài `d`):
/// `U = xfade(C[f:d], C[0:f], transition=fade, duration≈f, offset=d-2f)` → dài
/// `d - f`; khung đầu của U (= C[f]) nối liền với khung cuối của U nên lặp U
/// không thấy điểm nối.
///
/// `split=2` → mỗi nhánh `trim` + `setpts=PTS-STARTPTS` + `fps` (trim làm mất
/// frame rate, xfade đòi frame rate cố định) → `xfade` → `[vout]`.
///
/// Hai hiệu chỉnh để điểm nối THẬT sự liền mạch (đo thực nghiệm trong
/// `scripts/b4_probe_seam.sh`: MAD tại điểm nối 2.31 → 0.80 = chuyển động thường):
/// - `f` làm tròn XUỐNG số khung nguyên (`frames = floor(f·fps)`, tối thiểu 2) và
///   điểm cắt giữa hai nhánh đặt giữa khung `frames-1` và `frames` của C → U dài
///   đúng `d - frames/fps`; hai nhánh giữ đúng số khung dù `f` không tròn.
/// - xfade kết thúc sớm đúng 1 khung (`duration = f - 1/fps`): xfade tính tiến độ
///   theo mốc thời gian từng khung nên với `duration = f` khung cuối của U chỉ hoà
///   trộn tới `1 - 1/(f·fps)` (còn sót phía fade-out, nhảy nhỏ khi lặp). Lùi 1 khung
///   thì khung cuối của U là khung TRỌN của `C[0:f]` — ngay trước khung đầu `C[f]` —
///   nên khung cuối → khung đầu giống hai khung liền nhau của clip gốc. U vẫn dài `d - f`.
pub fn loop_unit_filter(d: f64, f: f64, fps: u32) -> String {
    let fps_f = fps.max(1) as f64;
    let frames = ((f * fps_f).floor() as u32).max(2);
    let f_eff = frames as f64 / fps_f;
    let cut = (frames as f64 - 0.5) / fps_f;
    let fade = f_eff - 1.0 / fps_f;
    let offset = (d - 2.0 * f_eff).max(0.0);
    format!(
        "[0:v]split=2[la][lb];\
         [la]trim=start={cut:.6}:end={d:.3},setpts=PTS-STARTPTS,fps={fps}[la2];\
         [lb]trim=start=0:end={cut:.6},setpts=PTS-STARTPTS,fps={fps}[lb2];\
         [la2][lb2]xfade=transition=fade:duration={fade:.6}:offset={offset:.3}[vout]"
    )
}

/// B4: args dựng file "đơn vị lặp" từ chuỗi đã ghép (`-i chain`, 1 input).
/// Encode chất lượng cao (crf 16) vì là file trung gian — pass cuối encode lại.
/// Pass cuối giữ nguyên `-stream_loop -1` trên file này, overlay vẽ sau lặp.
pub fn build_loop_unit_args(chain: &Path, output: &Path, d: f64, f: f64, fps: u32) -> Vec<String> {
    vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-i".into(),
        chain.to_string_lossy().into_owned(),
        "-filter_complex".into(),
        loop_unit_filter(d, f, fps),
        "-map".into(),
        "[vout]".into(),
        "-an".into(),
        "-c:v".into(),
        "libx264".into(),
        "-preset".into(),
        "veryfast".into(),
        "-crf".into(),
        "16".into(),
        "-pix_fmt".into(),
        "yuv420p".into(),
        "-video_track_timescale".into(),
        "15360".into(),
        "-y".into(),
        output.to_string_lossy().into_owned(),
    ]
}
