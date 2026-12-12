//! Đặt tên file output theo "Tên sản phẩm" người dùng nhập (A2).
//!
//! Toàn bộ hàm ở đây THUẦN (không IO) để unit test dễ; phần quét kho/chỉnh
//! tên file thật nằm ở `jobs.rs` + `routes.rs`. Nguyên tắc an toàn xuyên suốt:
//! **không bao giờ tin tên người dùng làm đường dẫn** — làm sạch về một chuỗi
//! không có ký tự phân tách thư mục (`/`, `\`) nên không thể path traversal.

use unicode_normalization::UnicodeNormalization;

/// Số ký tự tối đa của phần tên (không tính đuôi mở rộng do app tự gắn).
const MAX_NAME_CHARS: usize = 100;

// ---------------------------------------------------------------------------
// Làm sạch tên
// ---------------------------------------------------------------------------

/// Làm sạch tên người dùng thành "stem" an toàn dùng trong tên file.
///
/// - trim + chuẩn hoá Unicode NFC (GIỮ nguyên dấu tiếng Việt);
/// - xoá ký tự cấm của Windows/Linux: `< > : " / \ | ? *` và ký tự điều khiển;
/// - bỏ dấu chấm / khoảng trắng ở hai đầu;
/// - giới hạn [MAX_NAME_CHARS] ký tự (đếm theo ký tự, không phải byte);
/// - né tên dành riêng của Windows (CON, PRN, AUX, NUL, COM1-9, LPT1-9) bằng
///   cách thêm hậu tố `_`;
/// - rỗng sau khi làm sạch → `None` (gọi về tên mặc định).
pub fn sanitize_filename(input: &str) -> Option<String> {
    // 1. NFC + trim: "Kem chống nắng" ở dạng compose/decompose đều ra 1 chuỗi.
    let mut s: String = input.nfc().collect::<String>().trim().to_string();
    // 2. Xoá ký tự cấm + ký tự điều khiển (giữ mọi ký tự khác, kể cả dấu Việt).
    s = s
        .chars()
        .filter(|c| !is_forbidden(*c))
        .collect();
    // 3. Bỏ '.'/' ' ở hai đầu ("..name.." → "name"; ".." → rỗng).
    trim_edge_dots_spaces(&mut s);
    // 4. Giới hạn độ dài, rồi bỏ '.'/' ' cuối lần nữa (truncation có thể để lại).
    if s.chars().count() > MAX_NAME_CHARS {
        s = s.chars().take(MAX_NAME_CHARS).collect();
        trim_edge_dots_spaces(&mut s);
    }
    if s.is_empty() {
        return None;
    }
    // 5. Né tên dành riêng của Windows ("CON.mp4" cũng bị Windows chặn).
    if is_windows_reserved(&s) {
        s.push('_');
    }
    Some(s)
}

/// Ký tự cấm trong tên file trên Windows/Linux + ký tự điều khiển.
fn is_forbidden(c: char) -> bool {
    matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control()
}

/// Bỏ mọi '.' và ' ' ở đầu và cuối (in-place).
fn trim_edge_dots_spaces(s: &mut String) {
    while matches!(s.chars().next(), Some('.') | Some(' ')) {
        s.remove(0);
    }
    while matches!(s.chars().last(), Some('.') | Some(' ')) {
        s.pop();
    }
}

/// Tên dành riêng của Windows (đối chiếu không phân biệt hoa/thường):
/// CON, PRN, AUX, NUL, COM1-9, LPT1-9. (COM10/LPT10 không nằm trong danh sách.)
fn is_windows_reserved(s: &str) -> bool {
    let up = s.to_ascii_uppercase();
    if matches!(up.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    for prefix in ["COM", "LPT"] {
        if let Some(rest) = up.strip_prefix(prefix) {
            if rest.len() == 1 && rest.chars().all(|c| c.is_ascii_digit()) {
                return true;
            }
        }
    }
    false
}

// ---------------------------------------------------------------------------
// Bỏ dấu tiếng Việt
// ---------------------------------------------------------------------------

/// Bỏ dấu tiếng Việt: `đ→d`, `Đ→D`, mọi nguyên âm có dấu/thanh về chữ cái
/// gốc, khoảng trắng thành `-`. Ký tự khác giữ nguyên.
pub fn remove_diacritics(input: &str) -> String {
    input
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ắ' | 'ằ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ấ'
            | 'ầ' | 'ẩ' | 'ẫ' | 'ậ' => 'a',
            'Á' | 'À' | 'Ả' | 'Ã' | 'Ạ' | 'Ă' | 'Ắ' | 'Ằ' | 'Ẳ' | 'Ẵ' | 'Ặ' | 'Â' | 'Ấ'
            | 'Ầ' | 'Ẩ' | 'Ẫ' | 'Ậ' => 'A',
            'é' | 'è' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ế' | 'ề' | 'ể' | 'ễ' | 'ệ' => 'e',
            'É' | 'È' | 'Ẻ' | 'Ẽ' | 'Ẹ' | 'Ê' | 'Ế' | 'Ề' | 'Ể' | 'Ễ' | 'Ệ' => 'E',
            'í' | 'ì' | 'ỉ' | 'ĩ' | 'ị' => 'i',
            'Í' | 'Ì' | 'Ỉ' | 'Ĩ' | 'Ị' => 'I',
            'ó' | 'ò' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ố' | 'ồ' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ớ'
            | 'ờ' | 'ở' | 'ỡ' | 'ợ' => 'o',
            'Ó' | 'Ò' | 'Ỏ' | 'Õ' | 'Ọ' | 'Ô' | 'Ố' | 'Ồ' | 'Ổ' | 'Ỗ' | 'Ộ' | 'Ơ' | 'Ớ'
            | 'Ờ' | 'Ở' | 'Ỡ' | 'Ợ' => 'O',
            'ú' | 'ù' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ứ' | 'ừ' | 'ử' | 'ữ' | 'ự' => 'u',
            'Ú' | 'Ù' | 'Ủ' | 'Ũ' | 'Ụ' | 'Ư' | 'Ứ' | 'Ừ' | 'Ử' | 'Ữ' | 'Ự' => 'U',
            'ý' | 'ỳ' | 'ỷ' | 'ỹ' | 'ỵ' => 'y',
            'Ý' | 'Ỳ' | 'Ỷ' | 'Ỹ' | 'Ỵ' => 'Y',
            'đ' => 'd',
            'Đ' => 'D',
            ' ' => '-',
            other => other,
        })
        .collect()
}

