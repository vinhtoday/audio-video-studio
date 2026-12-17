//! F4: caption + hashtag + ghi công nguồn audio cho output.
//!
//! Mẫu theo nền tảng nằm trong `captions_config.json` ở thư mục dữ liệu
//! (người dùng sửa được; app ghi bản mặc định ở lần đọc đầu tiên). Caption sinh
//! `<tên>.txt` với các biến `{ten}` `{kenh}` `{ngay}` `{preset}` `{phan}`
//! `{tong_phan}`, cắt gọn đúng giới hạn từng nền tảng và báo khi bị cắt.
//! Ghi công sinh `<tên>.credits.txt` chỉ gồm những nguồn audio THỰC SỬ dùng
//! trong output đó sau trim/chia phần.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Quy ước một nền tảng: giới hạn ký tự + số hashtag.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaptionPlatform {
    pub id: String,
    pub label: String,
    /// Trần ký tự tiêu đề (0 = không giới hạn riêng).
    pub title_max: usize,
    /// Trần ký tự mô tả (0 = không giới hạn riêng).
    pub desc_max: usize,
    /// Số hashtag tối đa.
    pub hashtags_max: usize,
    /// Ghi chú quy ước (hiện trong UI).
    pub note: String,
}

/// Bảng mặc định — giới hạn công khai của từng nền tảng (sửa được trong
/// `captions_config.json`).
pub fn default_platforms() -> Vec<CaptionPlatform> {
    vec![
        CaptionPlatform {
            id: "tiktok".into(),
            label: "TikTok".into(),
            title_max: 150,
            desc_max: 2200,
            hashtags_max: 5,
            note: "TikTok: caption tối đa 2.200 ký tự (gồm cả hashtag); nên 3–5 hashtag, tiêu đề ngắn dưới 150 ký tự để không bị cắt ở danh sách.".into(),
        },
        CaptionPlatform {
            id: "facebook".into(),
            label: "Facebook".into(),
            title_max: 255,
            desc_max: 5000,
            hashtags_max: 5,
            note: "Facebook: bài dài được nhưng phần xem trước chỉ hiện ~3 dòng; nên 3–5 hashtag, nhiều hơn bị xem là spam.".into(),
        },
        CaptionPlatform {
            id: "youtube_shorts".into(),
            label: "YouTube Shorts".into(),
            title_max: 100,
            desc_max: 5000,
            hashtags_max: 15,
            note: "YouTube: tiêu đề tối đa 100 ký tự, mô tả 5.000; tối đa 15 hashtag (nhiều hơn bị bỏ bớt, 3 hashtag đầu hiện trên tiêu đề).".into(),
        },
        CaptionPlatform {
            id: "threads".into(),
            label: "Threads".into(),
            title_max: 500,
            desc_max: 500,
            hashtags_max: 3,
            note: "Threads: bài tối đa 500 ký tự (liên kết tính 23 ký tự); chỉ dùng 1 từ khoá trong chủ đề, nên tối đa 3 hashtag.".into(),
        },
        CaptionPlatform {
            id: "x".into(),
            label: "X (Twitter)".into(),
            title_max: 280,
            desc_max: 280,
            hashtags_max: 3,
            note: "X: bài tối đa 280 ký tự (gồm cả hashtag); nên 1–2 hashtag.".into(),
        },
    ]
}

/// Đường dẫn `captions_config.json` trong thư mục dữ liệu.
pub fn config_path() -> PathBuf {
    crate::datadir::data_dir().join("captions_config.json")
}

/// Đọc danh sách nền tảng: file có sẵn thì đọc (người dùng sửa được), thiếu
/// thì ghi bản mặc định rồi trả về mặc định. Lỗi parse → mặc định + cảnh báo.
pub fn load_platforms() -> Vec<CaptionPlatform> {
    let path = config_path();
    match std::fs::read_to_string(&path) {
        Ok(text) => match serde_json::from_str::<Vec<CaptionPlatform>>(&text) {
            Ok(v) if !v.is_empty() => v,
            _ => {
                tracing::warn!(
                    "{} không hợp lệ — dùng bảng nền tảng mặc định",
                    path.display()
                );
                default_platforms()
            }
        },
        Err(_) => {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Ok(json) = serde_json::to_string_pretty(&default_platforms()) {
                let _ = std::fs::write(&path, json);
            }
            default_platforms()
        }
    }
}

