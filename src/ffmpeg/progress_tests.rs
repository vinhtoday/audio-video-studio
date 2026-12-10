//! Test đọc tiến độ và mã thời gian từ stderr của ffmpeg.


use super::*;

// ==== progress parsing ==================================================

#[test]
fn parse_progress_prefers_microseconds() {
    assert_eq!(parse_progress_line("out_time_us=1500000"), Some(1.5));
    assert_eq!(parse_progress_line("out_time_ms=1500000"), Some(1.5));
    assert_eq!(parse_progress_line("out_time=00:01:02.500"), Some(62.5));
    assert_eq!(parse_progress_line("frame=10"), None);
    assert_eq!(parse_progress_line("garbage"), None);
}

#[test]
fn parse_timecode_negative() {
    assert_eq!(parse_timecode("-00:00:01.000"), Some(-1.0));
    assert_eq!(parse_timecode("00:02:00.000"), Some(120.0));
    assert_eq!(parse_timecode("45.5"), Some(45.5));
}
