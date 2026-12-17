//! Pass cuối của lệnh xuất (hàm thuần): lặp chuỗi + audio radio + cắt theo
//! audio, cấu hình encoder theo mức chất lượng, bản xem trước, chia phần
//! và bản MP3.


use std::path::{Path};

use crate::jobs::{AudioOptions};

use super::{CUT_FADE_IN, CUT_FADE_OUT};

// ---------------------------------------------------------------------------
// Bước 3: pass cuối — lặp chuỗi + audio radio + cắt theo audio
// ---------------------------------------------------------------------------

/// Thông số encoder theo mức chất lượng người dùng chọn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodeProfile {
    pub preset: &'static str,
    pub crf: String,
    pub audio_rate: String,
}

/// `fast` = file nhỏ, render nhanh; `balanced` = mặc định (đúng thông số cũ);
/// `high` = nét hơn, chậm hơn. Giá trị lạ/rỗng → balanced.
pub fn encode_profile(quality: &str) -> EncodeProfile {
    let (preset, crf, audio_rate) = match quality.trim().to_ascii_lowercase().as_str() {
        "fast" => ("veryfast", "26", "128k"),
        "high" => ("slow", "18", "256k"),
        _ => ("veryfast", "23", "192k"),
    };
    EncodeProfile { preset, crf: crf.into(), audio_rate: audio_rate.into() }
}

/// Độ dài thật của file ra: min(audio, giới hạn nền tảng). Giới hạn `0` nghĩa là
/// KHÔNG giới hạn (như `None`) — đây là quy ước của presets_config.json. Một hàm
/// duy nhất cho mọi pass cuối (video/MP3/chia phần) để không lệch nhau.
pub fn out_duration(audio_duration: f64, max_duration_sec: Option<u64>) -> f64 {
    match max_duration_sec {
        Some(max) if max > 0 && (max as f64) < audio_duration => max as f64,
        _ => audio_duration,
    }
}

/// Args pass cuối (giai đoạn 3 mở rộng):
/// - `-stream_loop -1` trước `-i chain`: chuỗi lặp vô hạn.
/// - Chỉ map video chuỗi + `1:a:0` (audio radio là âm thanh duy nhất).
/// - `-t audio_duration` ép đầu ra đúng độ dài audio.
/// - `overlay`: filter_complex dựng sẵn từ textover (subtitles/drawtext/logo);
///   khi có overlay, `-c:v copy` bị tắt (filter buộc re-encode).
/// - `logo`: input thứ 3 (index 2) cho watermark logo.
#[allow(clippy::too_many_arguments)] // tham số map 1:1 với các đầu vào của pass cuối
pub fn build_final_args(
    chain: &Path,
    audio: &Path,
    output: &Path,
    audio_duration: f64,
    max_duration_sec: Option<u64>,
    options: &AudioOptions,
    overlay: &crate::textover::OverlaySpec,
    logo: Option<&Path>,
) -> Vec<String> {
    build_final_args_with_segment(
        chain,
        audio,
        output,
        audio_duration,
        max_duration_sec,
        options,
        overlay,
        logo,
        None,
        None,
    )
}

/// B2 — đoạn audio của một phần khi chia phần (giây, trên audio gốc).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AudioSegment {
    /// Điểm bắt đầu trên audio gốc.
    pub start: f64,
    /// Độ dài phần.
    pub len: f64,
    /// Phần không đầu tiên: fade-in 0.15s để không bị "bụp".
    pub fade_in: bool,
    /// Phần không cuối: fade-out 0.3s ở điểm cắt để không bị "bụp".
    pub fade_out: bool,
    /// M2: pha video nền của phần khi bật "video nền nối tiếp" (giây trong
    /// chu kỳ lặp U). 0 = dựng nền từ đầu (phần 1 hoặc tuỳ chọn tắt) —
    /// khi 0, lệnh ffmpeg GIỐNG HỆT các bản trước.
    pub video_seek: f64,
}

impl AudioSegment {
    pub fn new(start: f64, end: f64, is_first: bool, is_last: bool) -> Self {
        Self {
            start,
            len: (end - start).max(0.0),
            fade_in: !is_first,
            fade_out: !is_last,
            video_seek: 0.0,
        }
    }

    /// M2: đặt pha video nền của phần (đầu vào chuỗi/lặp đọc từ vị trí này
    /// trong chu kỳ rồi tiếp tục lặp bình thường).
    pub fn with_video_seek(mut self, seek: f64) -> Self {
        self.video_seek = seek.max(0.0);
        self
    }
}