/// Tên stem cuối cùng theo tuỳ chọn: làm sạch rồi bỏ dấu (nếu bật).
/// Bỏ dấu có thể tạo ra tên Windows dành riêng ("CÔN" → "CON") nên kiểm tra
/// lại sau khi bỏ dấu.
pub fn resolve_stem(input: &str, strip: bool) -> Option<String> {
    let s = sanitize_filename(input)?;
    if !strip {
        return Some(s);
    }
    let s = remove_diacritics(&s);
    // Bỏ dấu giữ nguyên độ dài và không tạo '.'/' ' cuối, chỉ cần né tên reserved.
    if s.is_empty() {
        return None;
    }
    if is_windows_reserved(&s) {
        return Some(format!("{s}_"));
    }
    Some(s)
}

// ---------------------------------------------------------------------------
// Tên file cuối (mp4 / zip)
// ---------------------------------------------------------------------------

/// Tên file mp4 của 1 preset theo quy tắc:
/// - 1 preset: `<tên>.mp4`;
/// - nhiều preset: `<tên>_<preset_id>.mp4`.
///
/// (Bản production gọi [`preset_filename_ext`]; hàm này giữ lại cho test hồi
/// quy A2 cũ và làm alias dễ đọc.)
#[allow(dead_code)]
pub fn preset_filename(stem: &str, preset_id: &str, multi: bool) -> String {
    preset_filename_ext(stem, preset_id, multi, "mp4")
}

/// Như [`preset_filename`] nhưng đuôi tuỳ chọn (A1: `mp3` cho tách audio).
pub fn preset_filename_ext(stem: &str, preset_id: &str, multi: bool, ext: &str) -> String {
    if multi {
        format!("{stem}_{preset_id}.{ext}")
    } else {
        format!("{stem}.{ext}")
    }
}

/// Tên file zip gộp nhiều preset: `<tên>.zip`.
pub fn zip_filename(stem: &str) -> String {
    format!("{stem}.zip")
}

/// B2: chèn `_phan<n>` trước đuôi file — `Ten.mp4` → `Ten_phan1.mp4`,
/// `Ten_tiktok_9x16.mp4` → `Ten_tiktok_9x16_phan1.mp4`. Không có đuôi thì
/// nối cuối tên.
pub fn part_num(index: usize, total: usize) -> String {
    let width = total.max(1).to_string().len();
    format!("{index:0width$}")
}

pub fn part_filename(name: &str, index: usize, total: usize) -> String {
    let suffix = format!("_phan{}", part_num(index, total));
    match name.rfind('.') {
        // Dấu chấm chỉ tính là đuôi khi không phải ký tự đầu và nằm ở cùng
        // "đoạn tên" (sau dấu / cuối cùng) — "a.b/c" không có đuôi.
        Some(i) if i > 0 && !name[i..].contains('/') => format!("{}{suffix}{}", &name[..i], &name[i..]),
        _ => format!("{name}{suffix}"),
    }
}

// ---------------------------------------------------------------------------
// C2: mẫu đặt tên {ten} {preset} {ngay} {phan}
// ---------------------------------------------------------------------------

/// Các thẻ hợp lệ trong mẫu đặt tên + mô tả cho UI/API.
pub const NAME_TOKENS: &[(&str, &str)] = &[
    ("{ten}", "Tên sản phẩm đã làm sạch"),
    ("{preset}", "ID preset (vd. tiktok_9x16, custom_1080x1920)"),
    ("{ngay}", "Ngày tạo job, YYYY-MM-DD"),
    ("{phan}", "Số phần khi chia phần (không chia thì bỏ kèm dấu ngăn ngay trước)"),
    // C4: số thứ tự khi một lần xuất ra nhiều bộ file (chế độ ghép).
    ("{stt}", "Số thứ tự của bộ file (1, 2, … — chỉ có khi xuất nhiều bộ)"),
];

/// Mẫu mặc định = `{ten}` = đúng hành vi cũ (A2/B2).
pub const DEFAULT_NAME_PATTERN: &str = "{ten}";

/// Dấu ngăn cách bị bỏ khi thẻ `{phan}` rỗng (không chia phần).
const NAME_SEPARATORS: &[char] = &['_', '-', '.', ' '];

/// Mẫu rỗng hoặc đúng `{ten}` (sau khi trim) → dùng hành vi mặc định cũ.
pub fn is_default_pattern(pattern: Option<&str>) -> bool {
    match pattern {
        None => true,
        Some(p) => {
            let p = p.trim();
            p.is_empty() || p == DEFAULT_NAME_PATTERN
        }
    }
}

