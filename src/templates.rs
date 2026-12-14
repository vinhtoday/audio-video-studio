//! C2: Template kênh — lưu lại TOÀN BỘ tuỳ chọn KHÔNG phải file của một job
//! (preset, chế độ khung, chữ overlay, phụ đề, watermark kể cả logo,
//! visualizer, thanh tiến độ, âm lượng/fade, nhạc nền/ducking/loudnorm, chất
//! lượng, mẫu đặt tên) kèm tên template.
//!
//! Lưu trữ trong thư mục dữ liệu:
//! `templates/<slug>/template.json` + `logo.png` + `font.ttf` (nếu có).
//! `template.json = { "version": 1, "name": "…", "options": {…JobOptions…},
//!                   "font_name"?: "…", "created_at": "…", "updated_at": "…" }`
//!
//! An toàn: slug chỉ chứa `[a-z0-9-]` (tối đa 64) nên không thể path
//! traversal; mọi file đều nằm trong `templates_dir()`. Dữ liệu sai (JSON
//! hỏng, phiên bản không hỗ trợ, options ngoài khoảng) bị BỎ QUA kèm thông
//! báo khi liệt kê, hoặc báo 400/404 ở route từng template — không bao giờ
//! làm chết ứng dụng.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use crate::jobs::JobOptions;
use crate::naming::{self, OutputNamePlan};
use crate::presets::Registry;
use crate::textover::{FontChoice, WmKind};

/// Phiên bản cấu trúc template.json — file có `version` khác bị coi là không
/// hỗ trợ (bỏ qua + thông báo).
pub const TEMPLATE_VERSION: u32 = 1;
pub const TEMPLATE_JSON: &str = "template.json";
pub const LOGO_FILE: &str = "logo.png";
pub const FONT_FILE: &str = "font.ttf";
const MAX_SLUG_LEN: usize = 64;
const MAX_NAME_LEN: usize = 80;

pub fn templates_dir() -> PathBuf {
    crate::datadir::data_dir().join("templates")
}

// ---------------------------------------------------------------------------
// Slug
// ---------------------------------------------------------------------------

/// Slug an toàn từ tên người dùng: bỏ dấu, chữ thường, `[a-z0-9-]`, gộp `-`,
/// tối đa 64 ký tự; rỗng → `"template"`. Kết quả KHÔNG thể chứa `/`, `\`,
/// `..` nên nối vào `templates_dir()` luôn an toàn.
///
/// `Đ`/`đ`: chữ D gạch là chữ cái riêng (U+0110/U+0111), KHÔNG tách được bằng
/// NFD như các nguyên âm có dấu — nên phải đổi tay `Đ→D`, `đ→d` (bảng ở
/// [`naming::remove_diacritics`]), nếu không "Kênh Radio Đêm" ra
/// `kenh-radio-em`. Đầu vào đưa về NFC trước: dạng NFD (tách dấu) của cùng
/// tên cũng phải ra cùng slug.
pub fn sanitize_slug(input: &str) -> String {
    let mut s: String = naming::remove_diacritics(&input.nfc().collect::<String>())
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect();
    while s.contains("--") {
        s = s.replace("--", "-");
    }
    let mut s = s.trim_matches('-').to_string();
    if s.chars().count() > MAX_SLUG_LEN {
        s = s.chars().take(MAX_SLUG_LEN).collect();
        s = s.trim_matches('-').to_string();
    }
    if s.is_empty() {
        "template".to_string()
    } else {
        s
    }
}

/// Kiểm tra slug lấy từ URL: phải đã ở đúng dạng chuẩn. Từ chối (thay vì
/// chuẩn hoá im lặng) để một đường dẫn lạ không tự ý trỏ sang template khác.
pub fn validate_slug(slug: &str) -> Result<(), String> {
    let ok = !slug.is_empty()
        && slug.chars().count() <= MAX_SLUG_LEN
        && slug.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !slug.starts_with('-')
        && !slug.ends_with('-');
    if ok {
        Ok(())
    } else {
        Err("Slug template không hợp lệ (chỉ chữ thường, số và dấu \"-\", tối đa 64 ký tự).".to_string())
    }
}

