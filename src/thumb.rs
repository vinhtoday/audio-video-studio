//! F4: ảnh bìa (thumbnail) `.jpg` cho output video — chọn khung nét nhất
//! (độ lệch chuẩn Laplacian trên frame xám lấy bằng ffmpeg rawvideo) và
//! không quá tối/cháy, hoặc lấy đúng giây người dùng chỉ định. Lớp chữ tiêu
//! đề vẽ bằng `drawtext` tái dùng bộ font của app (tự xuống dòng tiếng Việt).

use std::path::Path;

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::textover::{FontChoice, ResolvedFont, TextPosition};

/// Tuỳ chọn ảnh bìa (tắt mặc định — không đổi hành vi job cũ).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThumbnailOpts {
    #[serde(default)]
    pub enabled: bool,
    /// M3: ảnh bìa từng phần dựng bằng đúng thiết kế thẻ tiêu đề — lấy khung
    /// GIỮA thẻ (thẻ đã burn vào video) thay vì khung tự chọn.
    #[serde(default)]
    pub per_part: bool,
    /// Giây chỉ định (0 = đầu video); None = tự chọn khung nét nhất.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_sec: Option<f64>,
    /// Lớp chữ tiêu đề trên ảnh (rỗng = không vẽ chữ).
    #[serde(default)]
    pub title: String,
    /// Cỡ chữ theo baseline 1080px (như phụ đề).
    #[serde(default = "default_font_size")]
    pub font_size: u32,
    #[serde(default = "default_white")]
    pub color: String,
    #[serde(default = "default_black")]
    pub outline_color: String,
    #[serde(default)]
    pub position: TextPosition,
    #[serde(default)]
    pub font: FontChoice,
}

impl Default for ThumbnailOpts {
    fn default() -> Self {
        Self {
            enabled: false, per_part: false,
            at_sec: None,
            title: String::new(),
            font_size: default_font_size(),
            color: default_white(),
            outline_color: default_black(),
            position: TextPosition::Bottom,
            font: FontChoice::Default,
        }
    }
}

fn default_font_size() -> u32 {
    52
}
fn default_white() -> String {
    "#FFFFFF".into()
}
fn default_black() -> String {
    "#000000".into()
}

impl ThumbnailOpts {
    /// Có gì đó để làm không (để bỏ qua sớm khi tắt).
    pub fn active(&self) -> bool {
        self.enabled
    }
}

// ---------------------------------------------------------------------------
// Đo độ nét / độ sáng của một frame xám (hàm thuần — có unit test)
// ---------------------------------------------------------------------------

/// Metric một khung: độ nét (độ lệch chuẩn của Laplacian) + độ sáng trung bình.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameMetric {
    /// Độ lệch chuẩn bộ lọc Laplacian 3×3 — càng cao càng nét.
    pub sharpness: f64,
    /// Trung bình Y 0–255.
    pub mean_luma: f64,
}

/// Laplacian 3×3 trên frame xám: L = 4c − (lên + xuống + trái + phải) tại
/// mọi pixel trong; trả về (độ lệch chuẩn của L, độ sáng trung bình).
pub fn frame_metric(gray: &[u8], w: usize, h: usize) -> FrameMetric {
    if w < 3 || h < 3 || gray.len() < w * h {
        let mean = if gray.is_empty() {
            0.0
        } else {
            gray.iter().map(|&p| p as f64).sum::<f64>() / gray.len() as f64
        };
        return FrameMetric { sharpness: 0.0, mean_luma: mean };
    }
    let mut sum = 0.0f64;
    let mut sum_lap = 0.0f64;
    let mut sum_sq = 0.0f64;
    let mut n = 0usize;
    for y in 1..h - 1 {
        let row = y * w;
        for x in 1..w - 1 {
            let c = gray[row + x] as f64;
            sum += c;
            let lap = 4.0 * c
                - (gray[row - w + x] as f64
                    + gray[row + w + x] as f64
                    + gray[row + x - 1] as f64
                    + gray[row + x + 1] as f64);
            sum_lap += lap;
            sum_sq += lap * lap;
            n += 1;
        }
    }
    let mean = sum / n as f64;
    let mean_lap = sum_lap / n as f64;
    let var = (sum_sq / n as f64 - mean_lap * mean_lap).max(0.0);
    FrameMetric { sharpness: var.sqrt(), mean_luma: mean }
}

