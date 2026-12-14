//! Chia phần: khi audio dài hơn `max_duration_sec` của preset, thay vì cắt cụt
//! thì chia thành nhiều video riêng, mỗi video là một job con.
//!
//! Phần tính toán là hàm thuần (dễ test); phần gọi ffmpeg chỉ có
//! [`detect_silences_cached`] (đoạn im lặng để chọn điểm cắt "mềm" — có cache).

use std::path::Path;

use anyhow::Context;
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

/// Không phần nào ngắn hơn mức này; phần quá ngắn được gộp vào phần trước
/// (khi gộp vẫn không vượt giới hạn).
pub const MIN_PART_SEC: f64 = 5.0;
/// K3 (chống lạm dụng): trần số phần mỗi preset mỗi job — "audio 10 giờ +
/// giới hạn 1 giây" nếu không bị chặn sẽ tạo ~36.000 job con (CPU/đĩa/kho).
/// 500 phần ≈ 25 giờ video với các phần 3 phút — đủ cho mọi nhu cầu thật.
pub const MAX_SPLIT_PARTS: usize = 500;
/// Chỉ dời điểm cắt tới đoạn im lặng trong khoảng ±15% độ dài phần quanh mốc.
pub const SILENCE_WINDOW_FRAC: f64 = 0.15;
/// Fade-in ở đầu mỗi phần (trừ phần đầu) để không bị "bụp".
pub const CUT_FADE_IN_SEC: f64 = 0.15;
/// Fade-out ở cuối mỗi phần (trừ phần cuối) để không bị "bụp".
pub const CUT_FADE_OUT_SEC: f64 = 0.3;
/// Bộ lọc dò im lặng (theo đề bài: -35dB, tối thiểu 0.4s).
pub const SILENCE_FILTER: &str = "silencedetect=noise=-35dB:d=0.4";

/// B4: bộ lọc dò im lặng đầu/cuối file để gợi ý trim — ngưỡng nhạy hơn chia
/// phần (đoạn im 0.25s đã tính) vì im lặng dẫn nhập thường ngắn.
pub const TRIM_SILENCE_FILTER: &str = "silencedetect=noise=-35dB:d=0.25";

const EPS: f64 = 1e-6;

/// Dung sai của giới hạn khi chia phần: audio chỉ vượt giới hạn dưới 0.5s
/// (độ dài lệch vài phần nghìn giây giữa các lần đo/encode) thì vẫn coi là
/// vừa giới hạn — không sinh thêm một phần "vụt" chỉ để chứa vài phần trăm
/// giây. Tổng độ dài ≤ `max_sec` × số phần + 0.5s thì giữ nguyên số phần;
/// mọi phần ≤ giới hạn + 0.5s. Mọi phép so "≤ giới hạn" của chia phần đều
/// dùng hằng số này (UI dùng cùng số ở `static/js/auto.js`).
pub const SPLIT_TOLERANCE_SEC: f64 = 0.5;

/// K3: nhiều nền tảng (TikTok / Reels / Shorts) chỉ nhận video tối thiểu 3
/// giây — audio ngắn hơn chỉ CẢNH BÁO (không chặn) để người dùng biết.
pub const MIN_PLATFORM_AUDIO_SEC: f64 = 3.0;

/// Một phần của audio: `[start, end)` tính bằng giây trên audio gốc.
pub type Span = (f64, f64);

/// Chia `audio_duration` thành các phần, mỗi phần ≤ `max_sec`.
///
/// 1. Số phần tối thiểu `n = ceil((duration − 0.5s) / max_sec)` — tổng độ dài
///    ≤ `max_sec` × `n` + 0.5s thì không thêm phần (xem
///    [`SPLIT_TOLERANCE_SEC`]); mốc mục tiêu của điểm cắt thứ `k` là
///    `k * duration / n` (các phần đều nhau, phần cuối không bị ngắn).
/// 2. Mỗi mốc được dời tới đoạn im lặng gần nhất trong ±15% độ dài phần
///    (`silences`: các khoảng `(start, end)`), cắt giữa đoạn im lặng. Không có
///    đoạn im lặng (hoặc dời tới đó sẽ làm phần khác vượt giới hạn / quá
///    ngắn) thì cắt đúng mốc.
/// 3. Không phần nào vượt `max_sec` + 0.5s; phần dưới 5s được gộp vào phần
///    trước khi gộp xong vẫn không vượt `max_sec` + 0.5s.
///
/// Trả về `[(start, end), …]` phủ kín `[0, duration]`; audio không vượt giới
/// hạn (hoặc `max_sec` không hợp lệ) → một phần duy nhất; duration không hợp
/// lệ → rỗng.
pub fn plan_splits(audio_duration: f64, max_sec: f64, silences: &[Span]) -> Vec<Span> {
    plan_splits_detailed(audio_duration, max_sec, silences).parts
}

/// Kết quả chia phần kèm điểm cắt và cờ "cắt trong im lặng" — dùng cho
/// `POST /api/split-preview` (UI vẽ đúng điểm mà job thật sẽ cắt).
#[derive(Debug, Clone, PartialEq)]
pub struct SplitPlan {
    /// Điểm cắt nội bộ (giữa hai phần), giây trên audio gốc.
    pub cuts: Vec<f64>,
    /// `true` khi điểm cắt tương ứng nằm trong một đoạn im lặng đã dò được.
    pub silence_snapped: Vec<bool>,
    /// Các phần `[(start, end), …]` phủ kín `[0, duration]`.
    pub parts: Vec<Span>,
}