/// Kiểm tra mẫu: dài tối đa 120 ký tự, mọi `{…}` phải là một thẻ trong
/// [`NAME_TOKENS`]; `{` lẻ không đóng cũng lỗi. Trả về mẫu đã trim.
pub fn validate_name_pattern(pattern: &str) -> Result<String, String> {
    let p = pattern.trim();
    if p.chars().count() > 120 {
        return Err("Mẫu đặt tên dài tối đa 120 ký tự.".into());
    }
    if p.is_empty() {
        return Ok(DEFAULT_NAME_PATTERN.to_string());
    }
    let mut rest = p;
    while let Some(i) = rest.find('{') {
        let after = &rest[i..];
        let Some(j) = after.find('}') else {
            return Err(format!("Mẫu đặt tên có \"{{\" chưa đóng tại \"{after}\"."));
        };
        let token = &after[..=j];
        if !NAME_TOKENS.iter().any(|(t, _)| *t == token) {
            return Err(format!(
                "Thẻ \"{token}\" không hợp lệ. Chỉ dùng: {}.",
                NAME_TOKENS.iter().map(|(t, _)| *t).collect::<Vec<_>>().join(", ")
            ));
        }
        rest = &after[j + 1..];
    }
    // Phần sau thẻ cuối cùng không được còn "}" lẻ.
    if rest.contains('}') {
        return Err("Mẫu đặt tên có \"}\" thừa.".into());
    }
    Ok(p.to_string())
}

/// Ngày hôm nay theo múi giờ địa phương của máy chủ, `YYYY-MM-DD` (thẻ `{ngay}`).
pub fn today_local_ymd() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// Kế hoạch đặt tên của một job (thuần): mẫu đã kiểm tra + tên đã làm sạch +
/// ngày. Dùng chung cho tên file từng output, tên zip và API xem trước.
#[derive(Debug, Clone, PartialEq)]
pub struct OutputNamePlan {
    /// Mẫu đã kiểm tra (luôn khác rỗng; `{ten}` = mặc định).
    pub pattern: String,
    /// "Tên sản phẩm" đã làm sạch theo `strip` (None → rỗng).
    pub stem: Option<String>,
    /// `YYYY-MM-DD`.
    pub date: String,
    /// C4: số thứ tự 1-based khi một lần xuất ra nhiều bộ file (chế độ ghép
    /// `audio_per_video` / `video_per_audio`). `None` = bộ duy nhất → hành vi cũ.
    pub stt: Option<usize>,
}

impl OutputNamePlan {
    /// Dựng kế hoạch; `pattern = None`/rỗng → mặc định. Lỗi khi mẫu có thẻ lạ.
    pub fn new(pattern: Option<&str>, name: &str, strip: bool, date: &str) -> Result<Self, String> {
        let pattern = if is_default_pattern(pattern) {
            DEFAULT_NAME_PATTERN.to_string()
        } else {
            validate_name_pattern(pattern.unwrap_or_default())?
        };
        Ok(Self { pattern, stem: resolve_stem(name, strip), date: date.to_string(), stt: None })
    }

    /// C4: gắn số thứ tự của bộ file (builder — dùng khi tạo N job anh em).
    /// Mẫu tuỳ chọn thiếu `{stt}` → nối `_{stt}`; mẫu mặc định giữ nguyên
    /// (nhánh render mặc định tự nối `_<n>`). N >= 1 đều có số để các bộ
    /// file đồng hạng: `<tên>_1`, `<tên>_2`, …
    pub fn with_stt(mut self, stt: usize) -> Self {
        self.stt = (stt > 0).then_some(stt);
        if self.stt.is_some() && !self.pattern.contains("{stt}") && !self.is_default() {
            self.pattern.push_str("_{stt}");
        }
        self
    }

    /// Kế hoạch mặc định (`{ten}`) — dùng khi không có mẫu (test, route cũ).
    pub fn default_plan(name: &str, strip: bool, date: &str) -> Self {
        Self::new(None, name, strip, date).expect("mẫu mặc định luôn hợp lệ")
    }

    pub fn is_default(&self) -> bool {
        self.pattern == DEFAULT_NAME_PATTERN
    }

    /// Thân tên file (chưa có đuôi) của một output. `None` → rơi về tên mặc
    /// định `radio_<preset>…` (tên rỗng sau khi làm sạch, hoặc mẫu mặc định
    /// mà không có "Tên sản phẩm").
    ///
    /// - Mẫu mặc định: đúng quy tắc cũ — `<tên>` / `<tên>_<preset>` (nhiều
    ///   preset) / `…_phan<n>` (chia phần).
    /// - Mẫu tuỳ chọn: thay 4 thẻ; thiếu `{preset}` mà nhiều preset → tự nối
    ///   `_<preset>`; thiếu `{phan}` mà chia phần → tự nối `_phan<n>` (không
    ///   bao giờ để 2 output cùng tên). Kết quả qua `sanitize_filename`.
    pub fn render(&self, preset_id: &str, multi: bool, part: Option<usize>, total: usize) -> Option<String> {
        if self.is_default() {
            let stem = self.stem.as_deref()?;
            let base = if multi {
                format!("{stem}_{preset_id}")
            } else {
                stem.to_string()
            };
            let base = match self.stt {
                Some(n) => format!("{base}_{n}"),
                None => base,
            };
            return Some(match part {
                Some(n) => format!("{base}_phan{}", part_num(n, total)),
                None => base,
            });
        }
        let has_preset = self.pattern.contains("{preset}");
        let has_part = self.pattern.contains("{phan}");
        let has_stt = self.pattern.contains("{stt}");
        let name = self.stem.as_deref().unwrap_or("");
        let s = render_pattern(
            &self.pattern,
            &[
                ("{ten}", name),
                ("{preset}", if has_preset { preset_id } else { "" }),
                ("{ngay}", &self.date),
                ("{phan}", &part.map(|n| part_num(n, total)).unwrap_or_default()),
                ("{stt}", &self.stt.map(|n| n.to_string()).unwrap_or_default()),
            ],
        );
        let mut s = s;
        if !has_stt {
            if let Some(n) = self.stt {
                s = format!("{s}_{n}");
            }
        }
        if !has_preset && multi {
            s = format!("{s}_{preset_id}");
        }
        if !has_part {
            if let Some(n) = part {
                s = format!("{s}_phan{n}");
            }
        }
        // Thẻ rỗng ở đầu mẫu có thể để lại dấu ngăn đầu tên ("_phan1") → bỏ.
        let s = s.trim_start_matches(|c| NAME_SEPARATORS.contains(&c)).to_string();
        sanitize_filename(&s)
    }