/// Khung dùng được: không quá tối, không quá cháy (Y 8-bit).
pub fn usable_luma(mean: f64) -> bool {
    (22.0..=236.0).contains(&mean)
}

/// Chọn thời điểm từ các mẫu: ưu tiên khung ĐỦ SÁNG và nét nhất; mọi khung
/// đều tối/cháy thì rơi về khung nét nhất (không trả None nếu còn mẫu).
pub fn choose_time(samples: &[(f64, FrameMetric)]) -> Option<f64> {
    let ok = samples
        .iter()
        .filter(|(_, m)| usable_luma(m.mean_luma))
        .max_by(|a, b| a.1.sharpness.total_cmp(&b.1.sharpness));
    ok.or_else(|| {
        samples.iter().max_by(|a, b| a.1.sharpness.total_cmp(&b.1.sharpness))
    })
    .map(|(t, _)| *t)
}

/// ~12 mốc lấy mẫu rải đều trong (5%..95%) độ dài, bỏ sát hai mép.
pub fn sample_times(total: f64) -> Vec<f64> {
    if !total.is_finite() || total <= 0.0 {
        return vec![0.0];
    }
    if total <= 1.0 {
        return vec![total / 2.0];
    }
    // Không dày hơn 1 mẫu / 0.5 giây — video ngắn lấy ít mẫu hơn.
    let n = (12.0f64.min((total / 0.5).floor())).max(1.0) as usize;
    let (lo, hi) = (0.05 * total, 0.95 * total);
    if n == 1 {
        return vec![(lo + hi) / 2.0];
    }
    (0..n)
        .map(|i| lo + (hi - lo) * i as f64 / (n - 1) as f64)
        .collect()
}

// ---------------------------------------------------------------------------
// Sinh ảnh bìa
// ---------------------------------------------------------------------------

/// Sinh `<tên>.jpg` cho output `video`: đúng kích thước video (= kích thước
/// preset), `-q:v 2`, kèm lớp chữ tiêu đề tuỳ chọn. Lỗi không làm hỏng job —
/// caller chỉ log cảnh báo.
pub async fn generate_thumbnail(
    video: &Path,
    out_jpg: &Path,
    opts: &ThumbnailOpts,
    font: &ResolvedFont,
    cancel: &CancellationToken,
) -> Result<(), String> {
    let info = crate::ffmpeg::probe(video).await.map_err(|e| format!("không đọc được video: {e:#}"))?;
    if !info.has_video {
        return Err("output không có stream video — bỏ thumbnail".into());
    }
    let (w, h) = (info.width.unwrap_or(1080), info.height.unwrap_or(1920));
    let dir = out_jpg
        .parent()
        .ok_or("không xác định được thư mục output")?
        .to_path_buf();

    // 1. Mốc lấy khung: chỉ định, hoặc tự chọn nét nhất trong ~12 mẫu.
    let t = match opts.at_sec {
        Some(s) if s.is_finite() && s >= 0.0 => s.min(info.duration.max(0.0)),
        _ => {
            let mut samples: Vec<(f64, FrameMetric)> = Vec::new();
            for (i, ts) in sample_times(info.duration).iter().enumerate() {
                if cancel.is_cancelled() {
                    return Err("đã huỷ".into());
                }
                let gray = dir.join(format!("thumb_sample_{i:02}.gray"));
                match grab_gray(video, *ts, &gray, cancel).await {
                    Ok(data) => {
                        let m = frame_metric(&data, w as usize, h as usize);
                        samples.push((*ts, m));
                        let _ = tokio::fs::remove_file(&gray).await;
                    }
                    Err(e) => tracing::debug!("lấy mẫu khung {ts:.2}s lỗi: {e}"),
                }
            }
            choose_time(&samples).ok_or("không lấy mẫu được khung nào")?
        }
    };

    // 2. Vẽ khung đã chọn ra jpg (kèm lớp chữ tiêu đề nếu có).
    let mut args: Vec<String> = vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-ss".into(),
        format!("{t:.3}"),
    ];
    args.push("-i".into());
    args.push(video.to_string_lossy().into_owned());
    args.push("-frames:v".into());
    args.push("1".into());
    let mut vf = String::new();
    for f in drawtext_filters(opts, font, w, h, &dir).await {
        vf.push(',');
        vf.push_str(&f);
    }
    if !vf.is_empty() {
        args.push("-vf".into());
        args.push(vf[1..].to_string());
    }
    args.push("-q:v".into());
    args.push("2".into());
    args.push("-y".into());
    args.push(out_jpg.to_string_lossy().into_owned());
    let out = crate::ffmpeg::run_ffmpeg(&args, cancel.clone(), |_| {})
        .await
        .map_err(|e| format!("không chạy được ffmpeg: {e:#}"))?;
    if out.cancelled {
        return Err("đã huỷ".into());
    }
    if !out.success {
        return Err(format!(
            "ffmpeg xuất thumbnail lỗi: {}",
            out.stderr_tail.last().cloned().unwrap_or_default()
        ));
    }
    Ok(())
}