/// Bản đầy đủ của [`plan_splits`]: cùng thuật toán, trả thêm `cuts` và
/// `silence_snapped`. Job thật gọi [`plan_splits`] (bọc hàm này) nên điểm
/// preview không thể lệch với điểm job cắt.
pub fn plan_splits_detailed(audio_duration: f64, max_sec: f64, silences: &[Span]) -> SplitPlan {
    // NaN (ffprobe trả duration lạ) cũng coi như không hợp lệ.
    if !audio_duration.is_finite() || audio_duration <= 0.0 {
        return SplitPlan { cuts: Vec::new(), silence_snapped: Vec::new(), parts: Vec::new() };
    }
    if !max_sec.is_finite() || max_sec <= 0.0 || audio_duration <= max_sec + SPLIT_TOLERANCE_SEC {
        return SplitPlan {
            cuts: Vec::new(),
            silence_snapped: Vec::new(),
            parts: vec![(0.0, audio_duration)],
        };
    }

    // Vượt giới hạn không quá 0.5s thì số phần cũ vẫn đủ: 1800.046s với giới
    // hạn 180s → ceil(1799.546 / 180) = 10 phần (mỗi phần 180.0046s), không
    // phải 11 phần chỉ để chứa 0.046s cuối. `1e-9` triệt tiêu sai số dấu phẩy
    // động khi thương của phép chia là số nguyên về mặt toán học.
    let n = (((audio_duration - SPLIT_TOLERANCE_SEC) / max_sec) - 1e-9).ceil().max(1.0) as usize;
    let part = audio_duration / n as f64;
    let window = part * SILENCE_WINDOW_FRAC;

    let mut bounds: Vec<f64> = vec![0.0];
    for k in 1..n {
        let target = part * k as f64;
        bounds.push(pick_cut(
            target,
            bounds[k - 1],
            part * (k + 1) as f64,
            audio_duration,
            max_sec,
            window,
            part,
            silences,
        ));
    }
    bounds.push(audio_duration);
    let parts = merge_short_parts(&bounds, max_sec);
    // Điểm cắt = biên giữa hai phần sau khi gộp phần ngắn (đúng thứ tự phần).
    let cuts: Vec<f64> = parts.windows(2).map(|w| w[0].1).collect();
    let silence_snapped = cuts
        .iter()
        .map(|c| silences.iter().any(|(s, e)| *c > s + EPS && *c < e - EPS))
        .collect();
    SplitPlan { cuts, silence_snapped, parts }
}

/// Chọn điểm cắt thứ `k` quanh `target` (điểm trước là `prev`, mốc kế tiếp là
/// `next_target`): im lặng gần nhất vẫn giữ mọi phần còn lại hợp lệ, không có
/// thì đúng `target`.
#[allow(clippy::too_many_arguments)]
fn pick_cut(
    target: f64,
    prev: f64,
    next_target: f64,
    duration: f64,
    max_sec: f64,
    window: f64,
    part: f64,
    silences: &[Span],
) -> f64 {
    // Khi cả phần đều đà dưới 5s thì không thể đòi hỏi 5s được — lấy độ dài phần.
    let min_len = MIN_PART_SEC.min(part);
    let limit = max_sec + SPLIT_TOLERANCE_SEC;
    let feasible = |c: f64| {
        c - prev <= limit // phần vừa kết thúc không vượt giới hạn (+ dung sai)
            && next_target - c <= limit // mốc kế tiếp vẫn với tới
            && c - prev >= min_len - EPS // phần vừa kết thúc không quá ngắn
            && duration - c >= min_len - EPS // phần cuối không quá ngắn
    };

    let mut best: Option<(f64, f64)> = None; // (khoảng cách tới mốc, điểm cắt)
    for (s, e) in silences {
        let (s, e) = (s.max(0.0), e.min(duration));
        if e <= s || e.is_nan() {
            continue;
        }
        // Mốc nằm trong im lặng thì cắt đúng mốc, không thì cắt giữa im lặng.
        let point = if s <= target && target <= e { target } else { (s + e) / 2.0 };
        let dist = (point - target).abs();
        if dist > window + EPS || !feasible(point) {
            continue;
        }
        if best.map_or(true, |(bd, _)| dist < bd - EPS) {
            best = Some((dist, point));
        }
    }
    best.map(|(_, p)| p).unwrap_or(target)
}

/// Gộp phần ngắn hơn [`MIN_PART_SEC`] vào phần trước (khi gộp xong vẫn ≤
/// `max_sec` + dung sai); `bounds` là các biên `[0, c1, c2, …, duration]`.
pub fn merge_short_parts(bounds: &[f64], max_sec: f64) -> Vec<Span> {
    let mut parts: Vec<Span> = Vec::new();
    for w in bounds.windows(2) {
        let (s, e) = (w[0], w[1]);
        if e - s + EPS < MIN_PART_SEC {
            if let Some(last) = parts.last_mut() {
                if e - last.0 <= max_sec + SPLIT_TOLERANCE_SEC {
                    last.1 = e;
                    continue;
                }
            }
        }
        parts.push((s, e));
    }
    parts
}