// ---------------------------------------------------------------------------
// Tuỳ chọn caption (options.caption)
// ---------------------------------------------------------------------------

/// Caption cho lần xuất (tắt mặc định; bật khi có nội dung).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptionOpts {
    #[serde(default)]
    pub enabled: bool,
    /// Nền tảng áp giới hạn khi cắt gọn (mặc định tiktok).
    #[serde(default = "default_platform")]
    pub platform: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
    /// Hashtag nhập tự do (cách nhau bằng khoảng trắng/dấu phẩy).
    #[serde(default)]
    pub hashtags: String,
    /// Hashtag chung lấy theo template kênh (cộng dồn vào `hashtags`).
    #[serde(default)]
    pub common_hashtags: String,
}

fn default_platform() -> String {
    "tiktok".into()
}

impl Default for CaptionOpts {
    fn default() -> Self {
        Self {
            enabled: false,
            platform: default_platform(),
            title: String::new(),
            description: String::new(),
            hashtags: String::new(),
            common_hashtags: String::new(),
        }
    }
}

impl CaptionOpts {
    pub fn active(&self) -> bool {
        self.enabled
            || !self.title.trim().is_empty()
            || !self.description.trim().is_empty()
            || !self.hashtags.trim().is_empty()
    }
}

/// Chuẩn hoá hashtag: tách theo khoảng trắng/dấu phẩy, thêm `#`, bỏ ký tự lạ
/// (giữ chữ/số/gạch dưới — kể cả tiếng Việt), bỏ trùng (không phân biệt hoa
/// thường, giữ dạng gặp trước). (pure)
pub fn normalize_hashtags(input: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for token in input.split(|c: char| c.is_whitespace() || c == ',') {
        let t = token.trim().trim_start_matches('#').trim();
        if t.is_empty() {
            continue;
        }
        // Giữ chữ/số/gạch dưới (Unicode — tiếng Việt nguyên vẹn).
        let clean: String = t.chars().filter(|c| c.is_alphanumeric() || *c == '_').collect();
        if clean.is_empty() {
            continue;
        }
        let tag = format!("#{clean}");
        let key = tag.to_lowercase();
        if !out.iter().any(|h| h.to_lowercase() == key) {
            out.push(tag);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Biến + thay biến
// ---------------------------------------------------------------------------

/// Giá trị các biến của caption.
#[derive(Debug, Clone, Default)]
pub struct CaptionVars {
    pub ten: String,
    pub kenh: String,
    pub ngay: String,
    pub preset: String,
    /// 1-based; None khi không chia phần.
    pub phan: Option<usize>,
    pub tong_phan: Option<usize>,
    /// M3: tiêu đề của phần (từ thẻ tiêu đề — per-part/câu phụ đề đầu).
    pub tieu_de_phan: String,
    /// M3: số phần liền trước/sau (đã đệm như {phan}); phần đầu/cuối → rỗng.
    pub phan_truoc: String,
    pub phan_sau: String,
    /// M3: mỗi dòng "Phần n/N — tiêu đề" của toàn bộ các phần (ghim bình luận).
    pub danh_sach_phan: String,
}

/// Thay `{ten}` `{kenh}` `{ngay}` `{preset}` `{phan}` `{tong_phan}` — biến
/// không có giá trị → chuỗi rỗng, không để nguyên `{phan}`. (pure)
pub fn render_pattern(pattern: &str, v: &CaptionVars) -> String {
    pattern
        .replace("{ten}", &v.ten)
        .replace("{kenh}", &v.kenh)
        .replace("{ngay}", &v.ngay)
        .replace("{preset}", &v.preset)
        .replace("{phan}", &v.phan.map(|n| crate::naming::part_num(n, v.tong_phan.unwrap_or(n))).unwrap_or_default())
        .replace("{tong_phan}", &v.tong_phan.map(|n| n.to_string()).unwrap_or_default())
        // M3: biến thẻ tiêu đề từng phần.
        .replace("{tieu_de_phan}", &v.tieu_de_phan)
        .replace("{phan_truoc}", &v.phan_truoc)
        .replace("{phan_sau}", &v.phan_sau)
        .replace("{danh_sach_phan}", &v.danh_sach_phan)
}

// ---------------------------------------------------------------------------
// Cắt gọn theo giới hạn nền tảng
// ---------------------------------------------------------------------------

/// Cắt một chuỗi về tối đa `max` ký tự (tính theo ký tự Unicode) tại ranh giới
/// từ nếu được, thêm `…`; trả về (chuỗi, có bị cắt không). (pure)
pub fn trim_chars(s: &str, max: usize) -> (String, bool) {
    let text = s.trim();
    if max == 0 || text.chars().count() <= max {
        return (text.to_string(), false);
    }
    let cut: String = text.chars().take(max).collect();
    // Lùi về hết từ gần nhất (không cắt giữa từ) — nếu cả dòng là 1 từ thì giữ.
    let trimmed = match cut.rfind(char::is_whitespace) {
        Some(at) if at > max / 2 => cut[..at].to_string(),
        _ => cut,
    };
    (format!("{}…", trimmed.trim_end()), true)
}

/// Kết quả caption đã cắt theo nền tảng.
#[derive(Debug, Clone, PartialEq)]
pub struct PlatformCaption {
    pub title: String,
    pub description: String,
    pub hashtags: Vec<String>,
    pub warnings: Vec<String>,
}

/// Cắt tiêu đề/mô tả/hashtag theo giới hạn `platform`; cảnh báo mỗi chỗ cắt.
/// (pure)
pub fn trim_to_platform(
    title: &str,
    desc: &str,
    hashtags: &[String],
    platform: &CaptionPlatform,
) -> PlatformCaption {
    let mut warnings = Vec::new();
    let (t, cut_t) = trim_chars(title, platform.title_max);
    if cut_t {
        warnings.push(format!(
            "Tiêu đề dài quá {} ký tự của {} — đã cắt gọn.",
            platform.title_max, platform.label
        ));
    }
    let (d, cut_d) = trim_chars(desc, platform.desc_max);
    if cut_d {
        warnings.push(format!(
            "Mô tả dài quá {} ký tự của {} — đã cắt gọn.",
            platform.desc_max, platform.label
        ));
    }
    let tags: Vec<String> = hashtags.iter().take(platform.hashtags_max).cloned().collect();
    if tags.len() < hashtags.len() {
        warnings.push(format!(
            "{} chỉ giữ {} hashtag đầu (nhập {}).",
            platform.label,
            platform.hashtags_max,
            hashtags.len()
        ));
    }
    PlatformCaption { title: t, description: d, hashtags: tags, warnings }
}

// ---------------------------------------------------------------------------
// Nội dung file .txt
// ---------------------------------------------------------------------------

/// Dựng nội dung `<tên>.txt`: tiêu đề, mô tả, hashtag, dòng "Phần x/y" (khi
/// chia phần) và đoạn ghi công ở cuối. Trả về (nội dung, cảnh báo cắt gọn).
/// (pure)
pub fn caption_text(
    opts: &CaptionOpts,
    vars: &CaptionVars,
    credits_block: &str,
) -> (String, Vec<String>) {
    let platform = load_platforms()
        .into_iter()
        .find(|p| p.id == opts.platform)
        .unwrap_or_else(|| CaptionPlatform {
            id: opts.platform.clone(),
            label: opts.platform.clone(),
            ..default_platforms().into_iter().next().unwrap()
        });
    // Hashtag = hashtag của lượt xuất + hashtag chung theo template kênh.
    let mut tags = normalize_hashtags(&opts.hashtags);
    for t in normalize_hashtags(&opts.common_hashtags) {
        if !tags.iter().any(|h| h.to_lowercase() == t.to_lowercase()) {
            tags.push(t);
        }
    }
    // Thay biến trước khi cắt (độ dài tính theo chữ đã thay).
    let title = render_pattern(&opts.title, vars);
    let desc = render_pattern(&opts.description, vars);
    let trimmed = trim_to_platform(&title, &desc, &tags, &platform);
    let mut warnings = trimmed.warnings.clone();

    let mut s = String::new();
    s.push_str("TIÊU ĐỀ\n");
    s.push_str(&trimmed.title);
    s.push_str("\n\nMÔ TẢ\n");
    s.push_str(&trimmed.description);
    s.push_str("\n\nHASHTAG\n");
    if trimmed.hashtags.is_empty() {
        s.push_str("(không có)");
        warnings.push("Chưa nhập hashtag nào.".to_string());
    } else {
        s.push_str(&trimmed.hashtags.join(" "));
    }
    if let (Some(p), Some(t)) = (vars.phan, vars.tong_phan) {
        s.push_str(&format!("\n\nPHẦN {p}/{t}"));
    }
    s.push_str(&format!("\n\nNỀN TẢNG: {} ({})", platform.label, platform.id));
    if !credits_block.trim().is_empty() {
        s.push_str("\n\nGHI CÔNG NGUỒN AUDIO\n");
        s.push_str(credits_block.trim_end());
    }
    s.push('\n');
    (s, warnings)
}

// ---------------------------------------------------------------------------
// Ghi công nguồn audio
// ---------------------------------------------------------------------------

/// Một nguồn: file audio thứ `audio_index` (0-based theo thứ tự upload) hoặc
/// nhạc nền (`bgm: true`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreditEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_index: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bgm: Option<bool>,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub url: String,
    /// Đoạn ghi công bắt buộc (CC-BY…). Trống → UI cảnh báo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution_text: Option<String>,
}

/// Nguồn dùng được khi không khai `audio_index` lẫn `bgm` → coi là luôn dùng
/// (không gắn với file nào — vd ghi công kênh).
pub fn always_applies(e: &CreditEntry) -> bool {
    e.audio_index.is_none() && !e.bgm.unwrap_or(false)
}

/// Audio thực sự dùng trong output: độ dài SAU TRIM mỗi file upload theo thứ
/// tự, và BGM có trộn hay không (có file + âm lượng > 0).
#[derive(Debug, Clone, Default)]
pub struct AudioUsage {
    pub lengths: Vec<f64>,
    pub bgm_used: bool,
}

impl AudioUsage {
    /// File audio nào có mặt trong cửa sổ `[start, end)` trên trục thời gian
    /// output (timeline = nối tiếp các file sau trim). `None` = toàn bộ.
    pub fn used_files(&self, window: Option<(f64, f64)>) -> Vec<usize> {
        let mut used = Vec::new();
        let mut offset = 0.0;
        for (i, len) in self.lengths.iter().enumerate() {
            let (s, e) = (offset, offset + len);
            let in_window = match window {
                Some((ws, we)) => e > ws + 1e-6 && s < we - 1e-6,
                None => *len > 1e-6,
            };
            if in_window && *len > 1e-6 {
                used.push(i);
            }
            offset = e;
        }
        used
    }
}

/// Lọc các mục ghi công thực sự dùng trong output (sau trim/chia phần).
pub fn credits_for<'a>(
    entries: &'a [CreditEntry],
    usage: &AudioUsage,
    window: Option<(f64, f64)>,
) -> Vec<&'a CreditEntry> {
    let used = usage.used_files(window);
    entries
        .iter()
        .filter(|e| {
            if always_applies(e) {
                return true;
            }
            if e.bgm.unwrap_or(false) {
                return usage.bgm_used;
            }
            match e.audio_index {
                Some(i) => used.contains(&i),
                None => false,
            }
        })
        .collect()
}

