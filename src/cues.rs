//! F3: hậu xử lý kết quả ASR thành cue phụ đề — TOÀN HÀM THUẦN, có unit test.
//!
//! [`build_cues`] nhận danh sách đoạn nhận dạng (mỗi đoạn có thể kèm mốc từng
//! từ — `words`) và dựng cue: ngắt dòng theo độ dài (mặc định 42 ký tự/dòng,
//! tối đa 2 dòng), thời lượng mỗi cue 1–6 giây, không chồng lấn, xoá cue
//! rỗng/lặp do ảo giác (cùng một câu lặp liên tiếp quá 3 lần), sửa khoảng
//! trắng và dấu câu thừa. [`karaoke_ass`] xuất ASS karaoke `\kf` làm sáng từng
//! từ theo mốc — chỉ khả dụng khi có mốc từ, không có thì quay về phụ đề thường
//! và báo qua cảnh báo.

use serde::{Deserialize, Serialize};

use crate::subtitle::{self, AssStyle, Cue};

/// Mốc một từ (giây, trên trục thời gian đầu ra).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WordTiming {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

/// Một đoạn nhận dạng: có mốc từng từ (whisper `-ojf`) hoặc chỉ mốc đoạn.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AsrSegment {
    pub start: f64,
    pub end: f64,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<WordTiming>,
}

/// Tuỳ chọn dựng cue (mặc định theo đề bài: 42 ký tự/dòng, 2 dòng, 1–6 giây).
#[derive(Debug, Clone, PartialEq)]
pub struct CueOpts {
    pub max_chars_per_line: usize,
    pub max_lines: usize,
    /// Thời lượng nhỏ nhất của một cue (giây).
    pub min_dur: f64,
    /// Thời lượng lớn nhất của một cue (giây).
    pub max_dur: f64,
    /// Cùng một câu lặp liên tiếp nhiều hơn thế → coi là ảo giác, bỏ phần lặp.
    pub max_repeats: usize,
}

impl Default for CueOpts {
    fn default() -> Self {
        Self {
            max_chars_per_line: 42,
            max_lines: 2,
            min_dur: 1.0,
            max_dur: 6.0,
            max_repeats: 3,
        }
    }
}

impl CueOpts {
    /// Từ chối tuỳ chọn vô nghĩa (0 dòng, min ≥ max, âm…).
    pub fn validate(&self) -> Result<(), String> {
        if self.max_chars_per_line == 0 || self.max_lines == 0 || self.max_lines > 3 {
            return Err("Số ký tự/dòng (1..) và số dòng (1..=3) không hợp lệ.".into());
        }
        if !(0.0..=30.0).contains(&self.min_dur) || !(self.min_dur + 0.5..=60.0).contains(&self.max_dur) {
            return Err("Thời lượng cue 1–6 giây (min ≥ 0, max ≤ 60, max > min + 0.5).".into());
        }
        if self.max_repeats == 0 {
            return Err("Số lần lặp tối đa phải ≥ 1.".into());
        }
        Ok(())
    }
}

/// Cue kèm mốc từng từ — cho karaoke và cho bảng sửa cue trong UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WordCue {
    pub start: f64,
    pub end: f64,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<WordTiming>,
}

// ---------------------------------------------------------------------------
// Làm sạch chữ (khoảng trắng, dấu câu)
// ---------------------------------------------------------------------------

fn is_punct(c: char) -> bool {
    matches!(c, '.' | ',' | '!' | '?' | ';' | ':' | '…' | '。' | '，' | '！' | '？')
}

/// Gộp khoảng trắng, bỏ khoảng trước dấu câu, gộp dấu câu lặp (pure).
pub fn clean_text(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut last_space = false;
    for c in t.replace('\u{a0}', " ").chars() {
        if c.is_whitespace() {
            if !last_space && !out.is_empty() {
                out.push(' ');
            }
            last_space = true;
            continue;
        }
        last_space = false;
        if is_punct(c) {
            // " ," → ","; "!!" → "!" — dấu câu lặp chỉ giữ 1, không có khoảng trước.
            while out.ends_with(' ') {
                out.pop();
            }
            if out.chars().last().is_some_and(is_punct) {
                continue;
            }
        }
        out.push(c);
    }
    out.trim().to_string()
}

