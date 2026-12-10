//! Test tải file theo khoảng byte (Range) của job (nguyên văn từ `routes.rs`).


use super::*;

#[test]
fn range_binh_thuong() {
    assert_eq!(parse_range("bytes=0-499", 1000), Some((0, 499)));
    assert_eq!(parse_range("bytes=500-", 1000), Some((500, 999)));
    assert_eq!(parse_range("bytes=0-0", 1000), Some((0, 0)));
}

#[test]
fn range_suffix() {
    // 500 byte cuối của file 1000: [500, 999].
    assert_eq!(parse_range("bytes=-500", 1000), Some((500, 999)));
    // suffix lớn hơn file → cả file.
    assert_eq!(parse_range("bytes=-2000", 1000), None);
    assert_eq!(parse_range("bytes=-0", 1000), None);
    // suffix đúng bằng file.
    assert_eq!(parse_range("bytes=-1000", 1000), Some((0, 999)));
}

#[test]
fn range_bien_gioi() {
    // end vượt total → kẹp về total-1.
    assert_eq!(parse_range("bytes=0-99999", 1000), Some((0, 999)));
    // start vượt total → None (416).
    assert_eq!(parse_range("bytes=1000-", 1000), None);
    assert_eq!(parse_range("bytes=2000-3000", 1000), None);
    // start > end.
    assert_eq!(parse_range("bytes=600-500", 1000), None);
    // thiếu prefix / rác.
    assert_eq!(parse_range("items=0-5", 1000), None);
    assert_eq!(parse_range("bytes=abc", 1000), None);
    // khoảng trắng quanh (curl/ffmpeg hay gửi).
    assert_eq!(parse_range(" bytes=0-499 ", 1000), Some((0, 499)));
}