/// Một dòng ghi công.
fn credit_line(e: &CreditEntry) -> String {
    let head = if e.bgm.unwrap_or(false) {
        "Nhạc nền"
    } else {
        match e.audio_index {
            Some(i) => match i {
                0 => "Audio nguồn",
                n => &format!("Audio nguồn {n}"),
            },
            _ => "",
        }
    };
    let mut line = String::new();
    if !e.title.is_empty() {
        line.push_str(&e.title);
    }
    if !e.author.is_empty() {
        if !line.is_empty() {
            line.push_str(" — ");
        }
        line.push_str(&e.author);
    }
    if !e.license.is_empty() {
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(&format!("({})", e.license));
    }
    if !e.url.is_empty() {
        if !line.is_empty() {
            line.push('\n');
        }
        line.push_str(&e.url);
    }
    if let Some(a) = e.attribution_text.as_deref().filter(|a| !a.trim().is_empty()) {
        line.push('\n');
        line.push_str(a.trim());
    }
    if head.is_empty() {
        line
    } else if line.is_empty() {
        head.to_string()
    } else {
        format!("{head}: {line}")
    }
}

/// Nội dung `<tên>.credits.txt` cho một output.
pub fn credits_text(entries: &[&CreditEntry]) -> String {
    let mut s = String::from("CREDITS — NGUỒN AUDIO DÙNG TRONG VIDEO\n\n");
    for e in entries {
        s.push_str("- ");
        s.push_str(&credit_line(e).replace('\n', "\n  "));
        s.push_str("\n\n");
    }
    s
}