/// Đọc 1 frame xám tại `t` bằng ffmpeg rawvideo → metric.
async fn grab_gray(
    video: &Path,
    t: f64,
    out: &Path,
    cancel: &CancellationToken,
) -> Result<Vec<u8>, String> {
    let args: Vec<String> = vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-ss".into(),
        format!("{t:.3}"),
        "-i".into(),
        video.to_string_lossy().into_owned(),
        "-frames:v".into(),
        "1".into(),
        "-f".into(),
        "rawvideo".into(),
        "-pix_fmt".into(),
        "gray".into(),
        "-y".into(),
        out.to_string_lossy().into_owned(),
    ];
    let res = crate::ffmpeg::run_ffmpeg(&args, cancel.clone(), |_| {})
        .await
        .map_err(|e| format!("không chạy được ffmpeg: {e:#}"))?;
    if !res.success {
        return Err("ffmpeg lấy khung lỗi".into());
    }
    tokio::fs::read(out).await.map_err(|e| format!("không đọc được khung xám: {e}"))
}

/// Chuỗi drawtext cho lớp tiêu đề: tự xuống dòng tiếng Việt theo chiều rộng,
/// nhiều dòng = nhiều drawtext nối tiếp. Chữ đưa qua `textfile` để khỏi escape.
async fn drawtext_filters(
    opts: &ThumbnailOpts,
    font: &ResolvedFont,
    w: u32,
    h: u32,
    dir: &Path,
) -> Vec<String> {
    let title = opts.title.trim();
    if title.is_empty() {
        return Vec::new();
    }
    let scale = crate::textover::FrameCtx::new(w, h, None).scale_factor();
    let size = (opts.font_size as f64 * scale).round().max(10.0) as u32;
    // Rộng ký tự ≈ 0.52 × cỡ chữ (như cách tính của phụ đề).
    let margin_x = (w as f64 * 0.06).round() as u32;
    let per_line = (((w - 2 * margin_x) as f64) / (size as f64 * 0.52)).floor().max(8.0) as usize;
    let lines = crate::subtitle::split_text_balanced(title, per_line);
    // Tiêu đề dài quá 3 dòng: gộp phần dư vào dòng cuối.
    let lines: Vec<String> = if lines.len() > 3 {
        let mut head: Vec<String> = lines[..2].to_vec();
        head.push(lines[2..].join(" "));
        head
    } else {
        lines
    };
    let line_h = (size as f64 * 1.25).round() as u32;
    let margin_y = (h as f64 * 0.06).round().max(24.0) as u32;
    let total_h = line_h * lines.len() as u32;
    let y0 = match opts.position {
        TextPosition::Top => margin_y,
        TextPosition::Middle => ((h - total_h) as f64 / 2.0).max(0.0).round() as u32,
        TextPosition::Bottom => h.saturating_sub(margin_y + total_h),
    };
    let color = crate::textover::drawtext_color(&opts.color, 1.0);
    let border = crate::textover::drawtext_color(&opts.outline_color, 1.0);
    let font_opt = font.drawtext_options();
    let mut out = Vec::with_capacity(lines.len());
    for (i, line) in lines.iter().enumerate() {
        let path = dir.join(format!("thumb_title_line_{i:02}.txt"));
        if tokio::fs::write(&path, line).await.is_err() {
            continue;
        }
        out.push(format!(
            "drawtext={font_opt}:textfile={}:fontsize={size}:fontcolor={color}:borderw={}:bordercolor={border}:x=(w-text_w)/2:y={}",
            escape_filter_path(&path),
            (size as f64 * 0.08).round().max(2.0) as u32,
            y0 + line_h * i as u32,
        ));
    }
    out
}

