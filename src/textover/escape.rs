//! Escape đường dẫn cho FFmpeg (bắt buộc đa nền tảng), nguyên văn từ
//! `textover.rs`.


use std::borrow::Cow;

use std::path::{Path};

// ---------------------------------------------------------------------------
// Escape đường dẫn cho FFmpeg (bắt buộc đa nền tảng)
// ---------------------------------------------------------------------------

/// Escape đường dẫn file khi nhúng vào filtergraph (`-vf`, `-filter_complex`):
/// drawtext `textfile=`/`fontfile=`, subtitles `filename=`…
///
/// Trong filtergraph, `:` phân tách tham số và `\` là ký tự thoát, nên với
/// đường dẫn Windows tuyệt đối:
/// - `\` đổi thành `/` (tránh bị hiểu là escape sequence);
/// - `:` của ổ đĩa (`C:`) escape thành `C\:` để không cắt đôi tham số.
///
/// Giá trị trả về nằm **bên trong** cặp nháy đơn `'…'` của tham số —
/// dấu nháy đơn trong tên file (hiếm) cũng được escape `\'`.
pub fn escape_filter_path(path: &Path) -> Cow<'_, str> {
    let s = path.to_string_lossy();
    if !s.contains(['\\', ':', '\'']) {
        return s;
    }
    // `/` an toàn tuyệt đối trong filtergraph (kể cả Windows API chấp nhận).
    let s = s.replace('\\', "/");
    // Chỉ escape `:` của ổ đĩa (vị trí 2, sau chữ cái) — đường dẫn UNC
    // `//server/share` không chứa `:` nên không dính.
    let mut out = String::with_capacity(s.len() + 4);
    let bytes = s.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if b == b':' && i == 1 && bytes[0].is_ascii_alphabetic() {
            out.push_str("\\:");
        } else if b == b'\'' {
            out.push_str("\\'");
        } else {
            out.push(b as char);
        }
    }
    Cow::Owned(out)
}