/// C3: chỉnh nhỏ của pass cuối cho bản xem thử 10 giây — bản xuất dùng
/// `PassTweaks::default()` nên lệnh ffmpeg của bản xuất không đổi.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PassTweaks {
    /// Thay `-preset` của libx264 (bản xem thử: `ultrafast`); crf giữ nguyên.
    pub x264_preset: Option<&'static str>,
    /// `Some((w, h))` → co khung hình về `w:h` SAU mọi filter (frame/chữ/phụ
    /// đề/watermark/visualizer vẫn dựng đúng theo kích thước preset rồi mới
    /// co lại) và buộc re-encode.
    pub out_size: Option<(u32, u32)>,
}

/// Thêm bước co giãn cuối cùng vào `filter_complex` đã dựng (kết thúc bằng nhãn
/// `[vout]`): giữ nguyên nhãn đó rồi nối thêm chuỗi `;[vout]scale=W:H[vprev]` —
/// nhánh ra mới là `[vprev]` để code gọi map đúng. Không được bỏ nhãn `[vout]`:
/// khi đó ffmpeg gán `[vout]` thẳng vào stream đầu vào, chuỗi overlay bị tách
/// thành stream riêng và kết quả ra không qua `scale` (đã kiểm bằng ffmpeg
/// thật). Thuần.
pub fn with_final_scale(graph: &str, width: u32, height: u32) -> String {
    const OUT: &str = "[vout]";
    let graph = graph.trim_end();
    let body = graph.strip_suffix(OUT).unwrap_or(graph);
    format!("{body}{OUT};{OUT}scale={width}:{height}[vprev]")
}

/// C3 bản xem thử: chặn lệnh ffmpeg chỉ xử lý `max` giây đầu — thêm `-t`
/// ngay trước đường dẫn output (phần tử cuối của args do các hàm build trả về).
pub fn limit_args_duration(mut args: Vec<String>, max: f64) -> Vec<String> {
    let out = args.pop().unwrap_or_default();
    args.push("-t".into());
    args.push(format!("{:.3}", max.max(0.0)));
    args.push(out);
    args
}

/// C3 bản xem thử: đổi `-preset` của libx264 trong args (bỏ qua nếu không có
/// `-preset` hoặc encoder không phải libx264) — dùng cho bước chuẩn hoá clip.
pub fn with_x264_preset(mut args: Vec<String>, preset: &str) -> Vec<String> {
    let is_x264 = args.windows(2).any(|w| w[0] == "-c:v" && w[1] == "libx264");
    if !is_x264 {
        return args;
    }
    if let Some(i) = args.iter().position(|a| a == "-preset") {
        if i + 1 < args.len() {
            args[i + 1] = preset.into();
        }
    }
    args
}

/// Bản đầy đủ của [`build_final_args`]: `segment = Some` khi render một phần
/// của audio dài hơn giới hạn preset.
/// - `-ss <start>` trước `-i audio`: lấy đúng đoạn (ffmpeg seek chính xác khi
///   transcode), `-t` = độ dài phần (tức `-to` tương đối của phần).
/// - Video vẫn `-stream_loop -1` từ đầu chuỗi: mỗi phần lặp video từ đầu.
/// - Fade-in 0.15s ở đầu phần (trừ phần đầu), fade-out 0.3s ở điểm cắt (trừ
///   phần cuối — phần cuối giữ fade-out cuối bài như thường).
#[allow(clippy::too_many_arguments)]
pub fn build_final_args_with_segment(
    chain: &Path,
    audio: &Path,
    output: &Path,
    audio_duration: f64,
    max_duration_sec: Option<u64>,
    options: &AudioOptions,
    overlay: &crate::textover::OverlaySpec,
    logo: Option<&Path>,
    segment: Option<AudioSegment>,
    // M3: ảnh nền thẻ tiêu đề (đường dẫn + độ dài phần cho `-loop 1 -t`).
    card_image: Option<(&Path, f64)>,
) -> Vec<String> {
    build_final_args_tweaked(
        chain,
        audio,
        output,
        audio_duration,
        max_duration_sec,
        options,
        overlay,
        logo,
        segment,
        PassTweaks::default(),
        card_image,
    )
}