/// Thư mục của một slug đã kiểm tra — luôn nằm trong `templates_dir()`.
pub fn template_dir(slug: &str) -> Result<PathBuf, String> {
    validate_slug(slug)?;
    Ok(templates_dir().join(slug))
}

// ---------------------------------------------------------------------------
// Cấu trúc file
// ---------------------------------------------------------------------------

/// Nội dung template.json (cũng là dạng "Xuất JSON" / "Nhập JSON").
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemplateFile {
    pub version: u32,
    pub name: String,
    pub options: JobOptions,
    /// Tên gốc của font upload (id trong `FontChoice::Upload`); None = không có.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_name: Option<String>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

/// Dòng trong `GET /api/templates`.
#[derive(Debug, Clone, Serialize)]
pub struct TemplateSummary {
    pub slug: String,
    pub name: String,
    pub version: u32,
    pub created_at: String,
    pub updated_at: String,
    pub has_logo: bool,
    pub has_font: bool,
}

/// `GET /api/templates/{slug}` và kết quả PUT.
#[derive(Debug, Clone, Serialize)]
pub struct TemplateDetail {
    #[serde(flatten)]
    pub summary: TemplateSummary,
    pub font_name: Option<String>,
    pub options: JobOptions,
}

/// Payload của `PUT /api/templates/{slug}` (field multipart `template`):
/// chấp nhận cả file đã xuất (`version`, `name`, `options`, …) l dạng gọn
/// `{ "name", "options" }`. `slug` (tuỳ chọn) = slug mong muốn — server vẫn
/// làm sạch; route cũng nhận slug từ đường dẫn.
#[derive(Debug, Clone, Deserialize)]
pub struct TemplatePayload {
    #[serde(default = "default_version")]
    pub version: u32,
    pub name: String,
    pub options: JobOptions,
    #[serde(default)]
    pub slug: Option<String>,
}

fn default_version() -> u32 {
    TEMPLATE_VERSION
}

/// Tất cả `FontChoice::Upload { id }` trong options (chữ, watermark, phụ đề).
pub fn upload_font_ids(options: &JobOptions) -> Vec<String> {
    let mut ids = Vec::new();
    for fc in [&options.text.font, &options.watermark.font, &options.subtitle.font] {
        if let FontChoice::Upload { id } = fc {
            ids.push(id.clone());
        }
    }
    ids
}

/// Đưa options về dạng lưu chuẩn: gộp audio flat → lồng; bỏ dữ liệu
/// theo-từng-file (trim, điểm cắt tay) và "Tên sản phẩm"; mẫu rỗng → None.
pub fn normalize_options(options: &mut JobOptions) {
    options.audio = Some(options.audio());
    options.audio_trim.clear();
    options.split.cuts.clear();
    options.output_name = None;
    options.naming_date = None;
    if naming::is_default_pattern(options.output_pattern.as_deref()) {
        options.output_pattern = None;
    }
}

/// Kiểm tra options của template (cùng khoảng giá trị như tạo job; preset
/// phải tồn tại, không trùng). Thuần — không IO.
pub fn validate_options(options: &JobOptions, registry: &Registry) -> Result<(), String> {
    let audio = options.audio();
    if !(0.0..=200.0).contains(&audio.volume) {
        return Err("Âm lượng phải từ 0 đến 200%.".into());
    }
    if !(0.0..=5.0).contains(&audio.fade_out) {
        return Err("Fade-out phải từ 0 đến 5 giây.".into());
    }
    if !(0.0..=1.0).contains(&options.xfade_duration) {
        return Err("Thời lượng chuyển cảnh phải từ 0 đến 1 giây.".into());
    }
    crate::ffmpeg::validate_xfade_transition(&options.xfade_transition)?;
    // Bảo mật: màu phải là hex #RRGGBB (chặn chèn filtergraph khi render
    // template — màu nằm yên trong template.json và kích hoạt mỗi lần render).
    options.validate_colors()?;
    if !(0.0..=2.0).contains(&options.loop_crossfade_sec) {
        return Err("Crossfade điểm nối phải từ 0 đến 2 giây.".into());
    }
    options.mix.validate()?;
    if let Some(p) = options.output_pattern.as_deref() {
        naming::validate_name_pattern(p)?;
    }
    if !matches!(options.split.mode.as_str(), "cut" | "split") {
        return Err("Chế độ khi audio vượt giới hạn chỉ nhận \"cut\" hoặc \"split\".".into());
    }
    if options.presets.is_empty() {
        return Err("Template cần ít nhất 1 preset.".into());
    }
    if options.presets.len() > 8 {
        return Err("Tối đa 8 preset mỗi template.".into());
    }
    let mut seen = std::collections::HashSet::new();
    for choice in &options.presets {
        let t = registry
            .resolve_with_limit(&choice.id, choice.custom_width, choice.custom_height, choice.max_duration_sec)?;
        if !seen.insert(t.preset_id.clone()) {
            return Err(format!("Preset \"{}\" được chọn 2 lần.", t.preset_id));
        }
    }
    // Mẫu đặt tên + tên trống phải dựng được kế hoạch (thẻ lạ đã bắt ở trên;
    // ở đây chỉ chốt không panic với dữ liệu trong file).
    OutputNamePlan::new(options.output_pattern.as_deref(), "", false, "1970-01-01")?;
    Ok(())
}

/// Tên template: trim, 1–80 ký tự.
pub fn validate_name(name: &str) -> Result<String, String> {
    let n = name.trim();
    if n.is_empty() {
        return Err("Tên template không được để trống.".into());
    }
    if n.chars().count() > MAX_NAME_LEN {
        return Err(format!("Tên template dài tối đa {MAX_NAME_LEN} ký tự."));
    }
    Ok(n.to_string())
}

impl TemplateFile {
    /// Đọc template.json từ chuỗi JSON + kiểm tra: `version` phải là phiên bản
    /// hỗ trợ (kiểm TRƯỚC khi parse options để báo đúng lỗi), tên hợp lệ,
    /// options hợp lệ. Mọi lỗi đều là `Err(message)` — caller bỏ qua + báo.
    pub fn from_json(text: &str, registry: &Registry) -> Result<Self, String> {
        let v: serde_json::Value = serde_json::from_str(text).map_err(|e| format!("JSON không hợp lệ: {e}"))?;
        let version = v
            .get("version")
            .and_then(|x| x.as_u64())
            .ok_or_else(|| "Thiếu \"version\".".to_string())?;
        if version != TEMPLATE_VERSION as u64 {
            return Err(format!("phiên bản {version} không hỗ trợ (ứng dụng hỗ trợ phiên bản {TEMPLATE_VERSION})"));
        }
        let mut file: TemplateFile =
            serde_json::from_value(v).map_err(|e| format!("trường thiếu hoặc sai kiểu: {e}"))?;
        file.name = validate_name(&file.name)?;
        normalize_options(&mut file.options);
        validate_options(&file.options, registry)?;
        Ok(file)
    }

    /// Tóm tắt cho danh sách (kiểm tra file logo/font trên đĩa).
    pub fn summary(&self, slug: &str, dir: &std::path::Path) -> TemplateSummary {
        TemplateSummary {
            slug: slug.to_string(),
            name: self.name.clone(),
            version: self.version,
            created_at: self.created_at.clone(),
            updated_at: self.updated_at.clone(),
            has_logo: dir.join(LOGO_FILE).is_file(),
            has_font: dir.join(FONT_FILE).is_file(),
        }
    }

    pub fn detail(&self, slug: &str, dir: &std::path::Path) -> TemplateDetail {
        TemplateDetail {
            summary: self.summary(slug, dir),
            font_name: self.font_name.clone(),
            options: self.options.clone(),
        }
    }
}

/// Liệt kê mọi template hợp lệ trong `templates/`; file/thư mục lạ hoặc
/// dữ liệu sai bị bỏ qua và báo trong `warnings`.
pub fn list_all(registry: &Registry) -> (Vec<TemplateSummary>, Vec<String>) {
    list_all_in(&templates_dir(), registry)
}

/// Như [`list_all`] nhưng đọc từ thư mục cho trước — phần đọc thuần, tách ra
/// để unit test không phụ thuộc thư mục dữ liệu của máy.
pub fn list_all_in(templates: &Path, registry: &Registry) -> (Vec<TemplateSummary>, Vec<String>) {
    let mut items: Vec<TemplateSummary> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let Ok(rd) = std::fs::read_dir(templates) else {
        return (items, warnings);
    };
    for entry in rd.flatten() {
        let slug = entry.file_name().to_string_lossy().into_owned();
        let dir = entry.path();
        if !dir.is_dir() || validate_slug(&slug).is_err() {
            warnings.push(format!("Bỏ qua mục lạ \"{slug}\" trong thư mục template."));
            continue;
        }
        let text = match std::fs::read_to_string(dir.join(TEMPLATE_JSON)) {
            Ok(t) => t,
            Err(_) => {
                warnings.push(format!("Template \"{slug}\" không có {TEMPLATE_JSON} — đã bỏ qua."));
                continue;
            }
        };
        match TemplateFile::from_json(&text, registry) {
            Ok(f) => items.push(f.summary(&slug, &dir)),
            Err(e) => warnings.push(format!("Template \"{slug}\" không hợp lệ — đã bỏ qua: {e}")),
        }
    }
    items.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.slug.cmp(&b.slug)));
    (items, warnings)
}