/// Điểm cắt kéo tay trên UI (thời điểm tuyệt đối trên audio) → các phần.
///
/// Sắp xếp, bỏ điểm trùng/ngoài audio; có phần vượt `max_sec` + dung sai →
/// `Err` (kèm lý do) để caller quay về chia tự động; phần < 5s được gộp như
/// hàm tự động.
pub fn plan_from_cuts(audio_duration: f64, max_sec: f64, cuts: &[f64]) -> Result<Vec<Span>, String> {
    if audio_duration <= 0.0 || !audio_duration.is_finite() {
        return Err("Audio không có thời lượng để chia".into());
    }
    let mut pts: Vec<f64> = cuts
        .iter()
        .copied()
        .filter(|c| c.is_finite() && *c > EPS && *c < audio_duration - EPS)
        .collect();
    pts.sort_by(|a, b| a.total_cmp(b));
    pts.dedup_by(|a, b| (*b - *a).abs() < 0.05);
    if pts.is_empty() {
        return Ok(vec![(0.0, audio_duration)]);
    }
    if !max_sec.is_finite() || max_sec <= 0.0 {
        return Err("Preset này không giới hạn thời lượng".into());
    }
    let mut bounds: Vec<f64> = Vec::with_capacity(pts.len() + 2);
    bounds.push(0.0);
    bounds.extend(pts);
    bounds.push(audio_duration);
    for w in bounds.windows(2) {
        if w[1] - w[0] > max_sec + SPLIT_TOLERANCE_SEC {
            return Err(format!(
                "Có phần dài {} vượt giới hạn {}",
                fmt_secs(w[1] - w[0]),
                fmt_secs(max_sec)
            ));
        }
    }
    Ok(merge_short_parts(&bounds, max_sec))
}

/// Dời phụ đề về timeline của một phần (B2): trừ `start`, cắt lại trong
/// `[0, len]`, bỏ câu nằm hoàn toàn ngoài phần. Câu vượt qua điểm cắt bị
/// chụt lại ở biên (không hiện nửa câu ở phần khác).
pub fn shift_cues(cues: Vec<crate::subtitle::Cue>, start: f64, len: f64) -> Vec<crate::subtitle::Cue> {
    cues.into_iter()
        .filter_map(|c| {
            let (s, e) = (c.start - start, c.end - start);
            if e <= 0.0 || s >= len {
                return None;
            }
            let mut c = c;
            c.start = s.max(0.0);
            c.end = e.min(len);
            Some(c)
        })
        .collect()
}

/// `185.4` → `"3:05"`; `3725.0` → `"1:02:05"` (dùng trong thông báo lỗi / log).
pub fn fmt_secs(secs: f64) -> String {
    let total = secs.round().max(0.0) as u64;
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Parse stderr của `silencedetect` thành các khoảng im lặng `(start, end)`.
pub fn parse_silencedetect(stderr: &str) -> Vec<Span> {
    let mut out = Vec::new();
    let mut start: Option<f64> = None;
    for line in stderr.lines() {
        if let Some(rest) = line.split("silence_start:").nth(1) {
            if let Some(v) = first_number(rest) {
                start = Some(v);
            }
        } else if let Some(rest) = line.split("silence_end:").nth(1) {
            if let Some(v) = first_number(rest) {
                if let Some(s) = start.take() {
                    if v > s {
                        out.push((s, v));
                    }
                }
            }
        }
    }
    out
}

fn first_number(s: &str) -> Option<f64> {
    s.trim()
        .split(|c: char| c.is_whitespace() || c == '|')
        .next()
        .filter(|t| !t.is_empty())
        .and_then(|t| t.parse::<f64>().ok())
}

/// Tham số ffmpeg dò im lặng: `ffmpeg -i audio -af <filter> -f null -`.
/// `filter` ví dụ [`SILENCE_FILTER`] (chia phần) hoặc `noise=-32dB:d=0.35` (ASR).
pub fn build_silence_detect_args(audio: &Path, filter: &str) -> Vec<String> {
    vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "info".into(),
        "-nostats".into(),
        "-i".into(),
        audio.to_string_lossy().into_owned(),
        "-af".into(),
        filter.into(),
        "-f".into(),
        "null".into(),
        "-".into(),
    ]
}

/// Bản tổng quát: dò im lặng với bộ lọc tuỳ ý (dùng chung cho chia phần và
/// phụ đề tự động — một runner duy nhất, có token huỷ).
pub async fn detect_silences_with(
    audio: &Path,
    filter: &str,
    cancel: &CancellationToken,
) -> anyhow::Result<Vec<Span>> {
    let mut cmd = Command::new(crate::ffmpeg::ffmpeg_bin().clone());
    cmd.args(build_silence_detect_args(audio, filter))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);

    let mut child = cmd.spawn().context("Không chạy được ffmpeg để dò im lặng")?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| anyhow::anyhow!("ffmpeg không mở được stderr"))?;
    let stderr_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        use tokio::io::AsyncReadExt;
        let mut reader = stderr;
        let _ = reader.read_to_end(&mut buf).await;
        String::from_utf8_lossy(&buf).into_owned()
    });

    let status = tokio::select! {
        status = child.wait() => status,
        _ = cancel.cancelled() => {
            let _ = child.start_kill();
            return Err(anyhow::anyhow!("Đã huỷ"));
        }
    };
    let stderr = stderr_task.await.unwrap_or_default();
    if cancel.is_cancelled() {
        return Err(anyhow::anyhow!("Đã huỷ"));
    }
    let status = status.context("Không chờ được ffmpeg dò im lặng")?;
    if !status.success() {
        anyhow::bail!("ffmpeg dò im lặng lỗi: {}", stderr.lines().last().unwrap_or("(không có chi tiết)"));
    }
    Ok(parse_silencedetect(&stderr))
}

/// B4: bản chạy đồng bộ (std) của [`detect_silences_with`] — dùng trong
/// `spawn_blocking` cho endpoint `/api/audio-silence` (yêu cầu ngắn, không
/// cần token huỷ). Cùng args (`build_silence_detect_args`) và parser.
pub fn detect_silences_blocking(audio: &Path, filter: &str) -> anyhow::Result<Vec<Span>> {
    let out = std::process::Command::new(crate::ffmpeg::ffmpeg_bin().clone())
        .args(build_silence_detect_args(audio, filter))
        .output()
        .context("Không chạy được ffmpeg để dò im lặng")?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    if !out.status.success() {
        anyhow::bail!(
            "ffmpeg dò im lặng lỗi: {}",
            stderr.lines().last().unwrap_or("(không có chi tiết)")
        );
    }
    Ok(parse_silencedetect(&stderr))
}