/// Dạng chuẩn để phát hiện lặp: bỏ khoảng trắng + dấu, viết thường.
fn repeat_key(t: &str) -> String {
    t.chars().filter(|c| !c.is_whitespace() && !is_punct(*c)).flat_map(|c| c.to_lowercase()).collect()
}

// ---------------------------------------------------------------------------
// Dựng cue
// ---------------------------------------------------------------------------

/// Dựng cue từ kết quả ASR (mỗi đoạn có thể có `words` — mốc từng từ; đoạn
/// không có hoặc mốc hỏng thì dùng mốc đoạn). Trả về cue + cảnh báo (lặp ảo
/// giác, mốc từ thiếu, cắt dòng an toàn). (pure)
///
/// Chạy thật đi qua [`build_word_cues`] (giữ mốc từ cho karaoke); hàm này là
/// dạng "chỉ cue" của spec + unit test.
#[cfg_attr(not(test), allow(dead_code))]
pub fn build_cues(segments: &[AsrSegment], opts: &CueOpts) -> (Vec<Cue>, Vec<String>) {
    let (word_cues, warnings) = build_word_cues(segments, opts);
    (word_cues_to_plain(&word_cues), warnings)
}

/// Dựng cue GIỮ NGUYÊN mốc từng từ — dùng cho karaoke và bảng cue.
pub fn build_word_cues(segments: &[AsrSegment], opts: &CueOpts) -> (Vec<WordCue>, Vec<String>) {
    let mut warnings: Vec<String> = Vec::new();
    let mut raw: Vec<WordCue> = Vec::new();

    // 1. Bỏ câu rỗng và phần lặp ảo giác (cùng câu lặp liên tiếp > max_repeats).
    let mut repeats = 0usize;
    let mut prev_key = String::new();
    for seg in segments {
        let text = clean_text(&seg.text);
        if !text.chars().any(|c| c.is_alphanumeric()) {
            continue; // rỗng hoặc chỉ toàn dấu câu
        }
        let key = repeat_key(&text);
        if !key.is_empty() && key == prev_key {
            repeats += 1;
            if repeats >= opts.max_repeats {
                if repeats == opts.max_repeats {
                    warnings.push(format!(
                        "Bỏ cue lặp \"{}\": cùng một câu lặp liên tiếp quá {} lần (ảo giác ASR).",
                        truncate(&text, 40),
                        opts.max_repeats
                    ));
                }
                continue;
            }
        } else {
            repeats = 0;
            prev_key = key;
        }
        segment_to_raw(seg, &text, opts, &mut raw, &mut warnings);
    }

    // 2. Kẹp thời lượng 1–6 giây + dời mốc chồng lấn (theo thứ tự bắt đầu).
    raw.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
    let mut out: Vec<WordCue> = Vec::with_capacity(raw.len());
    let mut prev_end = 0.0f64;
    for mut cue in raw {
        if cue.start < prev_end {
            cue.start = prev_end;
        }
        if cue.end > cue.start + opts.max_dur {
            cue.end = cue.start + opts.max_dur;
        }
        if cue.end < cue.start + opts.min_dur {
            cue.end = cue.start + opts.min_dur;
        }
        if cue.end - cue.start < 0.08 {
            continue; // bị dời tới mức không còn khoảng hiện được
        }
        // Từ giữ lại phải nằm trong cue (karaoke quét trong cue).
        cue.words.retain(|w| w.end > cue.start + 0.001 && w.start < cue.end - 0.001);
        for w in &mut cue.words {
            w.start = w.start.max(cue.start);
            w.end = w.end.min(cue.end);
        }
        // Ngắt dòng hiển thị: mỗi cue ≤ max_lines dòng × max_chars ký tự.
        cue.text = wrap_lines(&cue.text, opts);
        prev_end = cue.end;
        out.push(cue);
    }
    (out, warnings)
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let cut: String = s.chars().take(max).collect();
        format!("{cut}…")
    }
}

