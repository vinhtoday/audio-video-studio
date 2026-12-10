//! Đọc dòng tiến độ và mã thời gian từ stderr của ffmpeg.


/// Parse 1 dòng `-progress` thành giây.
pub(super) fn parse_progress_line(line: &str) -> Option<f64> {
    let (key, value) = line.split_once('=')?;
    match key.trim() {
        "out_time_us" => value.trim().parse::<f64>().ok().map(|us| us / 1_000_000.0),
        // Quy ước legacy của ffmpeg: out_time_ms vẫn ghi micro giây.
        "out_time_ms" => value.trim().parse::<f64>().ok().map(|us| us / 1_000_000.0),
        "out_time" => parse_timecode(value.trim()),
        _ => None,
    }
}

/// "HH:MM:SS.ffffff" -> giây.
pub(super) fn parse_timecode(s: &str) -> Option<f64> {
    let negative = s.starts_with('-');
    let s = s.trim_start_matches('-');
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() > 3 {
        return None;
    }
    let mut total = 0.0;
    for part in parts {
        let v: f64 = part.parse().ok()?;
        total = total * 60.0 + v;
    }
    Some(if negative { -total } else { total })
}