// ---------------------------------------------------------------------------
// K3: cache dò im lặng theo hash nội dung file + bộ lọc
// ---------------------------------------------------------------------------

/// Trần tổng dung lượng cache trong `<data>/cache/silence/` (mục là JSON
/// vài KB nhưng audio vài giờ mất vài phút để dò — cache đáng giá).
pub const SILENCE_CACHE_MAX_BYTES: u64 = 8 * 1024 * 1024;

/// Hash NỘI DUNG file + bộ lọc → khoá cache. Đọc 1 MiB/lần (~0,3s cho file
/// 100 MB) và giúp cache trúng GIỮA CÁC JOB: file được chép vào workspace
/// với mtime mới nên hash theo mtime sẽ luôn trượt.
fn silence_cache_key(audio: &Path, filter: &str) -> std::io::Result<u64> {
    use std::hash::{Hash, Hasher};
    use std::io::Read;
    let mut f = std::fs::File::open(audio)?;
    let mut h = std::hash::DefaultHasher::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.write(&buf[..n]);
    }
    filter.hash(&mut h);
    Ok(h.finish())
}

fn silence_cache_dir() -> std::path::PathBuf {
    crate::datadir::data_dir().join("cache").join("silence")
}

/// K3: dò im lặng CÓ CACHE theo (hash nội dung file + bộ lọc). Trúng cache
/// thì không chạy ffmpeg (audio vài giờ xem lại bao nhiêu lần cũng nhanh);
/// thiếu thì dò rồi ghi vào cache (tự xoá mục cũ nhất khi vượt
/// [`SILENCE_CACHE_MAX_BYTES`]).
pub async fn detect_silences_cached(
    audio: &Path,
    filter: &str,
    cancel: &CancellationToken,
) -> anyhow::Result<Vec<Span>> {
    // Hash nội dung file vài giờ có thể mất hàng giây — chạy ngoài runtime
    // tokio để không khoá worker (các job khác vẫn chạy trong lúc đó).
    let audio_buf = audio.to_path_buf();
    let filter_buf = filter.to_string();
    let key = tokio::task::spawn_blocking(move || silence_cache_key(&audio_buf, &filter_buf))
        .await
        .map_err(|e| anyhow::anyhow!("Lỗi task hash audio: {e}"))?
        .map_err(|e| anyhow::anyhow!("Không đọc được {} để hash: {e}", audio.display()))?;
    let dir = silence_cache_dir();
    let file = dir.join(format!("{key:016x}.json"));
    if let Ok(text) = tokio::fs::read_to_string(&file).await {
        if let Ok(spans) = serde_json::from_str::<Vec<Span>>(&text) {
            tracing::debug!(target: "radio_video_merger::split", "Dò im lặng: trúng cache {}", file.display());
            return Ok(spans);
        }
    }
    let spans = detect_silences_with(audio, filter, cancel).await?;
    if !cancel.is_cancelled() {
        if let Err(e) = write_silence_cache(&dir, &file, &spans).await {
            tracing::warn!(target: "radio_video_merger::split", "Không ghi cache im lặng {}: {e}", file.display());
        }
    }
    Ok(spans)
}

/// Ghi 1 mục cache rồi gọt tổng dung lượng về dưới trần (xoá cũ nhất trước).
async fn write_silence_cache(dir: &Path, file: &Path, spans: &[Span]) -> std::io::Result<()> {
    tokio::fs::create_dir_all(dir).await?;
    let text = serde_json::to_string(spans).map_err(std::io::Error::other)?;
    tokio::fs::write(file, text + "\n").await?;
    trim_silence_cache(dir, SILENCE_CACHE_MAX_BYTES).await
}

/// Xoá mục cũ nhất (theo mtime) tới khi tổng ≤ `max_bytes` — hàm riêng để
/// test được với trần nhỏ.
async fn trim_silence_cache(dir: &Path, max_bytes: u64) -> std::io::Result<()> {
    let mut entries: Vec<(std::path::PathBuf, u64, std::time::SystemTime)> = Vec::new();
    let mut rd = tokio::fs::read_dir(dir).await?;
    while let Some(e) = rd.next_entry().await? {
        let meta = e.metadata().await?;
        entries.push((e.path(), meta.len(), meta.modified().unwrap_or(std::time::SystemTime::UNIX_EPOCH)));
    }
    let mut total: u64 = entries.iter().map(|(_, s, _)| *s).sum();
    if total <= max_bytes {
        return Ok(());
    }
    entries.sort_by_key(|(_, _, t)| *t);
    for (p, s, _) in entries {
        if total <= max_bytes {
            break;
        }
        if tokio::fs::remove_file(&p).await.is_ok() {
            total = total.saturating_sub(s);
        }
    }
    Ok(())
}