/// Một đoạn → một/vài cue thô (mốc từ nếu dùng được, mốc đoạn nếu không).
fn segment_to_raw(
    seg: &AsrSegment,
    text: &str,
    opts: &CueOpts,
    raw: &mut Vec<WordCue>,
    warnings: &mut Vec<String>,
) {
    let words: Vec<WordTiming> = usable_words(seg);
    if !words.is_empty() {
        group_by_words(&words, opts, raw);
        if seg.words.len() > words.len() {
            warnings.push(format!(
                "Đoạn \"{}\": bỏ {} từ có mốc thiếu (không có thời lượng).",
                truncate(text, 24),
                seg.words.len() - words.len()
            ));
        }
        return;
    }
    if !seg.words.is_empty() {
        warnings.push(format!(
            "Đoạn \"{}\": mốc từ thiếu/không dùng được — dùng mốc cả đoạn.",
            truncate(text, 24)
        ));
    }
    group_by_text(text, seg.start, seg.end, opts, raw);
}

/// Từ dùng được: có thời lượng dương và nằm (gần) trong đoạn của mình.
fn usable_words(seg: &AsrSegment) -> Vec<WordTiming> {
    if seg.words.is_empty() {
        return Vec::new();
    }
    let ok: Vec<&WordTiming> = seg
        .words
        .iter()
        .filter(|w| w.end > w.start && !w.text.trim().is_empty())
        .collect();
    // Hơn một nửa từ hỏng mốc → coi như không có mốc từ (rơi về mốc đoạn).
    if ok.len() * 2 < seg.words.len() {
        return Vec::new();
    }
    ok.into_iter()
        .map(|w| {
            let mut w = w.clone();
            w.text = clean_text(&w.text);
            w
        })
        .filter(|w| !w.text.is_empty())
        .collect()
}

/// Nhóm TỪ thành cue theo giới hạn ký tự + thời lượng, ưu tiên cắt hết câu.
fn group_by_words(words: &[WordTiming], opts: &CueOpts, out: &mut Vec<WordCue>) {
    let limit_chars = opts.max_chars_per_line * opts.max_lines;
    let mut group: Vec<WordTiming> = Vec::new();
    let mut chars = 0usize;
    for w in words {
        let wlen = w.text.chars().count() + usize::from(!group.is_empty());
        if !group.is_empty()
            && (chars + wlen > limit_chars || w.start - group[0].start >= opts.max_dur)
        {
            flush_word_group(&mut group, out);
            chars = 0;
        }
        chars += w.text.chars().count() + usize::from(!group.is_empty());
        group.push(w.clone());
        // Hết câu → cue gọn theo câu tự nhiên hơn là gộp dài.
        if w.text.ends_with(['.', '!', '?', '…', '。', '！', '？']) {
            flush_word_group(&mut group, out);
            chars = 0;
        }
    }
    flush_word_group(&mut group, out);
}

fn flush_word_group(group: &mut Vec<WordTiming>, out: &mut Vec<WordCue>) {
    if group.is_empty() {
        return;
    }
    // Ưu tiên cắt tại từ KẾT câu (., !, ?) gần cuối nhóm để cue gọn câu.
    let mut cut = group.len();
    for (i, w) in group.iter().enumerate().take(group.len().saturating_sub(1)) {
        if w.text.ends_with(['.', '!', '?', '…', '。', '！', '？']) {
            cut = i + 1;
        }
    }
    let rest = if cut < group.len() { group.split_off(cut) } else { Vec::new() };
    let text = group.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
    let start = group[0].start;
    let end = group.last().map(|w| w.end).unwrap_or(start).max(start);
    let words = std::mem::take(group);
    if !text.trim().is_empty() && end > start {
        out.push(WordCue { start, end, text, words });
    }
    if !rest.is_empty() {
        let start = rest[0].start;
        let end = rest.last().map(|w| w.end).unwrap_or(start).max(start);
        let text = rest.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
        // Phần dư còn lại cũng là một cue (đệ quy qua nhóm mới).
        out.push(WordCue { start, end, text, words: rest });
    }
}

