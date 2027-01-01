//! Kiểm tra dự án: `Project::validate` + `Project::to_job_request`, đọc
//! `project.json` (`parse_project`), báo trường lạ và kiểm tra đường dẫn
//! đầu vào (nguyên văn từ `project.rs`).


use std::path::{Component, Path, PathBuf};

use serde_json::Value;

use crate::jobs::{JobOptions, JobRequest, Uploads};

use super::{INPUT_ROLES, InputFile, PROJECT_FILE, PROJECT_VERSION, Project, ProjectIssues, TOP_KEYS};

impl Project {
    /// Kiểm tra file đầu vào: đường dẫn an toàn (không trỏ ra ngoài thư mục
    /// dự án) và có tồn tại; audio bắt buộc có ít nhất 1 file. Không kiểm tra
    /// nội dung file — việc đó do pipeline làm bằng ffprobe khi tạo job.
    pub fn validate(&self, root: &Path) -> ProjectIssues {
        let mut issues = ProjectIssues::default();
        for (i, f) in self.inputs.videos.iter().enumerate() {
            check_input("video", Some(i + 1), f, root, &mut issues);
        }
        for (i, f) in self.inputs.audios.iter().enumerate() {
            check_input("audio", Some(i + 1), f, root, &mut issues);
        }
        if let Some(f) = &self.inputs.bgm {
            check_input("nhạc nền", None, f, root, &mut issues);
        }
        if let Some(f) = &self.inputs.subtitle {
            check_input("phụ đề", None, f, root, &mut issues);
        }
        if let Some(f) = &self.inputs.logo {
            check_input("logo", None, f, root, &mut issues);
        }
        if let Some(f) = &self.inputs.font {
            check_input("font", None, f, root, &mut issues);
        }
        if let Some(f) = &self.inputs.part_title_image {
            check_input("ảnh thẻ dùng chung", None, f, root, &mut issues);
        }
        for (key, f) in &self.inputs.part_images {
            let index = key.strip_prefix("part_image_").and_then(|s| s.parse::<usize>().ok());
            match index {
                Some(i) if i > 0 && *key == format!("part_image_{i}") => {
                    check_input("ảnh thẻ phần", Some(i), f, root, &mut issues);
                }
                _ => issues.errors.push(format!("Khoá ảnh thẻ không hợp lệ: {key} (cần part_image_1, part_image_2…).")),
            }
        }
        if self.inputs.audios.is_empty() {
            issues
                .errors
                .push("Dự án không có file audio nào — cần ít nhất 1 file trong \"inputs.audios\".".to_string());
        }
        issues
    }

    /// Dựng đầu vào cho pipeline: đúng cấu trúc mà `POST /api/jobs` dựng từ
    /// multipart. `root` = thư mục chứa project.json (đường dẫn tương đối được
    /// giải theo `root`, kết quả luôn là đường dẫn tuyệt đối theo `root`).
    /// Thuần — không đọc file; file thiếu do [`Project::validate`] báo trước.
    pub fn to_job_request(&self, root: &Path) -> JobRequest {
        let abs = |f: &InputFile| -> PathBuf {
            resolve_path(root, &f.path)
                .map(|(p, _)| p)
                .unwrap_or_else(|_| root.join(&f.path))
        };
        let list_paths = |list: &[InputFile]| -> Vec<PathBuf> { list.iter().map(&abs).collect() };
        let list_names =
            |list: &[InputFile]| -> Vec<String> { list.iter().map(|f| f.display_name().to_string()).collect() };
        let single = |f: &Option<InputFile>| f.as_ref().map(&abs);
        // Font upload: id = tên hiển thị của file font (UI cũng dùng tên file gốc làm id).
        let fonts = self.inputs.font.iter().map(|f| (f.display_name().to_string(), abs(f))).collect();
        JobRequest {
            options: self.options.clone(),
            uploads: Uploads {
                subtitle: single(&self.inputs.subtitle),
                logo: single(&self.inputs.logo),
                fonts,
                bgm: single(&self.inputs.bgm),
                part_title_image: single(&self.inputs.part_title_image),
                part_images: self
                    .inputs
                    .part_images
                    .iter()
                    .filter_map(|(k, f)| {
                        k.strip_prefix("part_image_")?.parse::<usize>().ok().map(|i| (i, abs(f)))
                    })
                    .collect(),
            },
            video_paths: list_paths(&self.inputs.videos),
            video_names: list_names(&self.inputs.videos),
            audio_paths: list_paths(&self.inputs.audios),
            audio_names: list_names(&self.inputs.audios),
        }
    }
}