    /// Tên file zip tải về: mẫu mặc định → `<tên>.zip` (không tên → giữ
    /// `radio_outputs.zip` cũ); mẫu tuỳ chọn → render không preset/phần.
    pub fn zip_name(&self) -> String {
        if self.is_default() {
            return self.stem.as_deref().map(zip_filename).unwrap_or_else(|| "radio_outputs.zip".into());
        }
        // Zip gom mọi preset: bỏ thẻ preset (kèm dấu ngăn cạnh nó).
        let p = self.pattern.replace("{preset}", "\u{0}").replace("{stt}", "\u{0}");
        let p = render_pattern(&p, &[("\u{0}", "")]);
        let p = render_pattern(
            &p,
            &[
                ("{ten}", self.stem.as_deref().unwrap_or("")),
                ("{ngay}", &self.date),
                ("{phan}", ""),
            ],
        );
        sanitize_filename(&p).map(|s| zip_filename(&s)).unwrap_or_else(|| "radio_outputs.zip".into())
    }

    /// Thân tên dùng cho API xem trước (không preset/phần). Mẫu mặc định mà
    /// không có tên → None (UI gợi ý "dùng tên mặc định").
    pub fn preview_stem(&self) -> Option<String> {
        if self.is_default() {
            return self.stem.clone();
        }
        self.render("", false, None, 0)
    }
}

/// Thay các thẻ bằng giá trị. Thẻ có giá trị rỗng → xoá thẻ CÙNG một dấu
/// ngăn cách đứng ngay trước nó (không có thì dấu ngay sau) để không để lại
/// `Kem_` hay `Kem--2026`.
fn render_pattern(pattern: &str, vars: &[(&str, &str)]) -> String {
    let mut out: Vec<char> = Vec::new();
    let mut rest = pattern;
    'outer: while !rest.is_empty() {
        for (token, value) in vars {
            if let Some(after) = rest.strip_prefix(token) {
                if value.is_empty() {
                    // Bỏ dấu ngăn ngay trước (hoặc ngay sau) thẻ rỗng.
                    if out.last().is_some_and(|c| NAME_SEPARATORS.contains(c)) {
                        out.pop();
                    } else if let Some(c) = after.chars().next().filter(|c| NAME_SEPARATORS.contains(c)) {
                        rest = &after[c.len_utf8()..];
                        continue 'outer;
                    }
                } else {
                    out.extend(value.chars());
                }
                rest = after;
                continue 'outer;
            }
        }
        let c = rest.chars().next().expect("rest không rỗng");
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out.into_iter().collect()
}

// ---------------------------------------------------------------------------
// Trùng tên trong kho
// ---------------------------------------------------------------------------

/// Tìm tên chưa bị chiếm: nếu `desired` đã có trong `existing` thì thử
/// `thân (2).đuôi`, `thân (3).đuôi`… — không bao giờ trả về tên đã có.
pub fn unique_display_name(desired: &str, existing: &[String]) -> String {
    if !existing.iter().any(|e| e == desired) {
        return desired.to_string();
    }
    // Tách đuôi mở rộng ở dấu chấm CUỐI (giữ ".tar.gz" nguyên vẹn).
    let (stem, ext) = match desired.rfind('.') {
        Some(i) => (&desired[..i], &desired[i..]),
        None => (desired, ""),
    };
    for n in 2..1000u32 {
        let cand = format!("{stem} ({n}){ext}");
        if !existing.iter().any(|e| e == &cand) {
            return cand;
        }
    }
    // Về mặt thực tế không bao giờ tới đây; phòng khi ai đó tạo 998 bản trùng.
    format!("{stem}__{ext}")
}

// ---------------------------------------------------------------------------
// HTTP header + tra cứu an toàn
// ---------------------------------------------------------------------------