/// Logo cần dùng cho watermark logo của template (`WmKind::Logo` + bật).
pub fn wants_logo(options: &JobOptions) -> bool {
    options.watermark.enabled && options.watermark.kind == WmKind::Logo
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry() -> Registry {
        Registry::load(None)
    }

    fn opts_json(extra: &str) -> String {
        format!(r#"{{"presets":[{{"id":"tiktok_9x16"}}]{extra}}}"#)
    }

    #[test]
    fn slug_an_toan_va_khong_the_traversal() {
        assert_eq!(sanitize_slug("Kênh TikTok Shop"), "kenh-tiktok-shop");
        assert_eq!(sanitize_slug("Đại lý @ #1!"), "dai-ly-1");
        assert_eq!(sanitize_slug("../../etc/passwd"), "etc-passwd");
        assert_eq!(sanitize_slug(".."), "template");
        assert_eq!(sanitize_slug(""), "template");
        assert_eq!(sanitize_slug("---"), "template");
        let long = sanitize_slug(&"a".repeat(100));
        assert_eq!(long.chars().count(), MAX_SLUG_LEN);
        // Kết quả luôn chỉ chứa ký tự an toàn → không thể chứa / \ hay ..
        for s in ["..", "../x", "a/b", "a\\b", ".", "", "a b", "Ẩm thực Việt", "..%2F..%2Fx"] {
            let s = sanitize_slug(s);
            assert!(s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'), "{s}");
            assert!(!s.contains(".."));
        }
        assert_eq!(sanitize_slug("a/b"), "a-b");
        assert_eq!(sanitize_slug("a\\b"), "a-b");
        assert_eq!(sanitize_slug("..%2F..%2Fx"), "2f-2fx");
    }

    #[test]
    fn slug_doi_d_gach_thanh_d() {
        // Đ/đ không tách được bằng NFD → phải ra D/d, không thành "-"
        // ("kenh-radio-em") và không bị nuốt mất chữ đầu ("ai-phat-thanh").
        assert_eq!(sanitize_slug("Kênh Radio Đêm"), "kenh-radio-dem");
        assert_eq!(sanitize_slug("Đài Phát Thanh"), "dai-phat-thanh");
        // Cùng tên ở dạng NFD (tách dấu) ra đúng một slug.
        let nfd: String = "Kênh Radio Đêm".nfd().collect();
        assert_eq!(sanitize_slug(&nfd), "kenh-radio-dem");
        let nfd: String = "Đài Phát Thanh".nfd().collect();
        assert_eq!(sanitize_slug(&nfd), "dai-phat-thanh");
        assert_eq!(sanitize_slug("đ"), "d");
        assert_eq!(sanitize_slug("Đ"), "d");
    }

    #[test]
    fn slug_cu_van_doc_duoc_khong_doi_ten_thu_muc() {
        // Template lưu TRƯỚC khi sửa Đ/đ nằm ở thư mục "kenh-radio-em" (chữ Đ
        // đã thành "-"). Slug cũ vẫn hợp lệ → vẫn liệt kê/đọc được; app KHÔNG
        // tự đổi tên thư mục. Lưu lại tên đó giờ ra slug khác → hai template
        // song song, không ghi đè.
        let r = registry();
        let root = std::env::temp_dir().join(format!("rvm_slug_cu_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let old = root.join("kenh-radio-em");
        std::fs::create_dir_all(&old).expect("tạo thư mục tạm");
        let text = format!(
            r#"{{"version":1,"name":"Kênh Radio Đêm","options":{},"created_at":"2026-12-01T00:00:00+07:00","updated_at":"2026-12-01T00:00:00+07:00"}}"#,
            opts_json("")
        );
        std::fs::write(old.join(TEMPLATE_JSON), &text).expect("ghi template.json");
        let (items, warnings) = list_all_in(&root, &r);
        let con_lai: Vec<String> = std::fs::read_dir(&root)
            .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
            .unwrap_or_default();
        let _ = std::fs::remove_dir_all(&root);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(items.len(), 1, "{items:?}");
        assert_eq!(items[0].slug, "kenh-radio-em");
        assert_eq!(items[0].name, "Kênh Radio Đêm");
        // Sau khi liệt kê, thư mục giữ nguyên tên cũ và vẫn còn template.json.
        assert_eq!(con_lai, vec!["kenh-radio-em".to_string()]);
        // Slug cũ vẫn qua được kiểm tra của route GET/PUT/DELETE.
        assert!(validate_slug("kenh-radio-em").is_ok());
        assert!(validate_slug("ai-phat-thanh").is_ok());
        assert_eq!(template_dir("kenh-radio-em").ok(), Some(templates_dir().join("kenh-radio-em")));
        assert_eq!(sanitize_slug("kenh-radio-em"), "kenh-radio-em", "slug cũ giữ nguyên khi gửi lại lên server");
        assert_ne!(sanitize_slug("Kênh Radio Đêm"), "kenh-radio-em");
    }

    #[test]
    fn validate_slug_tu_choi_dang_la() {
        assert!(validate_slug("kenh-1").is_ok());
        let too_long = "a".repeat(MAX_SLUG_LEN + 1);
        for bad in ["", "..", "a/b", "a\\b", "A", "a b", "-a", "a-", "./x", too_long.as_str()] {
            assert!(validate_slug(bad).is_err(), "phải từ chối '{bad}'");
        }
        assert!(template_dir("../x").is_err());
        let dir = template_dir("kenh-1").expect("hợp lệ");
        assert_eq!(dir, templates_dir().join("kenh-1"));
        assert!(dir.starts_with(templates_dir()));
    }

    #[test]
    fn template_file_hop_le_va_round_trip() {
        let r = registry();
        let text = format!(
            r#"{{"version":1,"name":"Kênh TikTok","options":{},"created_at":"2026-12-01T00:00:00+07:00","updated_at":"2026-12-01T00:00:00+07:00"}}"#,
            opts_json(r#","volume":120,"mix":{"bgm_volume":30,"ducking":true},"output_pattern":"{ten}_{ngay}","watermark":{"enabled":true,"kind":"logo"}"#)
        );
        let f = TemplateFile::from_json(&text, &r).unwrap_or_else(|e| panic!("{text}\n{e}"));
        assert_eq!(f.name, "Kênh TikTok");
        assert_eq!(f.options.audio().volume, 120.0);
        assert_eq!(f.options.mix.bgm_volume, 30.0);
        assert!(wants_logo(&f.options));
        let out = serde_json::to_string(&f).expect("serialize");
        let again = TemplateFile::from_json(&out, &r).expect("round-trip");
        assert_eq!(again.options.audio().volume, 120.0);
        assert_eq!(again.options.output_pattern.as_deref(), Some("{ten}_{ngay}"));
    }

    #[test]
    fn version_khac_va_du_lieu_sai_bi_tu_choi() {
        let r = registry();
        let bad_version = format!(r#"{{"version":2,"name":"X","options":{},"created_at":"","updated_at":""}}"#, opts_json(""));
        let err = TemplateFile::from_json(&bad_version, &r).unwrap_err();
        assert!(err.contains("phiên bản 2"), "{err}");
        let no_version = format!(r#"{{"name":"X","options":{}}}"#, opts_json(""));
        assert!(TemplateFile::from_json(&no_version, &r).unwrap_err().contains("version"));
        // Thiếu presets / preset lạ / trùng.
        assert!(TemplateFile::from_json(r#"{"version":1,"name":"X","options":{}}"#, &r).is_err());
        let unknown = r#"{"version":1,"name":"X","options":{"presets":[{"id":"khong_co"}]}}"#.to_string();
        assert!(TemplateFile::from_json(&unknown, &r).is_err());
        let dup = r#"{"version":1,"name":"X","options":{"presets":[{"id":"tiktok_9x16"},{"id":"tiktok_9x16"}]}}"#.to_string();
        assert!(TemplateFile::from_json(&dup, &r).is_err());
        // JSON hỏng, tên rỗng, mẫu có thẻ lạ, loudnorm ngoài khoảng.
        assert!(TemplateFile::from_json("{", &r).is_err());
        let empty_name = format!(r#"{{"version":1,"name":"  ","options":{}}}"#, opts_json(""));
        assert!(TemplateFile::from_json(&empty_name, &r).is_err());
        let bad_pat = format!(r#"{{"version":1,"name":"X","options":{}}}"#, opts_json(r#","output_pattern":"{ten}/{khac}""#));
        assert!(TemplateFile::from_json(&bad_pat, &r).is_err());
        let bad_ln = format!(r#"{{"version":1,"name":"X","options":{}}}"#, opts_json(r#","mix":{"loudnorm":true,"loudnorm_i":-99}}"#));
        assert!(TemplateFile::from_json(&bad_ln, &r).is_err());
    }

    #[test]
    fn normalize_bo_du_lieu_theo_file_va_gop_audio() {
        let r = registry();
        let mut o: JobOptions = serde_json::from_str(
            r#"{"presets":[{"id":"tiktok_9x16"}],"volume":80,"output_name":"Ten","output_pattern":"{ten}","audio_trim":[{"index":0,"start":1,"end":5}],"split":{"cuts":{"tiktok_9x16":[30]}}}"#,
        )
        .expect("options");
        normalize_options(&mut o);
        assert_eq!(o.audio.as_ref().map(|a| a.volume), Some(80.0), "flat → lồng");
        assert!(o.audio_trim.is_empty());
        assert!(o.split.cuts.is_empty());
        assert!(o.output_name.is_none());
        assert!(o.output_pattern.is_none(), "mẫu {{ten}} = mặc định → bỏ");
        let v = serde_json::to_value(&o).expect("serialize");
        assert!(v.get("output_name").is_none());
        assert!(v.get("audio_trim").is_none());
        assert!(v["split"].get("cuts").is_none());
        assert!(validate_options(&o, &r).is_ok());
    }

    #[test]
    fn upload_font_ids_liet_ke_dung() {
        let o: JobOptions = serde_json::from_str(
            r#"{"presets":[{"id":"tiktok_9x16"}],"text":{"font":{"kind":"upload","id":"A.ttf"}},"subtitle":{"font":{"kind":"upload","id":"B.ttf"}}}"#,
        )
        .expect("options");
        let mut ids = upload_font_ids(&o);
        ids.sort();
        assert_eq!(ids, vec!["A.ttf".to_string(), "B.ttf".to_string()]);
        let o2: JobOptions = serde_json::from_str(&opts_json("")).expect("options");
        assert!(upload_font_ids(&o2).is_empty());
    }
}