/// Không có mốc từ: tách câu thành DÒNG ≤ max_chars, rồi gom dòng thành cue
/// theo HAI trần: tổng ký tự ≤ max_lines dòng và phần thời lượng theo trọng
/// lượng ký tự ≤ max_dur — nhờ thế cue phủ đều hết đoạn chứ không dồn về đầu.
fn group_by_text(text: &str, start: f64, end: f64, opts: &CueOpts, out: &mut Vec<WordCue>) {
    let limit_chars = opts.max_chars_per_line * opts.max_lines;
    let lines: Vec<String> = split_sentences(text)
        .into_iter()
        .flat_map(|s| {
            if s.chars().count() > opts.max_chars_per_line {
                subtitle::split_text_balanced(&s, opts.max_chars_per_line)
            } else {
                vec![s]
            }
        })
        .collect();
    let total_chars: usize = lines.iter().map(|l| l.chars().count()).sum();
    if total_chars == 0 {
        return;
    }
    let dur = (end - start).max(0.0);
    let sec_per_char = dur / total_chars as f64;
    let mut chunks: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut cur_chars = 0usize;
    for line in lines {
        let n = line.chars().count();
        let over_chars = cur_chars > 0 && cur_chars + n + 1 > limit_chars;
        let over_dur = cur_chars > 0 && (cur_chars + n) as f64 * sec_per_char > opts.max_dur;
        if over_chars || over_dur {
            chunks.push(std::mem::take(&mut cur));
            cur_chars = 0;
        }
        if cur_chars > 0 {
            cur.push(' ');
            cur_chars += 1;
        }
        cur.push_str(&line);
        cur_chars += n;
    }
    if cur_chars > 0 {
        chunks.push(cur);
    }
    // Thời lượng mỗi chunk tỉ lệ theo số ký tự đã gom tới đó.
    let mut t = start;
    let mut spent = 0usize;
    for chunk in &chunks {
        spent += chunk.chars().count();
        let share = dur * spent as f64 / total_chars as f64;
        let c_start = t;
        let c_end = start + share;
        t = c_end;
        out.push(WordCue { start: c_start, end: c_end, text: chunk.clone(), words: Vec::new() });
    }
}

/// Tách câu giữ nguyên dấu kết câu (., !, ?, …).
fn split_sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in text.chars() {
        cur.push(c);
        if matches!(c, '.' | '!' | '?' | '…' | '。' | '！' | '？') {
            let t = cur.trim();
            if !t.is_empty() {
                out.push(t.to_string());
            }
            cur.clear();
        }
    }
    let t = cur.trim();
    if !t.is_empty() {
        out.push(t.to_string());
    }
    out
}

/// Chèn ngắt dòng hiển thị: ≤ max_lines dòng, mỗi dòng ≤ max_chars ký tự.
fn wrap_lines(text: &str, opts: &CueOpts) -> String {
    let flat = text.chars().filter(|c| *c != '\n' && *c != '\r').collect::<String>();
    if flat.chars().count() <= opts.max_chars_per_line {
        return flat;
    }
    let mut lines = subtitle::split_text_balanced(&flat, opts.max_chars_per_line);
    if lines.len() > opts.max_lines {
        // Gộp phần dư vào dòng cuối (hiếm: nhóm trước đã giới hạn tổng ký tự).
        let mut kept: Vec<String> = lines.drain(..opts.max_lines - 1).collect();
        kept.push(lines.join(" "));
        lines = kept;
    }
    lines.join("\n")
}

pub fn word_cues_to_plain(cues: &[WordCue]) -> Vec<Cue> {
    cues.iter()
        .map(|c| Cue { start: c.start, end: c.end, text: c.text.clone() })
        .collect()
}

// ---------------------------------------------------------------------------
// SRT / bảng cue
// ---------------------------------------------------------------------------

/// Cue → nội dung SRT chuẩn (dùng cả khi tải .srt đã nhận dạng về).
pub fn srt_from_cues(cues: &[Cue]) -> String {
    let mut s = String::new();
    for (i, c) in cues.iter().enumerate() {
        s.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            i + 1,
            subtitle::srt_time(c.start),
            subtitle::srt_time(c.end),
            c.text
        ));
    }
    s
}