/// Đọc project.json từ chuỗi JSON. Lỗi (JSON hỏng, sai cấu trúc, phiên bản
/// không hỗ trợ) → `Err`; trường lạ bị bỏ qua và báo trong danh sách cảnh báo
/// kèm theo. Thiếu `version` → coi là phiên bản 1.
pub fn parse_project(text: &str) -> Result<(Project, Vec<String>), String> {
    let mut root: Value =
        serde_json::from_str(text).map_err(|e| format!("{PROJECT_FILE} không phải JSON hợp lệ: {e}"))?;
    let obj = root
        .as_object_mut()
        .ok_or_else(|| format!("{PROJECT_FILE} phải là một object JSON {{ ... }}."))?;

    // Version kiểm tra TRƯỚC khi deserialize: file phiên bản mới hơn có thể
    // đổi cả tên field — báo đúng nguyên nhân thay vì lỗi cấu trúc mơ hồ.
    match obj.get("version").and_then(Value::as_u64) {
        Some(v) if v == u64::from(PROJECT_VERSION) => {}
        Some(v) => {
            return Err(format!(
                "Phiên bản dự án {v} không được hỗ trợ — Radio Video Studio bản này đọc dự án phiên bản \
                 {PROJECT_VERSION}. Hãy cập nhật app, hoặc hạ \"version\" về {PROJECT_VERSION} nếu file \
                 thật sự dùng định dạng cũ."
            ));
        }
        None => {
            if obj.contains_key("version") {
                return Err(format!(
                    "{PROJECT_FILE}: trường \"version\" phải là số nguyên (bản này đọc phiên bản {PROJECT_VERSION})."
                ));
            }
            obj.insert("version".into(), Value::from(PROJECT_VERSION));
        }
    }

    let mut warnings: Vec<String> = Vec::new();
    for key in obj.keys() {
        if !TOP_KEYS.contains(&key.as_str()) {
            warnings.push(format!("Trường lạ \"{key}\" ở gốc {PROJECT_FILE} bị bỏ qua."));
        }
    }
    if let Some(fields) = obj.get("inputs").and_then(Value::as_object) {
        for (key, val) in fields {
            // part_images là bảng theo số phần, không phải một InputFile đơn.
            if key == "part_images" {
                if let Some(images) = val.as_object() {
                    for (part, image) in images {
                        if let Some(map) = image.as_object() {
                            for field in map.keys().filter(|k| *k != "path" && *k != "label") {
                                warnings.push(format!("Trường lạ \"inputs.part_images.{part}.{field}\" bị bỏ qua."));
                            }
                        }
                    }
                }
                continue;
            }
            if !INPUT_ROLES.contains(&key.as_str()) {
                warnings.push(format!("Trường lạ \"inputs.{key}\" bị bỏ qua."));
            }
            // Mỗi vai trò hoặc là MỘT object `{path,label}` (bgm, subtitle,
            // logo, font) hoặc là mảng các object đó (videos, audios).
            let entries: Vec<&Value> = match val.as_array() {
                Some(a) => a.iter().collect(),
                None => vec![val],
            };
            for (i, entry) in entries.iter().enumerate() {
                let Some(map) = entry.as_object() else { continue };
                for k in map.keys().filter(|k| k.as_str() != "path" && k.as_str() != "label") {
                    if val.is_array() {
                        warnings.push(format!("Trường lạ \"inputs.{key}[{i}].{k}\" bị bỏ qua."));
                    } else {
                        warnings.push(format!("Trường lạ \"inputs.{key}.{k}\" bị bỏ qua."));
                    }
                }
            }
        }
    }

    // `options`: nhận như job nhận (trường lạ bị serde bỏ qua) rồi đối chiếu
    // bản serialize-lại với bản nhận để liệt kê trường lạ. Khối thiếu field
    // (vd. thiếu `presets`) được đổ đủ giá trị mặc định trước — lỗi "thiếu
    // preset" do bước kiểm tra tuỳ chọn báo, không phải lỗi cấu trúc.
    if let Some(v) = obj.get("options") {
        let Some(fields) = v.as_object() else {
            return Err(format!("{PROJECT_FILE}: \"options\" phải là một object JSON {{ ... }}."));
        };
        let mut merged = serde_json::to_value(JobOptions::default())
            .ok()
            .and_then(|d| d.as_object().cloned())
            .unwrap_or_default();
        for (k, val) in fields {
            merged.insert(k.clone(), val.clone());
        }
        let parsed: JobOptions = serde_json::from_value(Value::Object(merged.clone()))
            .map_err(|e| format!("Tuỳ chọn \"options\" không hợp lệ: {e}"))?;
        warnings.extend(unknown_options_fields(v, &parsed));
        obj.insert("options".into(), Value::Object(merged));
    }

    let mut project: Project =
        serde_json::from_value(root).map_err(|e| format!("{PROJECT_FILE} sai cấu trúc: {e}"))?;
    if project.version != PROJECT_VERSION {
        return Err(format!(
            "Phiên bản dự án {} không được hỗ trợ — Radio Video Studio bản này đọc dự án phiên bản {PROJECT_VERSION}.",
            project.version
        ));
    }
    project.normalize();
    Ok((project, warnings))
}

/// Field nhận được từ JSON nhưng KHÔNG xuất hiện ở bản serialize lại dù vẫn
/// hợp lệ: alias flat (gộp vào `audio`), field tuỳ chọn rỗng
/// (`skip_serializing_if`) và field nội bộ (`naming_date`, `naming_stt` —
/// không nhận từ JSON). Thêm field `skip_serializing*` mới vào `JobOptions`
/// → bổ sung vào đây (unit test `khong_canh_bao_truong_hop_le` giữ danh sách
/// này đúng).
const KNOWN_NOT_SERIALIZED: [&str; 9] = [
    "options.volume",
    "options.fade_out",
    "options.fast_mode",
    "options.quality",
    "options.output_name",
    "options.audio_trim",
    "options.split.cuts",
    "options.output_pattern",
    "options.merge_names",
];