/// B4: gợi ý trim từ các khoảng im lặng: bỏ im lặng nối tiếp từ đầu file và
/// im lặng kéo dài tới hết file (các đoạn im cách nhau ≤ 0.3s tính là một),
/// giữ đệm 0.1s hai bên để không mất âm đầu/cuối. Không có im lặng đầu/cuối
/// hoặc đoạn còn lại dưới 1s → `(0, duration)` (không trim).
pub fn suggest_trim(silences: &[Span], duration: f64) -> (f64, f64) {
    const PAD: f64 = 0.1;
    const GAP: f64 = 0.3;
    let mut start = 0.0;
    for (s, e) in silences {
        if *s <= start + GAP {
            start = start.max(*e);
        } else {
            break;
        }
    }
    let mut end = duration;
    for (s, e) in silences.iter().rev() {
        if *e >= end - GAP {
            end = end.min(*s);
        } else {
            break;
        }
    }
    let (start, end) = ((start - PAD).max(0.0), (end + PAD).min(duration));
    if end - start < 1.0 {
        (0.0, duration)
    } else {
        (start, end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-3
    }

    fn assert_valid(parts: &[Span], duration: f64, max_sec: f64) {
        assert!(!parts.is_empty());
        assert!(close(parts[0].0, 0.0), "phần đầu phải bắt đầu từ 0: {parts:?}");
        assert!(close(parts[parts.len() - 1].1, duration), "phần cuối phải kết thúc ở hết audio: {parts:?}");
        for w in parts.windows(2) {
            assert!(close(w[0].1, w[1].0), "các phần phải nối liền: {parts:?}");
        }
        for (s, e) in parts {
            assert!(e - s <= max_sec + SPLIT_TOLERANCE_SEC + 1e-3, "phần {s}-{e} vượt giới hạn {max_sec}");
        }
    }

    // 8:20 / 3:00 → 3 phần đều nhau.
    #[test]
    fn phan_bon_phut_khoanghai_chia_ba_phan_deu() {
        let parts = plan_splits(500.0, 180.0, &[]);
        assert_eq!(parts.len(), 3);
        assert_valid(&parts, 500.0, 180.0);
        let lens: Vec<f64> = parts.iter().map(|(s, e)| e - s).collect();
        for l in &lens {
            assert!(close(*l, 500.0 / 3.0), "phần phải đều nhau: {lens:?}");
        }
    }

    // K1: dung sai 0.5s — audio chỉ vượt giới hạn dưới 0.5s thì KHÔNG thêm phần.
    #[test]
    fn dung_sai_khong_sinh_them_phan() {
        // 30:00 đúng giới hạn → 10 phần 3:00.
        assert_eq!(plan_splits(1800.0, 180.0, &[]).len(), 10);
        // 30:00.046 (86402208 mẫu @ 48kHz — audio E2E 30 phút): 11 phần chỉ để
        // chứa 0.046s cuối là thừa → vẫn 10 phần, mỗi phần 180.0046s.
        let parts = plan_splits(1800.046, 180.0, &[]);
        assert_eq!(parts.len(), 10, "{parts:?}");
        assert_valid(&parts, 1800.046, 180.0);
        // Vượt quá 0.5s → thêm phần.
        let parts = plan_splits(1800.6, 180.0, &[]);
        assert_eq!(parts.len(), 11);
        assert_valid(&parts, 1800.6, 180.0);
        // 3:00.4 vẫn vừa giới hạn → 1 phần; 3:00.6 → 2 phần.
        assert_eq!(plan_splits(180.4, 180.0, &[]), vec![(0.0, 180.4)]);
        let parts = plan_splits(180.6, 180.0, &[]);
        assert_eq!(parts.len(), 2);
        assert_valid(&parts, 180.6, 180.0);
    }

    // Tổng độ dài ≤ max × n + 0.5s → đúng n phần; vượt ngưỡng dung sai → n+1 phần.
    #[test]
    fn dung_sai_ap_dung_cho_moi_so_phan() {
        for n in 1..=6u64 {
            let base = 180.0 * n as f64;
            assert_eq!(plan_splits(base + 0.4, 180.0, &[]).len(), n as usize, "{n} phần + 0.4s");
            assert_eq!(plan_splits(base + 0.6, 180.0, &[]).len(), n as usize + 1, "{n} phần + 0.6s");
        }
        // Giới hạn nhỏ hơn: 95s / 30s → 4 phần; 95s / 60s → 2 phần (E2E K2).
        assert_eq!(plan_splits(95.0, 30.0, &[]).len(), 4);
        assert_eq!(plan_splits(95.0, 60.0, &[]).len(), 2);
    }

    #[test]
    fn khong_co_im_lang_cat_dung_moc() {
        let parts = plan_splits(500.0, 180.0, &[]);
        assert!(close(parts[0].1, 166.667));
        assert!(close(parts[1].1, 333.333));
        // Im lặng quá xa mốc (ngoài ±15% = ±25s) cũng bị bỏ qua.
        let parts_far = plan_splits(500.0, 180.0, &[(120.0, 121.0)]);
        assert!(close(parts_far[0].1, 166.667));
    }

    // Có im lặng gần mốc → cắt tại im lặng (giữa đoạn im lặng).
    #[test]
    fn co_im_lang_gan_moc_cat_tai_im_lang() {
        let parts = plan_splits(500.0, 180.0, &[(175.0, 176.2), (330.0, 331.0)]);
        assert_eq!(parts.len(), 3);
        assert_valid(&parts, 500.0, 180.0);
        assert!(close(parts[0].1, 175.6), "cắt giữa đoạn im lặng: {:?}", parts[0]);
        assert!(close(parts[1].1, 330.5), "mốc nằm ngoài im lặng → cắt giữa im lặng: {:?}", parts[1]);
    }

    // Mốc nằm trong đoạn im lặng → cắt đúng mốc (vẫn là trong im lặng).
    #[test]
    fn moc_nam_trong_im_lang_cat_dung_moc() {
        let parts = plan_splits(500.0, 180.0, &[(160.0, 172.0)]);
        assert!(close(parts[0].1, 500.0 / 3.0));
    }

    // Hai đoạn im lặng cùng trong khoảng → lấy đoạn gần mốc nhất.
    #[test]
    fn hai_doan_im_lang_lay_gan_nhat() {
        let parts = plan_splits(500.0, 180.0, &[(150.0, 151.0), (168.0, 169.0)]);
        assert!(close(parts[0].1, 168.5));
    }

    // Im lặng gần mốc nhưng dời tới đó làm phần cuối quá ngắn → bỏ, cắt đúng mốc.
    #[test]
    fn im_lang_lam_phan_qua_ngan_bi_bo() {
        // 11s / 10s → 2 phần 5.5s; im lặng 6.0–6.6 gần mốc nhưng cắt tại 6.3 để
        // lại phần cuối 4.7s < 5s.
        let parts = plan_splits(11.0, 10.0, &[(6.0, 6.6)]);
        assert_eq!(parts.len(), 2);
        assert!(close(parts[0].1, 5.5));
        assert_valid(&parts, 11.0, 10.0);
    }

    // Audio vừa đúng giới hạn → 1 phần.
    #[test]
    fn audio_vua_dung_gioi_han_mot_phan() {
        let parts = plan_splits(180.0, 180.0, &[(90.0, 91.0)]);
        assert_eq!(parts, vec![(0.0, 180.0)]);
    }

    // Phần cuối quá ngắn → gộp vào phần trước (kéo tay tạo 4 phần, phần cuối
    // 3.5s; gộp xong 8.5s vẫn ≤ 10s).
    #[test]
    fn phan_cuoi_qua_ngan_bi_gop() {
        let parts = plan_from_cuts(25.0, 10.0, &[8.0, 16.5, 21.5]).unwrap();
        assert_eq!(parts, vec![(0.0, 8.0), (8.0, 16.5), (16.5, 25.0)]);
        // Hàm thuần gộp: phần giữa 2s bị gộp vào phần trước.
        let merged = merge_short_parts(&[0.0, 9.0, 11.0, 20.0], 12.0);
        assert_eq!(merged, vec![(0.0, 11.0), (11.0, 20.0)]);
    }

    // Gộp mà vượt giới hạn thì không gộp (giới hạn là cứng).
    #[test]
    fn gop_vuot_gioi_han_thi_khong_gop() {
        let merged = merge_short_parts(&[0.0, 8.0, 10.0], 9.0);
        assert_eq!(merged, vec![(0.0, 8.0), (8.0, 10.0)]);
        // 6s / 5s → 2 phần 3s: quá ngắn nhưng gộp lại thành 6s > 5s → giữ nguyên.
        let parts = plan_splits(6.0, 5.0, &[]);
        assert_eq!(parts, vec![(0.0, 3.0), (3.0, 6.0)]);
    }

    // Preview: cùng kết quả với plan_splits + cờ im lặng đúng từng điểm cắt.
    #[test]
    fn plan_splits_detailed_khop_plan_splits() {
        let silences = [(175.0, 176.2), (330.0, 331.0)];
        let plain = plan_splits(500.0, 180.0, &silences);
        let detail = plan_splits_detailed(500.0, 180.0, &silences);
        assert_eq!(detail.parts, plain);
        assert_eq!(detail.cuts.len(), detail.parts.len() - 1);
        assert_eq!(detail.cuts.len(), detail.silence_snapped.len());
        for (cut, snapped) in detail.cuts.iter().zip(&detail.silence_snapped) {
            let in_silence = silences.iter().any(|(s, e)| *cut > s + EPS && *cut < e - EPS);
            assert_eq!(*snapped, in_silence, "cut {cut}");
        }
        assert!(detail.silence_snapped.iter().all(|s| *s));
    }

    #[test]
    fn plan_splits_detailed_khong_co_im_lang_khong_snapped() {
        let detail = plan_splits_detailed(25.0, 10.0, &[]);
        assert_eq!(detail.parts.len(), 3);
        assert_eq!(detail.cuts.len(), 2);
        assert!(detail.silence_snapped.iter().all(|s| !*s));
        // Audio không vượt giới hạn → một phần, không điểm cắt.
        let one = plan_splits_detailed(8.0, 10.0, &[]);
        assert_eq!(one.parts, vec![(0.0, 8.0)]);
        assert!(one.cuts.is_empty() && one.silence_snapped.is_empty());
    }

    // Audio ngắn hơn giới hạn → không chia (dù có im lặng).
    #[test]
    fn audio_ngan_hon_gioi_han_khong_chia() {
        let parts = plan_splits(100.0, 180.0, &[(50.0, 51.0)]);
        assert_eq!(parts, vec![(0.0, 100.0)]);
        // max_sec = 0 / âm = không giới hạn.
        assert_eq!(plan_splits(100.0, 0.0, &[]), vec![(0.0, 100.0)]);
        assert_eq!(plan_splits(100.0, -1.0, &[]), vec![(0.0, 100.0)]);
    }

    #[test]
    fn thoi_luong_khong_hop_le_tra_rong() {
        assert!(plan_splits(0.0, 180.0, &[]).is_empty());
        assert!(plan_splits(-5.0, 180.0, &[]).is_empty());
        assert!(plan_splits(f64::NAN, 180.0, &[]).is_empty());
    }

    // Vài tỉ lệ thực tế: không phần nào vượt giới hạn (+ dung sai), phủ kín
    // audio. Số phần = ceil((thời lượng − 0.5s) / giới hạn).
    #[test]
    fn cac_ti_le_thuc_te_deu_hop_le() {
        for (d, max) in [(500.0_f64, 180.0_f64), (185.0, 180.0), (365.0, 180.0), (1000.0, 90.0), (25.0, 10.0), (10800.0, 600.0)] {
            let n = ((d - SPLIT_TOLERANCE_SEC) / max).ceil() as usize;
            let parts = plan_splits(d, max, &[]);
            assert_eq!(parts.len(), n, "{d}s / {max}s");
            assert_valid(&parts, d, max);
        }
    }

    // Dồn đủ nhiều im lặng để mọi mốc đều dời vẫn phải hợp lệ.
    #[test]
    fn dich_moc_van_giu_dung_gioi_han() {
        let silences: Vec<Span> = (1..40).map(|i| (i as f64 * 25.0 + 7.0, i as f64 * 25.0 + 8.5)).collect();
        for (d, max) in [(1000.0, 90.0), (500.0, 180.0), (95.0, 90.0), (12.0, 10.0)] {
            let parts = plan_splits(d, max, &silences);
            assert_valid(&parts, d, max);
        }
    }

    #[test]
    fn plan_from_cuts_loi_khi_vuot_gioi_han() {
        let err = plan_from_cuts(25.0, 10.0, &[12.0, 22.0]).unwrap_err();
        assert!(err.contains("vượt giới hạn"), "{err}");
        // Điểm ngoài audio / trùng được bỏ qua; không còn điểm → 1 phần.
        assert_eq!(plan_from_cuts(25.0, 10.0, &[-3.0, 30.0]).unwrap(), vec![(0.0, 25.0)]);
        assert_eq!(plan_from_cuts(25.0, 10.0, &[8.0, 8.01, 16.0]).unwrap().len(), 3);
        assert!(plan_from_cuts(0.0, 10.0, &[8.0]).is_err());
        // Phần vượt giới hạn không quá 0.5s vẫn nhận (cùng dung sai với chia tự động).
        assert_eq!(
            plan_from_cuts(25.0, 10.0, &[10.4, 20.0]).unwrap(),
            vec![(0.0, 10.4), (10.4, 20.0), (20.0, 25.0)]
        );
    }

    #[test]
    fn parse_silencedetect_doc_dung_dong() {
        let stderr = "ffmpeg version 7.1.5\n\
            [silencedetect @ 0x55d] silence_start: 12.3456\n\
            [silencedetect @ 0x55d] silence_end: 13.5678 | silence_duration: 1.2222\n\
            [silencedetect @ 0x55d] silence_start: 40\n\
            [silencedetect @ 0x55d] silence_end: 41.5 | silence_duration: 1.5\n";
        assert_eq!(parse_silencedetect(stderr), vec![(12.3456, 13.5678), (40.0, 41.5)]);
        // Im lặng chưa kết thúc (chạy tới hết file) → bỏ.
        assert_eq!(parse_silencedetect("silence_start: 5\n"), Vec::<Span>::new());
        assert!(parse_silencedetect("").is_empty());
    }

    #[test]
    fn silence_detect_args_dung_bo_loc() {
        let args = build_silence_detect_args(Path::new("/tmp/a.mp3"), "silencedetect=noise=-32dB:d=0.35");
        assert!(args.join(" ").contains("-af silencedetect=noise=-32dB:d=0.35"));
        let args = build_silence_detect_args(Path::new("/tmp/a.mp3"), SILENCE_FILTER);
        let joined = args.join(" ");
        assert!(joined.contains("-af silencedetect=noise=-35dB:d=0.4"), "{joined}");
        assert!(joined.ends_with("-f null -"), "{joined}");
    }

    #[test]
    fn shift_cues_doi_phu_de_ve_phan() {
        use crate::subtitle::Cue;
        let cue = |s: f64, e: f64, t: &str| Cue { start: s, end: e, text: t.into() };
        let cues = vec![cue(0.0, 3.0, "a"), cue(7.0, 9.5, "b"), cue(9.5, 12.0, "c"), cue(16.0, 20.0, "d")];
        // Phần [8, 16): "a" ngoài, "b" chụt về 0, "c" giữ, "d" ngoài.
        let shifted = shift_cues(cues, 8.0, 8.0);
        assert_eq!(shifted.len(), 2);
        assert_eq!((shifted[0].start, shifted[0].end, shifted[0].text.as_str()), (0.0, 1.5, "b"));
        assert_eq!((shifted[1].start, shifted[1].end, shifted[1].text.as_str()), (1.5, 4.0, "c"));
        // Câu vượt qua cuối phần bị chụt về đúng độ dài phần.
        let shifted = shift_cues(vec![cue(10.0, 20.0, "x")], 8.0, 8.0);
        assert_eq!((shifted[0].start, shifted[0].end), (2.0, 8.0));
        assert!(shift_cues(vec![cue(0.0, 3.0, "a")], 8.0, 8.0).is_empty());
    }

    #[test]
    fn fmt_secs_dinh_dang_phut_gio() {
        assert_eq!(fmt_secs(500.0), "8:20");
        assert_eq!(fmt_secs(180.0), "3:00");
        assert_eq!(fmt_secs(59.6), "1:00");
        assert_eq!(fmt_secs(3725.0), "1:02:05");
    }

    // ==== B4: gợi ý trim đầu/cuối từ im lặng ================================

    #[test]
    fn suggest_trim_cat_im_lang_dau_va_cuoi() {
        let (s, e) = suggest_trim(&[(0.0, 0.8), (20.8, 24.8)], 24.8);
        assert!(close(s, 0.7), "{s}");
        assert!(close(e, 20.9), "{e}");
    }

    #[test]
    fn suggest_trim_khong_co_im_lang_giu_nguyen() {
        assert_eq!(suggest_trim(&[], 25.0), (0.0, 25.0));
        assert_eq!(suggest_trim(&[(5.0, 6.0)], 25.0), (0.0, 25.0), "im lặng ở giữa không tính");
    }

    #[test]
    fn suggest_trim_chi_dau_hoac_chi_cuoi() {
        let (s, e) = suggest_trim(&[(0.0, 1.2)], 25.0);
        assert!(close(s, 1.1) && close(e, 25.0), "{s} {e}");
        let (s, e) = suggest_trim(&[(24.0, 25.0)], 25.0);
        assert!(close(s, 0.0) && close(e, 24.1), "{s} {e}");
    }

    #[test]
    fn suggest_trim_noi_cac_doan_im_cach_nhau_ngan() {
        // im 0–0.3, tiếng 0.2s, im 0.5–1.2 → coi như im lặng dẫn nhập tới 1.2
        let (s, e) = suggest_trim(&[(0.0, 0.3), (0.5, 1.2), (10.0, 10.5)], 20.0);
        assert!(close(s, 1.1), "{s}");
        assert_eq!(e, 20.0);
        // Đoạn im cách đầu file 0.5s (> 0.3s) không phải im lặng dẫn nhập.
        assert_eq!(suggest_trim(&[(0.5, 1.5)], 20.0), (0.0, 20.0));
    }

    #[test]
    fn suggest_trim_toan_bo_im_hoac_con_qua_ngan_thi_khong_trim() {
        assert_eq!(suggest_trim(&[(0.0, 5.0)], 5.0), (0.0, 5.0), "cả file im → không trim");
        assert_eq!(suggest_trim(&[(0.0, 4.5)], 5.0), (0.0, 5.0), "còn 0.5s < 1s → không trim");
    }

    // ==== K3: chiến lược chia — giới hạn lập kế hoạch theo chiến lược =======

    #[test]
    fn k3_gioi_han_ke_hoach_theo_chien_luoc() {
        use crate::jobs::SplitOptions;
        let s = |strategy: &str, minutes: Option<u64>| SplitOptions {
            strategy: strategy.into(),
            target_minutes: minutes,
            ..Default::default()
        };
        // platform_max (mặc định) → giới hạn nền tảng.
        assert_eq!(s("platform_max", None).plan_limit_sec(None, Some(600)), 600.0);
        assert_eq!(s("platform_max", None).plan_limit_sec(None, None), 0.0);
        // recommended → mức khuyến nghị nếu có, không có thì giới hạn nền tảng.
        assert_eq!(s("recommended", None).plan_limit_sec(Some(180), Some(1200)), 180.0);
        assert_eq!(s("recommended", None).plan_limit_sec(None, Some(1200)), 1200.0);
        assert_eq!(s("recommended", None).plan_limit_sec(Some(0), Some(1200)), 1200.0);
        // target_minutes → min(N phút, giới hạn nền tảng); không giới hạn → N phút.
        assert_eq!(s("target_minutes", Some(5)).plan_limit_sec(None, Some(600)), 300.0);
        assert_eq!(s("target_minutes", Some(5)).plan_limit_sec(None, Some(200)), 200.0);
        assert_eq!(s("target_minutes", Some(5)).plan_limit_sec(None, None), 300.0);
        assert_eq!(s("target_minutes", None).plan_limit_sec(None, Some(600)), 0.0);
    }

    #[test]
    fn k3_min_platform_audio_sec() {
        assert_eq!(MIN_PLATFORM_AUDIO_SEC, 3.0);
    }

    // ==== K3: cache dò im lặng ==============================================

    #[test]
    fn silence_cache_key_theo_noi_dung_va_bo_loc() {
        let dir = std::env::temp_dir().join(format!("rvm_silence_key_{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.wav");
        std::fs::write(&a, b"noi dung giong nhau").unwrap();
        let b = dir.join("b.wav"); // TÊN KHÁC, nội dung giống → cùng khoá
        std::fs::write(&b, b"noi dung giong nhau").unwrap();
        let k1 = silence_cache_key(&a, SILENCE_FILTER).unwrap();
        assert_eq!(k1, silence_cache_key(&b, SILENCE_FILTER).unwrap(), "hash theo nội dung, không theo tên/mtime");
        assert_ne!(k1, silence_cache_key(&a, TRIM_SILENCE_FILTER).unwrap(), "bộ lọc khác → khoá khác");
        std::fs::write(&a, b"noi dung khac").unwrap();
        assert_ne!(k1, silence_cache_key(&a, SILENCE_FILTER).unwrap(), "nội dung đổi → khoá đổi");
        assert!(silence_cache_key(&dir.join("khong-co.wav"), SILENCE_FILTER).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn silence_cache_ghi_doc_lai_va_got_tran() {
        let dir = std::env::temp_dir().join(format!("rvm_silence_cache_{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let spans: Vec<Span> = vec![(1.0, 2.5), (10.0, 11.0)];
        write_silence_cache(&dir, &dir.join("aa.json"), &spans).await.unwrap();
        let text = std::fs::read_to_string(dir.join("aa.json")).unwrap();
        assert_eq!(serde_json::from_str::<Vec<Span>>(&text).unwrap(), spans, "ghi đọc nguyên vẹn");
        // Ghi thêm mục thứ hai (trần mặc định 8 MB → thành công).
        write_silence_cache(&dir, &dir.join("bb.json"), &spans).await.unwrap();
        // Gọt với trần nhỏ → mọi mục bị xoá cho tới khi tổng ≤ 1 byte.
        trim_silence_cache(&dir, 1).await.unwrap();
        let con_lai: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().collect();
        assert!(con_lai.is_empty(), "trần 1 byte → xoá hết, còn {:?} mục", con_lai.len());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn trim_silence_filter_nhạy_hon_chia_phan() {
        assert!(TRIM_SILENCE_FILTER.starts_with("silencedetect="));
        assert_ne!(TRIM_SILENCE_FILTER, SILENCE_FILTER);
    }
}