/// Giá trị header `Content-Disposition` chuẩn RFC 6266: `filename` là fallback
/// ASCII (ký tự non-ASCII → `_`) và `filename*=UTF-8''…` percent-encode đúng
/// tên gốc — trình duyệt hiện đúng tên tiếng Việt khi tải xuống.
pub fn content_disposition(download: bool, filename: &str) -> String {
    if !download {
        return "inline".to_string();
    }
    let fallback: String = filename
        .chars()
        .map(|c| {
            if c.is_ascii() && !c.is_control() && c != '"' && c != '\\' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut out = format!("attachment; filename=\"{fallback}\"; filename*=UTF-8''");
    for b in filename.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Kiểm tra tên file tra cứu kho (tham số `file` trên URL): giữ nguyên
/// Unicode để khớp tên trên đĩa, chỉ chặn mọi khả năng path traversal —
/// từ chối nếu có `/`, `\`, ký tự điều khiển, dài quá 255, bắt đầu bằng `.`,
/// hoặc chính là `.`/`..`.
pub fn safe_lookup_name(input: &str) -> Option<String> {
    if input.is_empty() || input.len() > 255 {
        return None;
    }
    if input.contains(['/', '\\']) || input.starts_with('.') {
        return None;
    }
    if input == "." || input == ".." {
        return None;
    }
    if input.chars().any(|c| c.is_control()) {
        return None;
    }
    Some(input.to_string())
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    // ---- sanitize_filename -------------------------------------------------

    #[test]
    fn sanitize_giu_dau_tieng_viet() {
        assert_eq!(sanitize_filename("Kem chống nắng"), Some("Kem chống nắng".into()));
        // Dạng NFD (tách dấu) cũng phải ra NFC chuẩn.
        let nfd: String = "Kem chống nắng".nfd().collect();
        assert_eq!(sanitize_filename(&nfd), Some("Kem chống nắng".into()));
    }

    #[test]
    fn sanitize_xoa_ky_tu_cam() {
        assert_eq!(sanitize_filename("a<b>c:\"d/e\\f|g?h*i"), Some("abcdefghi".into()));
        // Ký tự điều khiển (tab, NUL) bị xoá; khoảng trắng thường GIỮ nguyên
        // (chỉ bị chuyển thành '-' khi bật "bỏ dấu").
        assert_eq!(sanitize_filename("ke\tm\t ch\u{0}ống"), Some("kem chống".into()));
    }

    #[test]
    fn sanitize_ten_windows_danh_rieng() {
        assert_eq!(sanitize_filename("CON"), Some("CON_".into()));
        assert_eq!(sanitize_filename("con"), Some("con_".into()));
        assert_eq!(sanitize_filename("Com3"), Some("Com3_".into()));
        assert_eq!(sanitize_filename("LPT9"), Some("LPT9_".into()));
        // Không phải tên dành riêng thì giữ nguyên.
        assert_eq!(sanitize_filename("CONAN"), Some("CONAN".into()));
        assert_eq!(sanitize_filename("COM10"), Some("COM10".into()));
        assert_eq!(sanitize_filename("LPT"), Some("LPT".into()));
    }

    #[test]
    fn sanitize_gioi_han_100_ky_tu() {
        let long = "ă".repeat(150);
        let out = sanitize_filename(&long).unwrap();
        assert_eq!(out.chars().count(), 100);
        // Truncate xong không được để dấu chấm/khoảng trắng cuối.
        let long2 = format!("{}{}", "a".repeat(99), "..");
        assert_eq!(sanitize_filename(&long2), Some("a".repeat(99)));
    }

    #[test]
    fn sanitize_rong_hoac_toan_ky_tu_cam() {
        assert_eq!(sanitize_filename(""), None);
        assert_eq!(sanitize_filename("   "), None);
        assert_eq!(sanitize_filename("???"), None);
        assert_eq!(sanitize_filename("<>:\"/\\|?*"), None);
    }

    #[test]
    fn sanitize_bo_cham_va_khoang_trang_cuoi() {
        assert_eq!(sanitize_filename("Kem chống nắng... "), Some("Kem chống nắng".into()));
        assert_eq!(sanitize_filename("  .name. "), Some("name".into()));
        // Chấm GIỮA tên giữ nguyên.
        assert_eq!(sanitize_filename("Sữa.chống.nắng"), Some("Sữa.chống.nắng".into()));
    }

    #[test]
    fn sanitize_path_traversal_vo_hieu() {
        // Không còn ký tự phân tách thư mục → không thể trỏ ra ngoài.
        assert_eq!(sanitize_filename("../../x"), Some("x".into()));
        assert_eq!(sanitize_filename(".."), None);
        assert_eq!(sanitize_filename("/etc/passwd"), Some("etcpasswd".into()));
        assert_eq!(sanitize_filename("C:\\Windows\\system32"), Some("CWindowssystem32".into()));
    }

    // ---- remove_diacritics -------------------------------------------------

    #[test]
    fn bo_dau_tieng_viet() {
        assert_eq!(remove_diacritics("Kem chống nắng"), "Kem-chong-nang");
        assert_eq!(remove_diacritics("Đà Nẵng"), "Da-Nang");
        assert_eq!(remove_diacritics("Bạn Đã Biết"), "Ban-Da-Biet");
        assert_eq!(remove_diacritics("Ủy ban Thường trực"), "Uy-ban-Thuong-truc");
        // Ký tự không phải tiếng Việt giữ nguyên.
        assert_eq!(remove_diacritics("Sản phẩm #1!"), "San-pham-#1!");
    }

    #[test]
    fn bo_dau_khong_tao_ten_windows_reserved() {
        // "CÔN" → "CON" là tên reserved → resolve_stem phải né.
        assert_eq!(resolve_stem("CÔN", true), Some("CON_".into()));
        assert_eq!(resolve_stem("CÔN", false), Some("CÔN".into()));
        // resolve_stem không bỏ dấu khi flag tắt.
        assert_eq!(resolve_stem("Kem chống nắng", false), Some("Kem chống nắng".into()));
        assert_eq!(resolve_stem("Kem chống nắng", true), Some("Kem-chong-nang".into()));
        // Rỗng → None ở cả 2 chế độ.
        assert_eq!(resolve_stem("???", true), None);
    }

    // ---- tên file cuối -----------------------------------------------------

    #[test]
    fn ten_theo_so_preset() {
        assert_eq!(preset_filename("Kem chống nắng", "tiktok_9x16", false), "Kem chống nắng.mp4");
        assert_eq!(
            preset_filename("Kem chống nắng", "tiktok_9x16", true),
            "Kem chống nắng_tiktok_9x16.mp4"
        );
        assert_eq!(zip_filename("Kem chống nắng"), "Kem chống nắng.zip");
    }

    // ---- trùng tên ----------------------------------------------------------

    #[test]
    fn trung_ten_them_so_thu_tu() {
        let existing: Vec<String> = vec!["Kem chống nắng.mp4".into()];
        assert_eq!(
            unique_display_name("Kem chống nắng.mp4", &existing),
            "Kem chống nắng (2).mp4"
        );
        // (2) đã có → nhảy (3).
        let existing2: Vec<String> = vec!["n.mp4".into(), "n (2).mp4".into()];
        assert_eq!(unique_display_name("n.mp4", &existing2), "n (3).mp4");
        // Không trùng → giữ nguyên.
        assert_eq!(unique_display_name("khac.mp4", &existing2), "khac.mp4");
        // Không có đuôi mở rộng vẫn hoạt động.
        assert_eq!(unique_display_name("name", &["name".to_string()][..]), "name (2)");
        // Tách đuôi theo dấu chấm CUỐI (quy tắc generic): "clip.tar.gz" →
        // stem "clip.tar" + ".gz".
        assert_eq!(
            unique_display_name("clip.tar.gz", &["clip.tar.gz".to_string()][..]),
            "clip.tar (2).gz"
        );
    }

    // ---- Content-Disposition -------------------------------------------------

    #[test]
    fn content_disposition_ten_tieng_viet() {
        let cd = content_disposition(true, "Kem chống nắng.mp4");
        // Fallback ASCII: mọi ký tự non-ASCII thành '_', ASCII giữ nguyên.
        assert!(cd.contains("filename=\"Kem ch_ng n_ng.mp4\""), "{cd}");
        // filename* percent-encode UTF-8: ố = E1 BB 91, ắ = E1 BA AF.
        assert!(cd.contains(
            "filename*=UTF-8''Kem%20ch%E1%BB%91ng%20n%E1%BA%AFng.mp4"
        ), "{cd}");
    }

    #[test]
    fn content_disposition_ascii_va_inline() {
        // Tên ASCII thuần: cả 2 dạng đều có, filename* chính là tên gốc.
        let cd = content_disposition(true, "radio_tiktok_9x16.mp4");
        assert!(cd.contains("filename=\"radio_tiktok_9x16.mp4\""), "{cd}");
        assert!(cd.contains("filename*=UTF-8''radio_tiktok_9x16.mp4"), "{cd}");
        assert_eq!(content_disposition(false, "x.mp4"), "inline");
        // Ký tự cấm trong header value (dấu nháy) được thay bằng '_'.
        let cd = content_disposition(true, "a\"b.mp4");
        assert!(cd.contains("filename=\"a_b.mp4\""), "{cd}");
    }

    // ---- chia phần (B2) -------------------------------------------------------

    // K3: đệm số 0 theo tổng số phần — ≥ 10 phần thì đệm tới độ rộng của tổng.
    #[test]
    fn part_num_dem_so_0_theo_tong() {
        assert_eq!(part_num(1, 1), "1");
        assert_eq!(part_num(9, 9), "9");
        assert_eq!(part_num(1, 10), "01");
        assert_eq!(part_num(9, 10), "09");
        assert_eq!(part_num(12, 12), "12");
        assert_eq!(part_num(1, 100), "001");
        assert_eq!(part_num(99, 100), "099");
        assert_eq!(part_num(100, 100), "100");
        assert_eq!(part_num(1, 120), "001");
        assert_eq!(part_filename("Ten.mp4", 1, 12), "Ten_phan01.mp4");
        assert_eq!(part_filename("Ten.mp4", 12, 12), "Ten_phan12.mp4");
        assert_eq!(part_filename("radio_tiktok_9x16.mp4", 3, 100), "radio_tiktok_9x16_phan003.mp4");
    }

    #[test]
    fn part_filename_chen_truoc_duoi() {
        assert_eq!(part_filename("Ten.mp4", 1, 1), "Ten_phan1.mp4");
        assert_eq!(part_filename("Ten_tiktok_9x16.mp4", 12, 12), "Ten_tiktok_9x16_phan12.mp4");
        assert_eq!(part_filename("radio_tiktok_9x16_1080x1920.mp4", 2, 4), "radio_tiktok_9x16_1080x1920_phan2.mp4");
        assert_eq!(part_filename("Kem chống nắng.mp4", 3, 9), "Kem chống nắng_phan3.mp4");
        assert_eq!(part_filename("khongduoi", 1, 3), "khongduoi_phan1");
        assert_eq!(part_filename("a.b/c", 1, 5), "a.b/c_phan1");
        // Tên có chấm ở thư mục: không coi là đuôi.
        assert_eq!(part_filename("a.b/c", 1, 5), "a.b/c_phan1");
    }

    // ---- tra cứu an toàn ------------------------------------------------------

    #[test]
    fn lookup_chan_path_traversal() {
        assert_eq!(safe_lookup_name("../../etc/passwd"), None);
        assert_eq!(safe_lookup_name("a/b.mp4"), None);
        assert_eq!(safe_lookup_name("a\\b.mp4"), None);
        assert_eq!(safe_lookup_name(".."), None);
        assert_eq!(safe_lookup_name(".hidden"), None);
        assert_eq!(safe_lookup_name(""), None);
        // Tên tiếng Việt + " (2)" hợp lệ, chấm giữa tên hợp lệ.
        assert_eq!(safe_lookup_name("Kem chống nắng (2).mp4"), Some("Kem chống nắng (2).mp4".into()));
        assert_eq!(safe_lookup_name("a..b.mp4"), Some("a..b.mp4".into()));
    }

    // ---- mẫu đặt tên {ten}{preset}{ngay}{phan} (C2) ----------------------------

    #[test]
    fn validate_name_pattern_chi_nhan_the_hop_le() {
        assert_eq!(validate_name_pattern("{ten}").unwrap(), "{ten}");
        assert_eq!(validate_name_pattern("  {ten}_{ngay} ").unwrap(), "{ten}_{ngay}");
        assert_eq!(validate_name_pattern("").unwrap(), DEFAULT_NAME_PATTERN);
        for p in ["{ten}/{preset}", "{ngay} {phan}", "a{ten}b{preset}c", "{phan}{phan}"] {
            assert!(validate_name_pattern(p).is_ok(), "{p}");
        }
        let err = validate_name_pattern("{Ten}").unwrap_err();
        assert!(err.contains("{Ten}"), "{err}");
        assert!(validate_name_pattern("{khong_co}").is_err());
        assert!(validate_name_pattern("{ten").is_err(), "thẻ chưa đóng");
        assert!(validate_name_pattern("ten}").is_err(), "dấu đóng thừa");
        assert!(validate_name_pattern("{ten}}").is_err());
        assert!(validate_name_pattern(&format!("{{ten}}{}", "a".repeat(130))).is_err(), "dài quá 120");
        // Chỉ 4 thẻ trong NAME_TOKENS là hợp lệ (không tính {ten}).
        assert_eq!(NAME_TOKENS.len(), 5);
        assert!(is_default_pattern(None) && is_default_pattern(Some("")) && is_default_pattern(Some(" {ten} ")));
        assert!(!is_default_pattern(Some("{ten}_{ngay}")));
    }

    #[test]
    fn name_plan_mac_dinh_giong_hanh_vi_cu() {
        let plan = OutputNamePlan::new(None, "Kem chống nắng", false, "2026-12-01").unwrap();
        assert!(plan.is_default());
        assert_eq!(plan.stem.as_deref(), Some("Kem chống nắng"));
        assert_eq!(plan.render("tiktok_9x16", false, None, 0).as_deref(), Some("Kem chống nắng"));
        assert_eq!(plan.render("tiktok_9x16", true, None, 0).as_deref(), Some("Kem chống nắng_tiktok_9x16"));
        assert_eq!(plan.render("tiktok_9x16", false, Some(2), 9).as_deref(), Some("Kem chống nắng_phan2"));
        assert_eq!(plan.render("tiktok_9x16", true, Some(1), 9).as_deref(), Some("Kem chống nắng_tiktok_9x16_phan1"));
        assert_eq!(plan.zip_name(), "Kem chống nắng.zip");
        assert_eq!(plan.preview_stem().as_deref(), Some("Kem chống nắng"));
        // Không tên → None (caller rơi về tên mặc định), zip cũ.
        let empty = OutputNamePlan::new(Some(""), "  ", true, "2026-12-01").unwrap();
        assert!(empty.is_default() && empty.stem.is_none());
        assert!(empty.render("tiktok_9x16", false, None, 0).is_none());
        assert_eq!(empty.zip_name(), "radio_outputs.zip");
        // Bỏ dấu: tên đã bỏ dấu, khoảng trắng → "-".
        let strip = OutputNamePlan::new(None, "Kem chống nắng", true, "2026-12-01").unwrap();
        assert_eq!(strip.render("x", false, None, 0).as_deref(), Some("Kem-chong-nang"));
        // Mẫu lạ → Err.
        assert!(OutputNamePlan::new(Some("{sai}"), "a", false, "2026-12-01").is_err());
        assert_eq!(today_local_ymd().len(), 10, "YYYY-MM-DD");
    }

    #[test]
    fn name_plan_mau_tuy_chon_thay_the_va_khong_de_dau_ngan() {
        let p = |pat: &str| OutputNamePlan::new(Some(pat), "Kem chống nắng", true, "2026-12-01").unwrap();
        // {phan} rỗng → bỏ dấu ngăn ngay trước nó.
        let plan = p("{ten}_{phan}");
        assert_eq!(plan.render("tiktok_9x16", false, None, 0).as_deref(), Some("Kem-chong-nang"));
        assert_eq!(plan.render("tiktok_9x16", false, Some(3), 9).as_deref(), Some("Kem-chong-nang_3"));
        // Thẻ rỗng ở đầu → bỏ dấu ngăn ngay sau nó.
        let plan = p("{phan}-{ten}");
        assert_eq!(plan.render("tiktok_9x16", false, None, 0).as_deref(), Some("Kem-chong-nang"));
        assert_eq!(plan.render("tiktok_9x16", false, Some(1), 9).as_deref(), Some("1-Kem-chong-nang"));
        // {ngay} đúng YYYY-MM-DD đã cho; {ten} rỗng → bỏ cả dấu ngăn.
        let plan = p("{ngay}/{ten}".replace('/', "_").as_str());
        assert_eq!(plan.render("x", false, None, 0).as_deref(), Some("2026-12-01_Kem-chong-nang"));
        let plan = OutputNamePlan::new(Some("{ten}-{ngay}"), "", false, "2026-12-01").unwrap();
        assert_eq!(plan.render("x", false, None, 0).as_deref(), Some("2026-12-01"));
        // Thiếu {preset} mà nhiều preset → tự nối "_<preset>"; thiếu {phan} mà
        // chia phần → tự nối "_phan<n>" (không bao giờ 2 output cùng tên).
        let plan = p("{ten}");
        assert_eq!(plan.render("fb_feed_4x5", true, Some(2), 9).as_deref(), Some("Kem-chong-nang_fb_feed_4x5_phan2"));
        let plan = p("{preset}_{ngay}");
        assert_eq!(plan.render("tiktok_9x16", true, Some(1), 9).as_deref(), Some("tiktok_9x16_2026-12-01_phan1"));
        assert_eq!(plan.render("x_16x9", true, None, 0).as_deref(), Some("x_16x9_2026-12-01"));
        // Có đủ thẻ → dùng nguyên mẫu.
        let plan = p("{ten}—{preset}—phan{phan}");
        assert_eq!(plan.render("tiktok_9x16", true, Some(2), 9).as_deref(), Some("Kem-chong-nang—tiktok_9x16—phan2"));
        // Kết quả vẫn qua sanitize: ký tự cấm bị xoá khỏi cả tên lẫn phần chữ
        // cố định của mẫu; mẫu chỉ toàn ký tự cấm + tên rỗng → None.
        let plan = OutputNamePlan::new(Some("{ten}:full"), "a:b", false, "2026-12-01").unwrap();
        assert_eq!(plan.render("x", false, None, 0).as_deref(), Some("abfull"));
        let plan = OutputNamePlan::new(Some("{ten}/"), "..", false, "2026-12-01").unwrap();
        assert!(plan.render("x", false, None, 0).is_none());
        // Mẫu chỉ có {phan} mà không chia → rỗng → None (caller dùng tên mặc định).
        assert!(p("{phan}").render("x", false, None, 0).is_none());
        // Zip: bỏ thẻ preset (kèm dấu ngăn) và thẻ phần.
        let plan = p("{ten}_{preset}_{phan}");
        assert_eq!(plan.zip_name(), "Kem-chong-nang.zip");
        let plan = p("{ngay}-{ten}");
        assert_eq!(plan.zip_name(), "2026-12-01-Kem-chong-nang.zip");
        assert_eq!(plan.preview_stem().as_deref(), Some("2026-12-01-Kem-chong-nang"));
        let plan = p("{preset}");
        assert_eq!(plan.zip_name(), "radio_outputs.zip", "zip gom mọi preset, chỉ còn thẻ preset → rỗng");
        assert!(plan.preview_stem().is_none());
    }

    /// C4: thẻ {stt} — số thứ tự khi 1 lần xuất ra nhiều bộ file.
    #[test]
    fn the_stt_so_thu_tu_bo_file() {
        // with_stt(0)/None → hành vi cũ.
        let base = OutputNamePlan::default_plan("Hè sale", false, "2026-12-01");
        assert_eq!(base.stt, None);
        assert_eq!(base.render("tiktok_9x16", false, None, 0).as_deref(), Some("Hè sale"));
        // with_stt(n) n≥1 + mẫu mặc định → giữ nguyên mẫu, render nối "_<n>".
        let p2 = base.clone().with_stt(2);
        assert!(p2.pattern == "{ten}", "{}", p2.pattern);
        assert_eq!(p2.render("tiktok_9x16", false, None, 0).as_deref(), Some("Hè sale_2"));
        // Mẫu đã có {stt} → thay tại chỗ, không nối thêm.
        let p3 = OutputNamePlan::new(Some("{ten}-{stt}"), "Hè sale", false, "2026-12-01")
            .unwrap()
            .with_stt(3);
        assert_eq!(p3.render("tiktok_9x16", false, None, 0).as_deref(), Some("Hè sale-3"));
        // Nhiều preset + chia phần vẫn tự nối _<preset>/_phan<n> như cũ.
        assert_eq!(
            p3.render("tiktok_9x16", true, Some(4), 9).as_deref(),
            Some("Hè sale-3_tiktok_9x16_phan4")
        );
        // Mẫu mặc định (is_default) + stt ≥ 2 → "_<n>" sau tên (quy tắc cũ).
        let plain = OutputNamePlan::default_plan("Hè sale", false, "2026-12-01").with_stt(2);
        assert_eq!(plain.render("tiktok_9x16", false, None, 0).as_deref(), Some("Hè sale_2"));
        let plain1 = OutputNamePlan::default_plan("Hè sale", false, "2026-12-01").with_stt(1);
        assert_eq!(plain1.render("tiktok_9x16", false, None, 0).as_deref(), Some("Hè sale_1"));
        // Zip bỏ thẻ {stt} như thẻ {preset}.
        assert_eq!(
            OutputNamePlan::new(Some("{ten}_{stt}"), "Hè sale", false, "2026-12-01")
                .unwrap()
                .with_stt(2)
                .zip_name(),
            "Hè sale.zip"
        );
        // Thẻ lạ {stt} giờ hợp lệ (trước đây bị từ chối).
        assert!(validate_name_pattern("{stt}").is_ok());
        assert!(validate_name_pattern("{sai}").is_err());
    }
}