/// Trường lạ trong khối `options` (kể cả trong struct lồng và phần tử mảng):
/// so khóa của JSON nhận được với bản serialize của struct vừa deserialize.
pub(super) fn unknown_options_fields(input: &Value, parsed: &JobOptions) -> Vec<String> {
    let Ok(known) = serde_json::to_value(parsed) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    diff_unknown(&known, input, "options", &mut out);
    out
}

fn diff_unknown(known: &Value, actual: &Value, path: &str, out: &mut Vec<String>) {
    match (known, actual) {
        (Value::Object(k), Value::Object(a)) => {
            for (key, val) in a {
                let sub = format!("{path}.{key}");
                match k.get(key) {
                    Some(kv) => diff_unknown(kv, val, &sub, out),
                    None if KNOWN_NOT_SERIALIZED.contains(&sub.as_str()) => {}
                    None => out.push(format!("Trường lạ \"{sub}\" bị bỏ qua.")),
                }
            }
        }
        // Mảng: phần tử thứ i đối chiếu với phần tử thứ i của bản serialize.
        (Value::Array(k), Value::Array(a)) => {
            for (i, (kv, av)) in k.iter().zip(a).enumerate() {
                diff_unknown(kv, av, &format!("{path}[{i}]"), out);
            }
        }
        _ => {}
    }
}

/// Chuẩn hoá một đường dẫn TƯƠNG ĐỐI theo từng thành phần (`.` bỏ qua, `..`
/// đi lên một mức). `..` vượt lên trên thư mục gốc → None (path traversal).
pub(crate) fn inside_path(raw: &str) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for c in Path::new(raw).components() {
        match c {
            Component::Normal(seg) => out.push(seg),
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    return None;
                }
            }
            // Tiền tố ổ đĩa / gốc thư mục tương đối ("C:..", "\x") — không hợp lệ.
            Component::Prefix(_) | Component::RootDir => return None,
        }
    }
    Some(out)
}

/// Giải một đường dẫn khai trong project.json. Tương đối → tính từ `root`
/// (xem [`inside_path`]); tuyệt đối → giữ nguyên (caller báo cảnh báo).
/// Trả về (đường dẫn, có phải tuyệt đối không).
fn resolve_path(root: &Path, raw: &str) -> Result<(PathBuf, bool), String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("có đường dẫn rỗng".to_string());
    }
    if raw.contains('\0') {
        return Err("chứa ký tự không hợp lệ".to_string());
    }
    let p = Path::new(raw);
    if p.is_absolute() {
        return Ok((p.to_path_buf(), true));
    }
    inside_path(raw)
        .map(|rel| (root.join(rel), false))
        .ok_or_else(|| "trỏ ra ngoài thư mục dự án (path traversal, không được phép)".to_string())
}

/// File (đã giải theo đường dẫn) có thật sự nằm trong thư mục dự án không —
/// chặn symlink trỏ ra ngoài. Không canonicalize được (file chưa tồn tại) →
/// để phép kiểm tra "tồn tại" báo lỗi.
pub(crate) fn escapes_root(root: &Path, file: &Path) -> bool {
    match (root.canonicalize(), file.canonicalize()) {
        (Ok(r), Ok(f)) => !f.starts_with(r),
        _ => false,
    }
}

/// Kiểm tra một mục input: đường dẫn giải được, không trốn khỏi thư mục dự
/// án, và có tồn tại. Đẩy lỗi/cảnh báo vào `issues`.
fn check_input(role: &str, index: Option<usize>, f: &InputFile, root: &Path, issues: &mut ProjectIssues) {
    let what = match index {
        Some(i) => format!("File {role} thứ {i}"),
        None => format!("File {role}"),
    };
    match resolve_path(root, &f.path) {
        Err(e) => issues.errors.push(format!("{what}: \"{}\" {e}.", f.path)),
        Ok((p, absolute)) => {
            if absolute {
                issues.warnings.push(format!(
                    "{what} dùng đường dẫn tuyệt đối (\"{}\") — dự án chỉ mở được trên máy có file ở đúng đường dẫn này.",
                    f.path
                ));
            }
            // Đường dẫn tuyệt đối được phép (kể cả ngoài thư mục dự án) — chỉ
            // đường dẫn TƯƠNG ĐỐI mới phải nằm gọn trong thư mục dự án.
            if !absolute && escapes_root(root, &p) {
                issues
                    .errors
                    .push(format!("{what}: \"{}\" trỏ ra ngoài thư mục dự án (path traversal).", f.path));
            } else if !p.is_file() {
                issues.errors.push(format!(
                    "{what}: \"{}\" không tồn tại (đường dẫn tính từ thư mục chứa {PROJECT_FILE}).",
                    f.path
                ));
            }
        }
    }
}