/// SRT → cue (dùng khi UI mở file .srt vào bảng cue để sửa; hiện chỉ test
/// và tài liệu API dùng trực tiếp).
#[cfg_attr(not(test), allow(dead_code))]
pub fn cues_from_srt(text: &str) -> Result<Vec<Cue>, String> {
    subtitle::parse_srt(text)
}

// ---------------------------------------------------------------------------
// Karaoke theo từ (ASS \kf)
// ---------------------------------------------------------------------------

/// Màu karaoke: đã đọc / chưa đọc.
#[derive(Debug, Clone, PartialEq)]
pub struct KaraokeOpts {
    /// Màu phần ĐÃ đọc (PrimaryColour của ASS).
    pub read_color: String,
    /// Màu phần CHƯA đọc (SecondaryColour của ASS).
    pub unread_color: String,
}

impl Default for KaraokeOpts {
    fn default() -> Self {
        Self { read_color: "#ffd500".into(), unread_color: "#ffffff".into() }
    }
}

/// Dòng karaoke `{\kf<centiseconds>}từ…` — giá trị \kf là phần trăm giây từ
/// mốc kết thúc của TỪ TRƯỚC tới hết từ này (chuẩn karaoke ASS). (pure)
pub fn karaoke_tags(words: &[WordTiming], cue_start: f64) -> String {
    let mut s = String::new();
    let mut prev = cue_start;
    for w in words {
        let end = w.end.max(prev + 0.01);
        let cs = (((end - prev) * 100.0).round() as i64).max(1);
        let text: String = w.text.chars().filter(|c| !matches!(c, '{' | '}' | '\n' | '\r')).collect();
        if text.is_empty() {
            continue;
        }
        s.push_str(&format!("{{\\kf{cs}}}{text}"));
        prev = end;
    }
    s
}

/// Xuất ASS karaoke: màu đã đọc = `read_color` (Primary), chưa đọc =
/// `unread_color` (Secondary). CUE PHẢI có mốc từ (words) — cue không có thì
/// xuất dạng chữ thường. (pure)
pub fn karaoke_ass(cues: &[WordCue], opts: &KaraokeOpts, style: &AssStyle) -> String {
    let mut st = style.clone();
    st.primary = subtitle::ass_style_color(&opts.read_color);
    st.secondary = subtitle::ass_style_color(&opts.unread_color);
    let cues: Vec<Cue> = cues
        .iter()
        .map(|c| {
            let text = if c.words.is_empty() {
                c.text.chars().filter(|x| *x != '\n' && *x != '\r').collect::<String>()
            } else {
                karaoke_tags(&c.words, c.start)
            };
            Cue { start: c.start, end: c.end, text }
        })
        .collect();
    subtitle::render_ass(&cues, &st)
}