/// C3: bản đầy đủ nhất của lệnh pass cuối (thêm [`PassTweaks`]). Encoder video
/// lấy theo `options.video_encoder()` (libx264 mặc định; GPU khi người dùng
/// chọn và máy dò thấy) — cùng một bảng ánh xạ chất lượng cho mọi đường.
#[allow(clippy::too_many_arguments)]
pub fn build_final_args_tweaked(
    chain: &Path,
    audio: &Path,
    output: &Path,
    audio_duration: f64,
    max_duration_sec: Option<u64>,
    options: &AudioOptions,
    overlay: &crate::textover::OverlaySpec,
    logo: Option<&Path>,
    segment: Option<AudioSegment>,
    tweaks: PassTweaks,
    card_image: Option<(&Path, f64)>,
) -> Vec<String> {
    let mut args: Vec<String> = vec!["-hide_banner".into(), "-loglevel".into(), "error".into()];

    // M2: nền nối tiếp — phần k bắt đầu đúng chỗ phần k-1 kết thúc trong
    // chu kỳ lặp: đọc chuỗi/lặp từ pha φ_k (input seek trước `-i`, không
    // dựng lại video), `-stream_loop -1` vẫn quặp về 0 rồi lặp tiếp bình
    // thường. φ = 0 → KHÔNG thêm `-ss`: lệnh của phần 1 giữ nguyên hệt cũ.
    if let Some(seg) = segment {
        if seg.video_seek > 0.0 {
            args.push("-ss".into());
            args.push(format!("{:.3}", seg.video_seek));
        }
    }

    args.push("-stream_loop".into());
    args.push("-1".into());
    args.push("-i".into());
    args.push(chain.to_string_lossy().into_owned());

    // B2: đọc audio từ đúng điểm bắt đầu của phần.
    if let Some(seg) = segment {
        args.push("-ss".into());
        args.push(format!("{:.3}", seg.start.max(0.0)));
    }
    args.push("-i".into());
    args.push(audio.to_string_lossy().into_owned());

    // Input logo cho watermark (index 2) — chỉ khi graph logo có mặt.
    if overlay.needs_logo_input() {
        if let Some(logo) = logo {
            args.push("-i".into());
            args.push(logo.to_string_lossy().into_owned());
        }
    }

    // M3: ảnh nền thẻ tiêu đề — input CUỐI (index 3 khi có logo, 2 khi
    // không — đúng index mà build_overlay_spec đã tính cho graph). Nhập
    // ảnh tĩnh PHẢI `-loop 1 -t <độ dài phần>`: chỉ 1 khung thì fade alpha
    // không có khung để chạy (đã xác nghiệm bằng ffmpeg thật).
    if overlay.part_card.is_some() {
        if let Some((img, dur)) = card_image {
            args.push("-loop".into());
            args.push("1".into());
            args.push("-t".into());
            args.push(format!("{:.3}", dur.max(0.1)));
            args.push("-i".into());
            args.push(img.to_string_lossy().into_owned());
        }
    }

    let has_video_filters = overlay.has_video_filters();
    let out_size = tweaks.out_size.filter(|(w, h)| *w > 0 && *h > 0);
    // Filter (hoặc bước co khung hình của bản xem thử) buộc re-encode — copy
    // bị vô hiệu.
    let reencode_required = has_video_filters || out_size.is_some();
    if reencode_required {
        // Không có overlay → đưa thẳng video chuỗi vào nhánh [vout] để nối scale.
        let graph = if has_video_filters {
            crate::textover::compose_filter_complex(overlay)
        } else {
            "[0:v:0]null[vout]".to_string()
        };
        // C3 bản xem thử: co khung hình SAU mọi filter → nhánh ra là [vprev].
        let (graph, map_label) = match out_size {
            Some((w, h)) => (with_final_scale(&graph, w, h), "[vprev]"),
            None => (graph, "[vout]"),
        };
        args.push("-filter_complex".into());
        args.push(graph);
        args.push("-map".into());
        args.push(map_label.into());
    } else {
        args.push("-map".into());
        args.push("0:v:0".into());
    }
    args.push("-map".into());
    args.push("1:a:0".into());

    // C3: encoder theo job + bảng ánh xạ 3 mức chất lượng của encoder đó.
    if options.fast_mode && !reencode_required {
        args.push("-c:v".into());
        args.push("copy".into());
    } else {
        args.extend(crate::encoder::encode_args(options.video_encoder(), &options.quality, tweaks.x264_preset));
    }

    args.push("-c:a".into());
    args.push("aac".into());
    args.push("-b:a".into());
    args.push(encode_profile(&options.quality).audio_rate);
    // M8: audio nguồn mono (podcast/ghi âm điện thoại) → output vẫn stereo
    // chuẩn cho mọi nền tảng (aac mono bị vài player phát lệch kênh).
    args.push("-ac".into());
    args.push("2".into());

    // Thời lượng output: phần chia (B2) hoặc min(audio, giới hạn nền tảng) —
    // phải tính TRƯỚC khi dựng `-af`. (Bản 0.3 tính sau rồi tìm lại chuỗi
    // "afade=…" trong args nên không bao giờ khớp khi có `volume=` đứng trước:
    // fade-out rơi ra sau điểm cắt và người xem không nghe thấy.)
    let out_duration = match segment {
        Some(seg) => seg.len,
        None => out_duration(audio_duration, max_duration_sec),
    };
    let mut filters: Vec<String> = Vec::new();
    if let Some(seg) = segment {
        if seg.fade_in {
            filters.push(format!("afade=t=in:st=0:d={:.3}", CUT_FADE_IN.min(out_duration)));
        }
    }
    if options.volume != 100.0 {
        let factor = options.volume / 100.0;
        filters.push(format!("volume={factor:.4}"));
    }
    // Fade-out kết thúc đúng ở điểm cắt thật; fade dài hơn file thì co bằng
    // chính file (để thật sự về im lặng ở giây cuối).
    if options.fade_out > 0.0 {
        let fade = options.fade_out.min(out_duration).max(0.0);
        let start = (out_duration - fade).max(0.0);
        filters.push(format!("afade=t=out:st={start:.3}:d={fade:.3}"));
    }
    // B2: fade-out ngắn ở điểm cắt (phần không cuối) để không bị "bụp".
    if let Some(seg) = segment {
        if seg.fade_out {
            let fade = CUT_FADE_OUT.min(out_duration);
            filters.push(format!("afade=t=out:st={:.3}:d={fade:.3}", (out_duration - fade).max(0.0)));
        }
    }
    if !filters.is_empty() {
        args.push("-af".into());
        args.push(filters.join(","));
    }

    args.push("-t".into());
    args.push(format!("{out_duration:.6}"));
    args.push("-movflags".into());
    args.push("+faststart".into());
    args.push("-y".into());
    args.push(output.to_string_lossy().into_owned());
    args
}