/// Đường dẫn trong tham số filter cần escape `:` và `'`.
fn escape_filter_path(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/").replace(':', "\\:").replace('\'', "\\'")
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;

    fn gray(w: usize, h: usize, f: impl Fn(usize, usize) -> u8) -> Vec<u8> {
        let mut v = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                v.push(f(x, y));
            }
        }
        v
    }

    #[test]
    fn khung_den_khong_net_khung_checkerboard_nen() {
        let black = frame_metric(&gray(64, 64, |_, _| 0), 64, 64);
        assert_eq!(black.mean_luma, 0.0);
        assert!(black.sharpness < 1.0, "khung đen phải có độ nét ~0");
        // Bàn cờ 2px: nét nhiều chi tiết biên.
        let checker = frame_metric(&gray(64, 64, |x, y| {
            if (x / 2 + y / 2) % 2 == 0 { 255 } else { 0 }
        }), 64, 64);
        assert!(checker.sharpness > 100.0, "khung nhiều biên phải rất nét: {}", checker.sharpness);
        assert!(checker.sharpness > black.sharpness * 10.0);
        // Gradient mượt: sáng trung bình nhưng mờ.
        let smooth = frame_metric(&gray(64, 64, |x, _| x as u8 * 3), 64, 64);
        assert!(smooth.sharpness < 5.0, "khung mượt phải mờ: {}", smooth.sharpness);
        // Trắng nguyên: quá cháy → không dùng được.
        let white = frame_metric(&gray(64, 64, |_, _| 255), 64, 64);
        assert!(!usable_luma(white.mean_luma));
        assert!(usable_luma(checker.mean_luma));
        // Kích thước nhỏ bất thường không panic.
        let tiny = frame_metric(&[1, 2], 1, 2);
        assert_eq!(tiny.sharpness, 0.0);
    }

    #[test]
    fn chon_khung_nen_va_khong_toi() {
        let den = FrameMetric { sharpness: 0.0, mean_luma: 0.0 };      // quá tối
        let mo = FrameMetric { sharpness: 8.0, mean_luma: 120.0 };      // mờ nhưng sáng
        let net = FrameMetric { sharpness: 90.0, mean_luma: 128.0 };    // nét + sáng
        let chay = FrameMetric { sharpness: 150.0, mean_luma: 250.0 };  // nét nhưng cháy
        let t = choose_time(&[(1.0, den), (2.0, mo), (3.0, net), (4.0, chay)]);
        assert_eq!(t, Some(3.0), "phải chọn khung nét TRONG vùng sáng");
        // Mọi khung đều tối → vẫn lấy nét nhất thay vì None.
        let all_dark = [(1.0, den), (2.0, FrameMetric { sharpness: 5.0, mean_luma: 5.0 })];
        assert_eq!(choose_time(&all_dark), Some(2.0));
        assert_eq!(choose_time(&[]), None);
    }

    #[test]
    fn mau_12_khung_rai_deu() {
        let t = sample_times(60.0);
        assert_eq!(t.len(), 12, "video 60s phải đủ 12 mẫu");
        assert!(t.windows(2).all(|w| w[0] < w[1]), "mốc tăng dần");
        assert!(t[0] >= 3.0 && *t.last().unwrap() <= 57.0, "bỏ sát hai mép: {t:?}");
        // Video ngắn → ít mẫu hơn nhưng vẫn ≥ 1.
        assert_eq!(sample_times(2.0).len(), 4);
        assert_eq!(sample_times(1.0), vec![0.5]);
        assert_eq!(sample_times(0.0), vec![0.0]);
    }

    #[test]
    fn duong_dan_filter_escape() {
        assert_eq!(escape_filter_path(Path::new("/a/b/c.txt")), "/a/b/c.txt");
        assert_eq!(escape_filter_path(Path::new("/C:/x y/t.txt")), "/C\\:/x y/t.txt");
    }
}