/// Cắt cue theo MỘT PHẦN khi chia phần: giữ cue giao với `[start, start+limit)`,
/// dời mốc về 0 (từ ngoài phần bị bỏ) — cho karaoke lẫn phụ đề thường.
pub fn shift_word_cues(cues: &[WordCue], start: f64, limit: f64) -> Vec<WordCue> {
    let end = start + limit;
    let mut out = Vec::new();
    for c in cues {
        if c.end <= start + 0.001 || c.start >= end - 0.001 {
            continue;
        }
        let s = c.start.max(start) - start;
        let e = c.end.min(end) - start;
        let words = c
            .words
            .iter()
            .filter(|w| w.end > start + 0.001 && w.start < end - 0.001)
            .map(|w| WordTiming {
                start: (w.start.max(start) - start).max(0.0),
                end: (w.end.min(end) - start).max(0.0),
                text: w.text.clone(),
            })
            .collect();
        out.push(WordCue { start: s.max(0.0), end: e.max(0.0), text: c.text.clone(), words });
    }
    out
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;

    fn w(start: f64, end: f64, text: &str) -> WordTiming {
        WordTiming { start, end, text: text.into() }
    }

    fn seg(start: f64, end: f64, text: &str) -> AsrSegment {
        AsrSegment { start, end, text: text.into(), words: vec![] }
    }

    #[test]
    fn clean_text_khoang_trang_va_dau_cau() {
        assert_eq!(clean_text("Buổi   sáng ,  thứ hai  ..  trời   đẹp !!"),
            "Buổi sáng, thứ hai. trời đẹp!");
        assert_eq!(clean_text("  Xin   chào  "), "Xin chào");
        assert_eq!(clean_text("..."), ".");
        assert_eq!(clean_text(""), "");
    }

    #[test]
    fn ngat_dong_toi_da_ky_tu_va_so_dong() {
        let long = "Buổi sáng thứ hai trời rất đẹp và chúng ta cùng nhau đi dạo trong công viên rộng lớn gần bờ sông xanh mát";
        assert!(long.chars().count() > 84);
        let (cues, warns) = build_cues(&[seg(0.0, 20.0, long)], &CueOpts::default());
        assert!(warns.is_empty());
        assert!(cues.len() >= 2, "câu dài phải tách thành nhiều cue");
        for c in &cues {
            for line in c.text.split('\n') {
                assert!(line.chars().count() <= 42, "dòng quá 42 ký tự: {line}");
            }
            assert!(c.text.split('\n').count() <= 2, "quá 2 dòng: {}", c.text);
        }
        // Ghép lại đủ chữ (chỉ thêm ngắt dòng, không mất chữ).
        let joined: String = cues.iter().flat_map(|c| c.text.split('\n')).collect::<Vec<_>>().join(" ");
        assert_eq!(joined.replace('\n', " "), long);
    }

    #[test]
    fn gioi_han_thoi_luong_va_khong_chong_lan() {
        // Đoạn 30 giây, chữ dài → nhiều cue, mỗi cue ≤ 6 giây.
        let text = "Một câu rất dài cần phải tách thành nhiều cue nhỏ theo thời lượng. "
            .repeat(4);
        let (cues, _) = build_cues(&[seg(0.0, 30.0, &text)], &CueOpts::default());
        assert!(cues.len() >= 5, "30 giây phải tách ≥ 5 cue, có {}", cues.len());
        let mut prev_end = -1.0;
        for c in &cues {
            assert!(c.end - c.start <= 6.0 + 1e-6, "cue dài quá 6 giây");
            assert!(c.end - c.start >= 1.0 - 1e-6, "cue ngắn hơn 1 giây");
            if prev_end >= 0.0 {
                assert!(c.start >= prev_end - 1e-6, "cue chồng lấn: {} < {prev_end}", c.start);
            }
            prev_end = c.end;
        }
        // Cue đơn lẻ 0.2 giây → kéo dài tối thiểu 1 giây.
        let (one, _) = build_cues(&[seg(5.0, 5.2, "Chào")], &CueOpts::default());
        assert_eq!(one.len(), 1);
        assert!((one[0].end - one[0].start - 1.0).abs() < 1e-6);
    }

    #[test]
    fn bo_cue_lap_ao_giac_va_keu_canh_bao() {
        let segs: Vec<AsrSegment> = (0..6)
            .map(|i| seg(i as f64, i as f64 + 1.0, "Cảm ơn bạn đã xem video."))
            .collect();
        let (cues, warns) = build_cues(&segs, &CueOpts::default());
        assert_eq!(cues.len(), 3, "giữ đúng 3 cue, có {}", cues.len());
        assert_eq!(warns.len(), 1);
        assert!(warns[0].contains("lặp"), "cảnh báo phải nhắc lặp: {}", warns[0]);
        // Câu khác nhau lặp xen kẽ → KHÔNG bị coi là ảo giác.
        let mixed = vec![seg(0.0, 1.0, "Xin chào."), seg(1.0, 2.0, "Tạm biệt."), seg(2.0, 3.0, "Xin chào.")];
        let (cues2, warns2) = build_cues(&mixed, &CueOpts::default());
        assert_eq!(cues2.len(), 3);
        assert!(warns2.is_empty());
    }

    #[test]
    fn moc_tu_day_du_dung_moc_tu() {
        let mut s = seg(0.0, 4.0, "Buổi sáng thứ hai");
        s.words = vec![
            w(0.1, 0.5, "Buổi"),
            w(0.55, 1.0, "sáng"),
            w(1.05, 1.5, "thứ"),
            w(1.55, 2.0, "hai."),
        ];
        let (cues, warns) = build_cues(&[s], &CueOpts::default());
        assert!(warns.is_empty());
        assert_eq!(cues.len(), 1);
        assert_eq!(cues[0].text, "Buổi sáng thứ hai.");
        assert!((cues[0].start - 0.1).abs() < 1e-9);
        assert!((cues[0].end - 2.0).abs() < 1e-9);
    }

    #[test]
    fn moc_tu_thieu_roi_ve_moc_doan() {
        // Toàn bộ từ có mốc 0 (hỏng) → dùng mốc đoạn, có cảnh báo.
        let mut s = seg(3.0, 7.0, "Chào mừng các bạn");
        s.words = vec![w(0.0, 0.0, "Chào"), w(0.0, 0.0, "mừng")];
        let (cues, warns) = build_cues(&[s], &CueOpts::default());
        assert_eq!(cues.len(), 1);
        assert!((cues[0].start - 3.0).abs() < 1e-9);
        assert!((cues[0].end - 7.0).abs() < 1e-9);
        assert!(!warns.is_empty(), "phải cảnh báo mốc từ thiếu");
        // Một nửa từ hỏng mốc → vẫn coi như thiếu, dùng mốc đoạn.
        let mut half = seg(0.0, 2.0, "A B C D");
        half.words = vec![w(0.0, 0.0, "A"), w(0.1, 0.2, "B"), w(0.3, 0.4, "C"), w(0.0, 0.0, "D")];
        let (c2, w2) = build_cues(&[half], &CueOpts::default());
        assert_eq!(c2.len(), 1);
        assert!(!w2.is_empty());
    }

    #[test]
    fn cat_uu_tien_het_cau_khi_dung_moc_tu() {
        // Vượt số ký tự nhưng có từ kết câu → cắt tại từ đó.
        let mut s = seg(0.0, 6.0, "");
        let mut words = vec![w(0.1, 0.5, "Hôm"), w(0.55, 1.0, "nay"), w(1.05, 1.6, "là."), ];
        for t in ["Một", "hai", "ba", "bốn", "năm", "sáu"] {
            words.push(w(1.7, 2.4, t));
        }
        s.words = words;
        s.text = "Hôm nay là. Một hai ba bốn năm sáu".to_string();
        let (word_cues, _) = build_word_cues(&[s], &CueOpts::default());
        assert_eq!(word_cues.len(), 2);
        assert_eq!(word_cues[0].text, "Hôm nay là.");
        assert!(word_cues[0].words.len() == 3);
    }

    #[test]
    fn tu_rong_va_doan_rong_bi_bo() {
        let segs = vec![seg(0.0, 1.0, "   "), seg(1.0, 2.0, ".."), seg(2.0, 3.0, "Xin chào")];
        let (cues, _) = build_cues(&segs, &CueOpts::default());
        assert_eq!(cues.len(), 1);
        assert_eq!(cues[0].text, "Xin chào");
    }

    #[test]
    fn srt_vong_lap() {
        let cues = vec![
            Cue { start: 0.0, end: 2.5, text: "Dòng một\nDòng hai".into() },
            Cue { start: 3.0, end: 4.0, text: "Kết thúc".into() },
        ];
        let text = srt_from_cues(&cues);
        assert!(text.contains("00:00:00,000 --> 00:00:02,500"));
        assert!(text.contains("Dòng hai"));
        let back = cues_from_srt(&text).unwrap();
        assert_eq!(back.len(), 2);
        assert!((back[0].start - 0.0).abs() < 1e-9 && (back[0].end - 2.5).abs() < 1e-9);
        assert_eq!(back[0].text, "Dòng một\nDòng hai");
    }

    #[test]
    fn karaoke_tag_theo_tu() {
        let words = [w(0.5, 1.0, "Buổi"), w(1.0, 1.2, "sáng")];
        let tags = karaoke_tags(&words, 0.5);
        // \kf tính bằng CENTI-giây: 0.5→1.0 = 50, 1.0→1.2 = 20.
        assert_eq!(tags, "{\\kf50}Buổi{\\kf20}sáng");
        // Từ thứ hai lùi mốc → vẫn tăng dần, không âm/không 0.
        let odd = [w(0.0, 0.4, "A"), w(0.3, 0.5, "B")];
        let t2 = karaoke_tags(&odd, 0.0);
        assert!(t2.contains("{\\kf40}A"));
        assert!(t2.contains("{\\kf10}B") || t2.contains("{\\kf20}B"), "{t2}");
        // Dấu ngoặc nhọn trong chữ không phá tag.
        let braces = [w(0.0, 0.4, "a{b}")];
        assert_eq!(karaoke_tags(&braces, 0.0), "{\\kf40}ab");
    }

    #[test]
    fn karaoke_ass_co_mau_doc_chua_doc() {
        let cue = WordCue {
            start: 0.0,
            end: 1.0,
            text: "Xin chào".into(),
            words: vec![w(0.0, 0.5, "Xin"), w(0.5, 1.0, "chào")],
        };
        let style = AssStyle {
            fontname: "DejaVu Sans".into(),
            fontsize: 40,
            primary: "&H000000FF".into(),
            secondary: "&H000000FF".into(),
            outline_color: "&H00000000".into(),
            bold: true,
            alignment: 2,
            margin_l: 10,
            margin_r: 10,
            margin_v: 10,
            kind: crate::subtitle::SubtitleStyleKind::Classic,
            play_res_x: 1080,
            play_res_y: 1920,
        };
        let ass = karaoke_ass(&[cue], &KaraokeOpts::default(), &style);
        assert!(ass.contains("{\\kf50}Xin{\\kf50}chào"), "{ass}");
        // Primary = màu ĐÃ đọc (vàng #ffd500 → &H0000D5FF), Secondary = chưa đọc.
        assert!(ass.contains("RVM,DejaVu Sans,40,&H0000D5FF,&H00FFFFFF"), "{ass}");
        // Cue không có mốc từ → chữ thường, không tag \kf.
        let plain = WordCue { start: 1.0, end: 2.0, text: "Chào".into(), words: vec![] };
        let ass2 = karaoke_ass(&[plain], &KaraokeOpts::default(), &style);
        assert!(ass2.contains("Chào"));
        assert!(!ass2.contains("\\kf"));
    }

    #[test]
    fn shift_word_cues_theo_phan() {
        let cues = vec![
            WordCue { start: 0.0, end: 1.0, text: "A".into(), words: vec![w(0.1, 0.9, "A")] },
            WordCue { start: 5.0, end: 7.0, text: "B".into(), words: vec![w(5.2, 6.8, "B")] },
            WordCue { start: 9.5, end: 12.0, text: "C".into(), words: vec![w(9.6, 11.9, "C")] },
        ];
        // Phần [5, 10): chỉ cue B và phần đầu cue C, mốc dời về 0.
        let shifted = shift_word_cues(&cues, 5.0, 5.0);
        assert_eq!(shifted.len(), 2);
        assert!((shifted[0].start - 0.0).abs() < 1e-9 && (shifted[0].end - 2.0).abs() < 1e-9);
        assert!((shifted[1].start - 4.5).abs() < 1e-9 && (shifted[1].end - 5.0).abs() < 1e-9);
        assert!((shifted[1].words[0].end - 5.0).abs() < 1e-9);
    }

    #[test]
    fn tu_choi_tuy_chon_vo_ngo() {
        for bad in [
            CueOpts { max_chars_per_line: 0, ..Default::default() },
            CueOpts { max_lines: 0, ..Default::default() },
            CueOpts { max_dur: 1.0, ..Default::default() },
            CueOpts { min_dur: 10.0, max_dur: 3.0, ..Default::default() },
            CueOpts { max_repeats: 0, ..Default::default() },
        ] {
            assert!(bad.validate().is_err(), "phải từ chối: {bad:?}");
        }
        assert!(CueOpts::default().validate().is_ok());
    }
}