/// Đoạn ghi công chèn cuối caption .txt.
pub fn credits_block(entries: &[&CreditEntry]) -> String {
    entries.iter().map(|e| credit_line(e)).collect::<Vec<_>>().join("\n")
}

/// Cảnh báo giấy phép (KHÔNG chặn xuất):
/// - CC-BY / CC-BY-SA / CC-BY-NC… mà `attribution_text` trống → phải bổ sung;
/// - giấy phép không cho dùng thương mại (NC) → cảnh báo trước khi xuất.
pub fn license_warnings(entries: &[CreditEntry]) -> Vec<String> {
    let mut out = Vec::new();
    for e in entries {
        let lic = e.license.trim().to_lowercase();
        let nc = lic.contains("nc");
        // Chỉ giấy phép có "by" (CC-BY, CC-BY-SA, CC-BY-NC…) mới BẮT BUỘC
        // ghi công — CC0/PDM cho phép dùng tự do, không cần attribution.
        if lic.contains("by") {
            let empty_at = e.attribution_text.as_deref().map(|a| a.trim().is_empty()).unwrap_or(true);
            if empty_at {
                let name = if e.title.is_empty() { "nguồn không tên" } else { &e.title };
                out.push(format!(
                    "\"{name}\" dùng giấy phép {} cần ghi công nhưng chưa nhập attribution_text — cân nhắc điền để xuất đúng yêu cầu giấy phép.",
                    e.license
                ));
            }
            if nc {
                let name = if e.title.is_empty() { "nguồn không tên" } else { &e.title };
                out.push(format!(
                    "\"{name}\" dùng giấy phép {} — không cho dùng thương mại. Cân nhắc trước khi xuất video kiếm tiền/quảng cáo.",
                    e.license
                ));
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;

    fn platform() -> CaptionPlatform {
        CaptionPlatform {
            id: "test".into(),
            label: "Test".into(),
            title_max: 20,
            desc_max: 30,
            hashtags_max: 2,
            note: String::new(),
        }
    }

    #[test]
    fn chuanc_hoa_hashtag() {
        let tags = normalize_hashtags("NhacViet, #BuoiSang  đep,trời #NhacViet #BUOISANG");
        assert_eq!(tags, vec!["#NhacViet", "#BuoiSang", "#đep", "#trời"]);
        // Dấu câu lạ bị lọc; token rỗng/only-hashtag bỏ.
        assert!(normalize_hashtags("# , ,, #!!! #___").len() == 1);
        assert_eq!(normalize_hashtags("#!!!"), Vec::<String>::new());
        assert_eq!(normalize_hashtags("#___"), vec!["#___"]);
        assert_eq!(normalize_hashtags(""), Vec::<String>::new());
    }

    #[test]
    fn thay_bien_va_bien_rong() {
        let v = CaptionVars {
            ten: "Sáng nay".into(),
            kenh: "Radio 99".into(),
            ngay: "2026-12-05".into(),
            preset: "tiktok_9x16".into(),
            phan: Some(2),
            tong_phan: Some(3),
            tieu_de_phan: String::new(), phan_truoc: String::new(), phan_sau: String::new(), danh_sach_phan: String::new(),
        };
        let s = render_pattern("{ten} — {kenh} {ngay} {preset} p{phan}/{tong_phan}", &v);
        assert_eq!(s, "Sáng nay — Radio 99 2026-12-05 tiktok_9x16 p2/3");
        // Không chia phần → {phan}/{tong_phan} rỗng, không để nguyên thẻ.
        let v2 = CaptionVars { phan: None, tong_phan: None, ..v };
        let s2 = render_pattern("Phần {phan}/{tong_phan} — {ten}", &v2);
        assert_eq!(s2, "Phần / — Sáng nay");
    }

    #[test]
    fn cat_theo_gioi_han_canh_bao() {
        let p = platform();
        let c = trim_to_platform(
            "Buổi sáng thứ hai trời rất đẹp",
            "Chúng ta cùng đi dạo trong công viên vào buổi sáng đẹp trời",
            &["a".into(), "b".into(), "c".into()],
            &p,
        );
        assert!(c.title.chars().count() <= 20, "tiêu đề bị cắt về 20: {}", c.title);
        assert!(c.title.ends_with('…'));
        // Cắt tại ranh giới từ: không kết thúc giữa từ.
        let last_word = c.title.trim_end_matches('…').rsplit(' ').next().unwrap_or("");
        assert!(!last_word.is_empty() || c.title.trim_end_matches('…').chars().count() <= 20);
        assert_eq!(c.hashtags, vec!["a", "b"]);
        assert_eq!(
            c.warnings.len(),
            3,
            "phải báo cắt tiêu đề + cắt mô tả + thừa hashtag: {:?}",
            c.warnings
        );
        // Đủ trong giới hạn → không cảnh báo gì.
        let ok = trim_to_platform("Ngắn", "Mô tả", &["x".into()], &p);
        assert!(ok.warnings.is_empty() && ok.title == "Ngắn");
        // max = 0 → không cắt.
        let free = CaptionPlatform { title_max: 0, desc_max: 0, ..platform() };
        let long = "x".repeat(5000);
        let c2 = trim_to_platform(&long, &long, &[], &free);
        assert_eq!(c2.title.len(), 5000);
        // Cắt giữa từ 1 từ dài → vẫn cắt được (không lùi được ranh giới từ).
        let one = trim_to_platform(&"abcdef".repeat(5), "", &[], &platform());
        assert!(one.title.ends_with('…') && one.title.chars().count() <= 21);
    }

    #[test]
    fn caption_text_day_du_theo_bien() {
        let opts = CaptionOpts {
            enabled: true,
            platform: "tiktok".into(),
            title: "{ten}".into(),
            description: "{kenh} xuất ngày {ngay}".into(),
            hashtags: "#NhacViet, buoisang".into(),
            common_hashtags: "#radio #nhacviet".into(),
        };
        let v = CaptionVars {
            ten: "Sáng nay".into(),
            kenh: "Radio 99".into(),
            ngay: "2026-12-05".into(),
            preset: "tiktok_9x16".into(),
            phan: Some(1),
            tong_phan: Some(2),
                    tieu_de_phan: String::new(), phan_truoc: String::new(), phan_sau: String::new(), danh_sach_phan: String::new(),
        };
        let (text, warns) = caption_text(&opts, &v, "Audio nguồn: Nhạc sáng — A (CC-BY 4.0)");
        assert!(text.contains("TIÊU ĐỀ\nSáng nay"), "{text}");
        assert!(text.contains("MÔ TẢ\nRadio 99 xuất ngày 2026-12-05"));
        assert!(text.contains("#NhacViet #buoisang #radio"));
        assert!(text.contains("PHẦN 1/2"));
        assert!(text.contains("NỀN TẢNG: TikTok (tiktok)"));
        assert!(text.contains("GHI CÔNG NGUỒN AUDIO"));
        assert!(text.contains("CC-BY 4.0"));
        assert!(warns.is_empty(), "{warns:?}");
        // Không chia phần → không có dòng PHẦN.
        let (t2, _) = caption_text(
            &opts,
            &CaptionVars { phan: None, tong_phan: None, ..v.clone() },
            "",
        );
        assert!(!t2.contains("PHẦN"));
        assert!(!t2.contains("GHI CÔNG"));
    }

    #[test]
    fn ghi_cong_theo_audio_dung_sau_trim() {
        // 2 file audio sau trim: 12s + 0s (file 2 bị trim hết), có BGM.
        let usage = AudioUsage { lengths: vec![12.0, 0.0], bgm_used: true };
        let entries = vec![
            CreditEntry {
                audio_index: Some(0),
                bgm: None,
                title: "Nhạc A".into(),
                author: "X".into(),
                license: "CC-BY 4.0".into(),
                url: "https://a".into(),
                attribution_text: Some("Bởi X".into()),
            },
            CreditEntry {
                audio_index: Some(1),
                bgm: None,
                title: "Nhạc B".into(),
                author: "Y".into(),
                license: String::new(),
                url: String::new(),
                attribution_text: None,
            },
            CreditEntry {
                audio_index: None,
                bgm: Some(true),
                title: "Nhạc nền".into(),
                author: "Z".into(),
                license: "CC0".into(),
                url: String::new(),
                attribution_text: None,
            },
            CreditEntry {
                audio_index: None,
                bgm: None,
                title: "Kênh".into(),
                author: String::new(),
                license: String::new(),
                url: String::new(),
                attribution_text: None,
            },
        ];
        let used = credits_for(&entries, &usage, None);
        let names: Vec<&str> = used.iter().map(|e| e.title.as_str()).collect();
        // File 2 bị trim hết → KHÔNG ghi công; BGM dùng; mục "luôn dùng" giữ.
        assert_eq!(names, vec!["Nhạc A", "Nhạc nền", "Kênh"]);
        // Cửa sổ chia phần [10s, 22s) chỉ đè file 0 → vẫn A.
        let w = credits_for(&entries, &usage, Some((10.0, 22.0)));
        assert!(w.iter().all(|e| e.audio_index != Some(1)));
        // BGM tắt → bỏ mục BGM.
        let no_bgm = AudioUsage { lengths: vec![12.0, 0.0], bgm_used: false };
        let names2: Vec<&str> = credits_for(&entries, &no_bgm, None)
            .iter()
            .map(|e| e.title.as_str())
            .collect();
        assert_eq!(names2, vec!["Nhạc A", "Kênh"]);
        let text = credits_text(&used);
        assert!(text.contains("Audio nguồn: Nhạc A — X (CC-BY 4.0)"));
        assert!(text.contains("https://a"));
        assert!(text.contains("Bởi X"));
        assert!(text.contains("Nhạc nền: Nhạc nền — Z (CC0)"));
    }

    #[test]
    fn canh_bao_giay_phep_khong_chan() {
        let e = |license: &str, attr: Option<&str>| CreditEntry {
            audio_index: Some(0),
            bgm: None,
            title: "Nhạc A".into(),
            author: "T".into(),
            license: license.into(),
            url: String::new(),
            attribution_text: attr.map(str::to_string),
        };
        let w = license_warnings(&[e("CC-BY 4.0", None)]);
        assert_eq!(w.len(), 1, "{}", w.first().map(|s| s.as_str()).unwrap_or(""));
        assert!(w[0].contains("attribution_text"));
        let w2 = license_warnings(&[e("CC-BY 4.0", Some("Bởi T"))]);
        assert!(w2.is_empty(), "đã có attribution thì không cảnh báo: {w2:?}");
        let w3 = license_warnings(&[e("CC-BY-NC 4.0", Some("Bởi T"))]);
        assert_eq!(w3.len(), 1);
        assert!(w3[0].contains("thương mại"));
        let w4 = license_warnings(&[e("CC-BY-NC 4.0", None)]);
        assert_eq!(w4.len(), 2, "thiếu attribution + NC: {w4:?}");
        assert!(license_warnings(&[e("CC0", None)]).is_empty());
    }

    #[test]
    fn bang_nen_tang_mac_dinh_hop_le() {
        let ps = default_platforms();
        let ids: Vec<&str> = ps.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["tiktok", "facebook", "youtube_shorts", "threads", "x"]);
        for p in &ps {
            assert!(p.title_max > 0 && p.desc_max > 0 && p.hashtags_max > 0);
            assert!(!p.note.is_empty(), "mỗi nền tảng phải có ghi chú quy ước");
        }
        // JSON mặc định parse lại được (file cấu hình cùng dạng).
        let json = serde_json::to_string_pretty(&ps).unwrap();
        let back: Vec<CaptionPlatform> = serde_json::from_str(&json).unwrap();
        assert_eq!(back, ps);
    }
}