/// A1 — "Tách âm thanh": args ffmpeg xuất MP3 từ audio đã ghép.
///
/// Chỉ map dòng audio (bỏ video), áp dụng cùng bộ lọc volume + fade-out
/// như bản video (đúng `out_duration` = min(audio, max_duration)), encode
/// libmp3lame 320 kbps chuẩn 44,1 kHz stereo. Không dùng `-stream_loop`
/// vì không có dòng video cần lặp.
pub fn build_mp3_args(
    audio: &Path,
    output: &Path,
    audio_duration: f64,
    max_duration_sec: Option<u64>,
    options: &AudioOptions,
) -> Vec<String> {
    let mut args: Vec<String> = vec!["-hide_banner".into(), "-loglevel".into(), "error".into()];

    args.push("-i".into());
    args.push(audio.to_string_lossy().into_owned());

    args.push("-vn".into());
    args.push("-map".into());
    args.push("0:a:0".into());

    let out_duration = out_duration(audio_duration, max_duration_sec);
    let mut filters: Vec<String> = Vec::new();
    if options.volume != 100.0 {
        let factor = options.volume / 100.0;
        filters.push(format!("volume={factor:.4}"));
    }
    if options.fade_out > 0.0 {
        let fade = options.fade_out.min(out_duration).max(0.0);
        let start = (out_duration - fade).max(0.0);
        filters.push(format!("afade=t=out:st={start:.3}:d={fade:.3}"));
    }
    if !filters.is_empty() {
        args.push("-af".into());
        args.push(filters.join(","));
    }

    args.push("-c:a".into());
    args.push("libmp3lame".into());
    args.push("-b:a".into());
    args.push("320k".into());
    args.push("-ar".into());
    args.push("44100".into());
    args.push("-ac".into());
    args.push("2".into());
    args.push("-t".into());
    args.push(format!("{out_duration:.6}"));
    args.push("-y".into());
    args.push(output.to_string_lossy().into_owned());
    args
}
