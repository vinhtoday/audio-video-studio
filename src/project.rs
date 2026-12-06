//! Dự án (`project.json`): gói MỘT lần xuất — danh sách file đầu vào + toàn bộ
//! tuỳ chọn — thành một file JSON nhỏ đứng cạnh thư mục `media/`, để lưu lại
//! trên server và để chạy headless bằng CLI (`radio-video-merger render`).
//!
//! Quy ước đường dẫn: mọi `path` trong `inputs` là đường dẫn TƯƠNG ĐỐI so với
//! thư mục chứa `project.json` (đường dẫn tuyệt đối vẫn nhận nhưng có cảnh
//! báo). Đường dẫn trỏ ra ngoài thư mục dự án (`..`, symlink) bị từ chối.
//!
//! `options` dùng đúng [`JobOptions`] của job (không có struct thứ hai) nên
//! UI, `POST /api/projects/{slug}/render` và CLI đi chung một đường vào
//! pipeline: [`Project::to_job_request`] dựng ra [`JobRequest`] — đầu vào mà
//! `POST /api/jobs` vẫn dựng từ multipart.
//!
//! Phần dưới file là kho dự án trên đĩa (`<data>/projects/<slug>/`): mọi hàm
//! nhận `root` làm tham số để test được; lỗi đĩa/JSON đều trả `Err(String)`,
//! không bao giờ panic.

use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::jobs::{JobOptions, JobRequest, Uploads};

/// Phiên bản schema mà bản này đọc/ghi.
pub const PROJECT_VERSION: u32 = 1;
/// Tên file mô tả dự án trong thư mục dự án.
pub const PROJECT_FILE: &str = "project.json";
/// Thư mục chứa bản chép các file đầu vào, cạnh `project.json`.
pub const MEDIA_DIR: &str = "media";
/// Thư mục output mặc định khi project.json không khai `outputs`.
pub const DEFAULT_OUTPUTS: &str = "out";

// ---------------------------------------------------------------------------
// Schema
// ---------------------------------------------------------------------------

/// Một file đầu vào của dự án. `label` = tên hiển thị (tên file gốc lúc
/// upload); thiếu thì lấy tên file của `path`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputFile {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

impl InputFile {
    /// Tên hiển thị: `label`, không thì tên file của `path` (cuối cùng mới
    /// dùng nguyên `path` khi nó không có tên file, vd. "/").
    pub fn display_name(&self) -> &str {
        if let Some(l) = self.label.as_deref().filter(|l| !l.trim().is_empty()) {
            return l;
        }
        Path::new(&self.path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&self.path)
    }
}

/// Hàm dựng chỉ dùng trong test.
#[cfg(test)]
impl InputFile {
    pub fn new(path: impl Into<String>) -> Self {
        Self { path: path.into(), label: None }
    }
}

/// Các file đầu vào, phân theo vai trò (đúng các field multipart của `POST /api/jobs`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectInputs {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub videos: Vec<InputFile>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub audios: Vec<InputFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bgm: Option<InputFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<InputFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo: Option<InputFile>,
    /// Font upload (1 file); `options.text.font` (và watermark/phụ đề) chọn
    /// bằng `{"kind":"upload","id":<tên hiển thị của font>}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<InputFile>,
}

/// Nội dung `project.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub version: u32,
    #[serde(default)]
    pub name: String,
    /// Thời điểm tạo / sửa gần nhất, UTC `YYYY-MM-DDTHH:MM:SSZ`.
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub inputs: ProjectInputs,
    /// Đúng tuỳ chọn của job — không có struct riêng.
    #[serde(default)]
    pub options: JobOptions,
    /// Thư mục output khi render bằng CLI (tương đối với thư mục dự án, hoặc
    /// tuyệt đối). Không khai → `<thư mục dự án>/out`. `--out` của CLI ghi đè.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outputs: Option<String>,
}

/// Mọi field JSON hợp lệ ở gốc project.json.
const TOP_KEYS: [&str; 7] = ["version", "name", "created_at", "updated_at", "inputs", "options", "outputs"];

/// Mọi field của `inputs` (`videos`, `audios` nhận danh sách; bốn field còn
/// lại nhận đúng một file).
const INPUT_ROLES: [&str; 6] = ["videos", "audios", "bgm", "subtitle", "logo", "font"];

/// Kết quả kiểm tra một dự án: `errors` chặn việc render, `warnings` chỉ để
/// báo cho người dùng biết.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ProjectIssues {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

impl ProjectIssues {
    pub fn is_ok(&self) -> bool {
        self.errors.is_empty()
    }
}

/// Thời điểm hiện tại, UTC `YYYY-MM-DDTHH:MM:SSZ` (dùng cho created_at/updated_at).
pub fn now_iso() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

impl Project {
    /// Dự án mới, rỗng (chưa có file, chưa có preset) mang tên cho trước.
    pub fn new(name: &str) -> Self {
        let now = now_iso();
        Self {
            version: PROJECT_VERSION,
            name: name.trim().to_string(),
            created_at: now.clone(),
            updated_at: now,
            inputs: ProjectInputs::default(),
            options: JobOptions::default(),
            outputs: None,
        }
    }

    /// Đánh dấu vừa sửa.
    pub fn touch(&mut self) {
        self.updated_at = now_iso();
    }

    /// Chuẩn hoá tuỳ chọn về dạng lưu được: gộp các field âm lượng/fade dạng
    /// flat (không được serialize) vào khối `audio` dạng lồng — giống bước
    /// gộp khi tạo job — để ghi ra rồi đọc lại không mất âm lượng/fade.
    /// Gọi sau khi nhận options từ UI và trong [`parse_project`].
    pub fn normalize(&mut self) {
        self.options.audio = Some(self.options.audio());
    }

    /// Deserialize từ chuỗi JSON + cảnh báo trường lạ (xem [`parse_project`]).
    pub fn parse(text: &str) -> Result<(Project, Vec<String>), String> {
        parse_project(text)
    }

    /// Dạng JSON đầy đủ của dự án. `JobOptions` không ghi ra "Tên sản phẩm"
    /// (`output_name` — template kênh không lưu tên), dự án thì phải giữ lại
    /// nên chèn vào phần `options` ở đây.
    pub fn to_value(&self) -> Value {
        // Ghi luôn dạng audio đã gộp (`normalize`) để file ghi ra đọc lại
        // không phụ thuộc việc options có qua bước gộp hay chưa.
        let mut doc = self.clone();
        doc.normalize();
        let mut v = serde_json::to_value(&doc).unwrap_or(Value::Null);
        if let Some(name) = self.options.output_name.as_deref() {
            if let Some(obj) = v.get_mut("options").and_then(Value::as_object_mut) {
                obj.insert("output_name".to_string(), Value::String(name.to_string()));
            }
        }
        v
    }

    /// Serialize thành JSON đẹp (để ghi `project.json`).
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(&self.to_value()).unwrap_or_else(|_| "{}".to_string())
    }

    /// Thư mục output của dự án: `outputs` (tương đối thư mục dự án hoặc
    /// tuyệt đối), mặc định `<root>/out`. Không tạo thư mục ở đây.
    pub fn output_dir(&self, root: &Path) -> PathBuf {
        match self.outputs.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(o) => {
                let p = Path::new(o);
                if p.is_absolute() {
                    p.to_path_buf()
                } else {
                    root.join(p)
                }
            }
            None => root.join(DEFAULT_OUTPUTS),
        }
    }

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
fn unknown_options_fields(input: &Value, parsed: &JobOptions) -> Vec<String> {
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
fn inside_path(raw: &str) -> Option<PathBuf> {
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
fn escapes_root(root: &Path, file: &Path) -> bool {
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

// ---------------------------------------------------------------------------
// Kho dự án trên đĩa: <data>/projects/<slug>/{project.json, media/}
// ---------------------------------------------------------------------------

/// Số dự án tối đa trong kho. Đủ số thì từ chối tạo mới — KHÔNG tự xoá dự án nào.
pub const MAX_PROJECTS: usize = 50;
/// Giới hạn tổng dung lượng `media/` mặc định (GB); `RVM_PROJECTS_MAX_GB` ghi đè.
pub const DEFAULT_PROJECTS_MAX_GB: u64 = 10;
/// Giới hạn trên của `RVM_PROJECTS_MAX_GB`.
pub const MAX_PROJECTS_GB_CAP: u64 = 1000;
/// Số ký tự tối đa của tên dự án.
pub const MAX_NAME_CHARS: usize = 80;
/// Phần tên trong slug tối đa bao nhiêu ký tự (slug cả dòng tối đa 64 như
/// template kênh — chừa chỗ cho hậu tố "-2", "-3"… khi trùng tên).
const SLUG_BASE_CHARS: usize = 60;

/// Khoá mọi thao tác ghi lên kho dự án (tạo/sửa/xoá): kiểm tra giới hạn rồi
/// ghi file phải là một lượt nguyên vẹn, không cho hai request đè nhau.
pub static PROJECTS_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Đọc `RVM_PROJECTS_MAX_GB` (thuần): số nguyên 1..=1000. Rỗng → mặc định;
/// sai → mặc định + câu cảnh báo (None khi không có gì để cảnh báo).
pub fn parse_projects_max_gb(raw: Option<&str>) -> (u64, Option<String>) {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return (DEFAULT_PROJECTS_MAX_GB, None);
    };
    match s.parse::<u64>() {
        Ok(n) if (1..=MAX_PROJECTS_GB_CAP).contains(&n) => (n, None),
        Ok(n) => (
            DEFAULT_PROJECTS_MAX_GB,
            Some(format!(
                "RVM_PROJECTS_MAX_GB={n} ngoài khoảng 1..={MAX_PROJECTS_GB_CAP} — dùng mặc định {DEFAULT_PROJECTS_MAX_GB} GB."
            )),
        ),
        Err(_) => (
            DEFAULT_PROJECTS_MAX_GB,
            Some(format!(
                "RVM_PROJECTS_MAX_GB=\"{s}\" không phải số nguyên — dùng mặc định {DEFAULT_PROJECTS_MAX_GB} GB."
            )),
        ),
    }
}

/// Giới hạn dung lượng kho dự án đang áp dụng (đọc env, ghi cảnh báo log).
pub fn projects_max_gb() -> u64 {
    let (gb, warning) = parse_projects_max_gb(std::env::var("RVM_PROJECTS_MAX_GB").ok().as_deref());
    if let Some(w) = warning {
        tracing::warn!("{w}");
    }
    gb
}

/// Thư mục gốc của kho dự án: `<data_dir>/projects`.
pub fn projects_dir() -> PathBuf {
    crate::datadir::data_dir().join("projects")
}

/// Slug hợp lệ theo cùng quy tắc với template kênh (chữ thường, số, `-`).
pub fn valid_slug(slug: &str) -> bool {
    crate::templates::validate_slug(slug).is_ok()
}

/// Phần tên của slug suy từ tên dự án ("Kênh Radio Đêm" → "kenh-radio-dem");
/// tên không còn ký tự nào dùng được → "du-an".
pub fn slug_base(name: &str) -> String {
    let s = crate::templates::sanitize_slug(name);
    let s = if s == "template" && !name.to_ascii_lowercase().contains("template") {
        "du-an".to_string()
    } else {
        s
    };
    s.chars().take(SLUG_BASE_CHARS).collect::<String>().trim_matches('-').to_string()
}

/// Slug chưa dùng cho dự án mới: [`slug_base`], trùng thì thêm "-2", "-3"…
/// (thư mục đích đã có). Hết 10 000 lần thử → thêm mã ngẫu nhiên.
pub fn free_slug(root: &Path, name: &str) -> String {
    let base = slug_base(name);
    let mut candidate = base.clone();
    let mut n = 2u32;
    while root.join(&candidate).exists() {
        if n > 10_000 {
            return format!("{base}-{}", uuid::Uuid::new_v4().simple());
        }
        candidate = format!("{base}-{n}");
        n += 1;
    }
    candidate
}

/// Tên dự án đã kiểm tra: không rỗng, tối đa [`MAX_NAME_CHARS`] ký tự, không
/// ký tự điều khiển.
pub fn validate_name(raw: &str) -> Result<String, String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err("Tên dự án không được để trống.".to_string());
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(format!("Tên dự án tối đa {MAX_NAME_CHARS} ký tự."));
    }
    if name.chars().any(char::is_control) {
        return Err("Tên dự án không được chứa ký tự điều khiển.".to_string());
    }
    Ok(name.to_string())
}

/// Tên file media an toàn: chỉ `A–Z a–z 0–9 . _ -`, không bắt đầu bằng `.`,
/// không có dấu phân cách thư mục — không thể trỏ ra ngoài `media/`.
pub fn is_safe_media_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.starts_with('.')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

/// Đuôi file đã làm sạch (chữ thường, chỉ chữ+số); không có đuôi hợp lệ → rỗng.
pub fn clean_ext(file_name: &str) -> String {
    file_name
        .rsplit_once('.')
        .filter(|(_, e)| !e.is_empty() && e.chars().all(|c| c.is_ascii_alphanumeric()))
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default()
}

/// Tên file media theo vai trò + thứ tự: `video_000.mp4`, `audio_001.mp3`…
pub fn media_name(prefix: &str, index: usize, ext: &str) -> String {
    if ext.is_empty() {
        format!("{prefix}{index:03}")
    } else {
        format!("{prefix}{index:03}.{ext}")
    }
}

/// Dung lượng đệ quy của một thư mục (byte); mục không đọc được bị bỏ qua.
pub fn dir_bytes(dir: &Path) -> u64 {
    fn walk(dir: &Path, total: &mut u64) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            match std::fs::symlink_metadata(e.path()) {
                Ok(m) if m.is_dir() => walk(&e.path(), total),
                Ok(m) => *total += m.len(),
                Err(_) => {}
            }
        }
    }
    let mut total = 0u64;
    walk(dir, &mut total);
    total
}

/// Một dự án đã đọc từ kho.
#[derive(Debug, Clone)]
pub struct StoredProject {
    pub slug: String,
    pub doc: Project,
    /// Tổng dung lượng thư mục dự án (`project.json` + `media/`), byte.
    pub bytes: u64,
}

/// Đọc một dự án trong kho. Slug không hợp lệ / không có project.json / file
/// hỏng → `Err` với thông điệp hiển thị được cho người dùng.
pub fn read_stored(root: &Path, slug: &str) -> Result<StoredProject, String> {
    if !valid_slug(slug) {
        return Err(format!("Định danh dự án \"{slug}\" không hợp lệ."));
    }
    let dir = root.join(slug);
    let text = std::fs::read_to_string(dir.join(PROJECT_FILE))
        .map_err(|_| format!("Không tìm thấy dự án \"{slug}\" (thiếu {PROJECT_FILE})."))?;
    let (doc, _) = parse_project(&text)?;
    Ok(StoredProject { slug: slug.to_string(), bytes: dir_bytes(&dir), doc })
}

/// Mọi dự án hợp lệ trong kho, sửa gần nhất trước. Thư mục không đọc được bị
/// bỏ qua và báo trong danh sách cảnh báo (không làm hỏng cả danh sách).
pub fn list_stored(root: &Path) -> (Vec<StoredProject>, Vec<String>) {
    let mut items: Vec<StoredProject> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let Ok(entries) = std::fs::read_dir(root) else {
        return (items, warnings);
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || !valid_slug(&name) || !entry.path().is_dir() {
            continue;
        }
        match read_stored(root, &name) {
            Ok(p) => items.push(p),
            Err(e) => warnings.push(format!("Bỏ qua thư mục dự án \"{name}\": {e}")),
        }
    }
    items.sort_by(|a, b| b.doc.updated_at.cmp(&a.doc.updated_at).then_with(|| a.slug.cmp(&b.slug)));
    (items, warnings)
}

/// Ghi `project.json` (ghi file tạm rồi đổi tên — không để lại file nửa vời).
pub fn write_stored(root: &Path, slug: &str, doc: &Project) -> Result<(), String> {
    let dir = root.join(slug);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Không tạo được thư mục dự án: {e}"))?;
    let tmp = dir.join(format!(".{PROJECT_FILE}.tmp"));
    std::fs::write(&tmp, doc.to_json()).map_err(|e| format!("Không ghi được {PROJECT_FILE}: {e}"))?;
    std::fs::rename(&tmp, dir.join(PROJECT_FILE)).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("Không ghi được {PROJECT_FILE}: {e}")
    })
}

/// Xoá hẳn một dự án (thư mục `media/` + `project.json`). Không tìm thấy → Err.
pub fn delete_stored(root: &Path, slug: &str) -> Result<(), String> {
    if !valid_slug(slug) {
        return Err(format!("Định danh dự án \"{slug}\" không hợp lệ."));
    }
    let dir = root.join(slug);
    if !dir.is_dir() {
        return Err(format!("Không tìm thấy dự án \"{slug}\"."));
    }
    std::fs::remove_dir_all(&dir).map_err(|e| format!("Không xoá được dự án \"{slug}\": {e}"))
}

/// Lý do kho dự án không còn chỗ (F2: mỗi lý do một mã lỗi HTTP riêng).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapacityError {
    /// Đủ [`MAX_PROJECTS`] dự án → 409 `conflict`.
    ProjectLimit,
    /// Thêm nữa sẽ vượt hạn mức dung lượng → 507 `disk_full`.
    Quota { used: u64, add_bytes: u64, max_gb: u64 },
}

impl std::fmt::Display for CapacityError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ProjectLimit => write!(
                f,
                "Kho dự án đã đủ {MAX_PROJECTS} dự án (giới hạn tối đa) — hãy xoá bớt dự án cũ (Mở dự án → Xoá) rồi tạo dự án mới."
            ),
            Self::Quota { used, add_bytes, max_gb } => write!(
                f,
                "Kho dự án không còn đủ chỗ: đang dùng {:.2} GB, thêm {:.2} GB nữa sẽ vượt giới hạn \
                 {max_gb} GB (RVM_PROJECTS_MAX_GB). Hãy xoá bớt dự án cũ hoặc tăng RVM_PROJECTS_MAX_GB.",
                *used as f64 / 1e9,
                *add_bytes as f64 / 1e9
            ),
        }
    }
}

impl From<CapacityError> for crate::error::AppError {
    fn from(e: CapacityError) -> Self {
        match e {
            CapacityError::ProjectLimit => Self::conflict(e.to_string()),
            CapacityError::Quota { .. } => Self::disk_full(e.to_string()),
        }
    }
}

/// Còn chỗ nhận thêm `add_bytes` nữa không (số dự án + tổng dung lượng so với
/// `max_gb`). Đủ giới hạn → `Err` nêu rõ lý do (để map sang 409/507); hàm này
/// KHÔNG tự xoá gì.
pub fn check_capacity(root: &Path, max_gb: u64, add_bytes: u64) -> Result<(), CapacityError> {
    let (items, _) = list_stored(root);
    if items.len() >= MAX_PROJECTS {
        return Err(CapacityError::ProjectLimit);
    }
    let used: u64 = items.iter().map(|p| p.bytes).sum();
    let limit_bytes = max_gb.saturating_mul(1_000_000_000);
    if used.saturating_add(add_bytes) > limit_bytes {
        return Err(CapacityError::Quota { used, add_bytes, max_gb });
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// API HTTP: /api/projects — kho dự án trên server
// ---------------------------------------------------------------------------
//
// `POST /api/jobs` và các API dự án nhận cùng một kiểu multipart (cùng hàm
// `routes::read_multipart`), khác nhau ở chỗ file đích: job xếp file vào thư
// mục job rồi xoá khi xong, dự án chép file vào `media/` với tên theo vai trò
// (`video_000.mp4`, `audio_001.mp3`, `bgm.mp3`, `subtitle.srt`, `logo.png`,
// `font.<ext>`) và giữ lại để mở lại dự án sau này.

use axum::body::Body;
use axum::extract::{Multipart, Path as AxumPath, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;
use tokio_util::io::ReaderStream;

use crate::error::{AppError, AppResult};
use crate::routes::{AppState, Validated, enqueue_export, read_multipart};

/// Request sau khi đọc multipart của API dự án: file mới đã nằm trong thư mục
/// tạm với tên theo vai trò, sẵn sàng chuyển vào `media/`.
struct Incoming {
    /// Chỉ gồm các vai trò có file mới; `path` tương đối `media/<tên>`.
    inputs: ProjectInputs,
    /// Cùng các file đó nhưng bằng đường dẫn tuyệt đối trong thư mục tạm —
    /// dùng để kiểm tra (ffprobe) và để chuyển vào `media/`.
    req: JobRequest,
    /// Field text `name` (tên dự án).
    name: Option<String>,
    /// Các mục cần gỡ (field text `remove`, cách nhau bởi dấu phẩy): tên vai
    /// trò hoặc đường dẫn/tên file trong `media/`.
    remove: Vec<String>,
    /// Field `options` (JSON) nếu có.
    options: Option<JobOptions>,
}

/// Giá trị đầu tiên khác rỗng của một field text phụ trong multipart.
fn extra_text<'a>(extra: &'a [(String, String)], key: &str) -> Option<&'a str> {
    extra.iter().find(|(k, v)| k == key && !v.is_empty()).map(|(_, v)| v.as_str())
}

/// Mục `remove` trỏ tới file nào của dự án: cả vai trò, hoặc đúng một file.
#[derive(Debug, PartialEq, Eq)]
enum RemoveMatch {
    /// Cả vai trò (`videos`, `bgm`…).
    Role(&'static str),
    /// Một file trong vai trò danh sách; `Some(i)` = vị trí trong danh sách
    /// (cần để sửa chỉ số của `audio_trim` khi gỡ audio).
    File { list: &'static str, index: Option<usize> },
}

/// Đối chiếu một mục của field `remove` với inputs: tên vai trò, hoặc đường
/// dẫn/tên file trong `media/` (vd `media/audio_001.wav`, `audio_001.wav`).
fn find_remove_target(inputs: &ProjectInputs, target: &str) -> Option<RemoveMatch> {
    if let Some(role) = INPUT_ROLES.iter().copied().find(|r| *r == target) {
        return Some(RemoveMatch::Role(role));
    }
    let is_target = |f: &InputFile| {
        f.path == target || Path::new(&f.path).file_name().map(|n| n == target).unwrap_or(false)
    };
    for (list, files) in [("videos", &inputs.videos), ("audios", &inputs.audios)] {
        if let Some(index) = files.iter().position(is_target) {
            return Some(RemoveMatch::File { list, index: Some(index) });
        }
    }
    for (list, slot) in [("bgm", &inputs.bgm), ("subtitle", &inputs.subtitle), ("logo", &inputs.logo), ("font", &inputs.font)] {
        if slot.as_ref().is_some_and(is_target) {
            return Some(RemoveMatch::File { list, index: None });
        }
    }
    None
}

/// Gỡ mục `remove` khỏi inputs (chưa xoá file trên đĩa — caller gom lại để
/// xoá sau khi mọi kiểm tra qua). Gỡ một audio thì `audio_trim` của file đó
/// bị bỏ và các mục phía sau lùi một chỉ số. Lỗi khi mục không có trong dự án.
fn remove_target(inputs: &mut ProjectInputs, options: &mut JobOptions, target: &str) -> Result<Vec<InputFile>, String> {
    let matched = find_remove_target(inputs, target).ok_or_else(|| {
        format!(
            "\"{target}\" không có trong dự án nên không gỡ được (nhập tên vai trò — videos, audios, bgm, subtitle, logo, font — \
             hoặc đường dẫn/tên file trong media/, vd media/audio_001.wav)."
        )
    })?;
    Ok(match matched {
        RemoveMatch::Role(role) => {
            if role == "audios" {
                options.audio_trim.clear();
            }
            take_role(inputs, role)
        }
        RemoveMatch::File { list, index } => match (list, index) {
            ("videos", Some(i)) => vec![inputs.videos.remove(i)],
            ("audios", Some(i)) => {
                options.audio_trim.retain(|t| t.index != i);
                for t in &mut options.audio_trim {
                    if t.index > i {
                        t.index -= 1;
                    }
                }
                vec![inputs.audios.remove(i)]
            }
            ("bgm", None) => inputs.bgm.take().into_iter().collect(),
            ("subtitle", None) => inputs.subtitle.take().into_iter().collect(),
            ("logo", None) => inputs.logo.take().into_iter().collect(),
            ("font", None) => inputs.font.take().into_iter().collect(),
            _ => Vec::new(),
        },
    })
}

/// Tách field `remove` (`"bgm,media/audio_001.wav"`, có thể lặp lại) thành
/// danh sách mục cần gỡ — tên vai trò, hoặc đường dẫn/tên file trong `media/`
/// — bỏ mục rỗng và trùng. Mục không có trong dự án → lỗi rõ ràng lúc áp dụng
/// ([`remove_target`]), không âm thầm bỏ qua.
fn parse_remove(extra: &[(String, String)]) -> Vec<String> {
    let mut targets: Vec<String> = Vec::new();
    for (_, raw) in extra.iter().filter(|(k, _)| k == "remove") {
        for target in raw.split(',') {
            let target = target.trim();
            if !target.is_empty() && !targets.iter().any(|t| t == target) {
                targets.push(target.to_string());
            }
        }
    }
    targets
}

/// Thêm file mới của một vai trò danh sách (videos/audios) vào SAU file cũ,
/// đánh số tiếp tên file (`audio_002.wav`…) để không đè file đang có. Thứ tự
/// file cũ giữ nguyên nên `audio_trim` theo `index` vẫn trúng file.
fn append_list(
    media: &Path,
    existing: &mut Vec<InputFile>,
    files: Vec<InputFile>,
    prefix: &str,
) -> Result<Vec<InputFile>, String> {
    // Bước 1 — mọi file mới chuyển sang tên tạm riêng (`.incoming-<k>`): tên
    // đích của một file (đánh số tiếp file cũ) có thể đang là tên tạm của một
    // file mới khác chưa xử lý (vd cũ 1 file, mới 2 file: `audio_000` →
    // `audio_001` đè lên file thứ hai nếu đổi tên trực tiếp).
    let mut staged_tmp: Vec<(PathBuf, Option<String>, String)> = Vec::with_capacity(files.len());
    for (k, f) in files.into_iter().enumerate() {
        let staged = Path::new(&f.path).file_name().map(|n| media.join(n)).unwrap_or_default();
        let ext = clean_ext(&f.path);
        let tmp = media.join(format!(".incoming-{k}"));
        std::fs::rename(&staged, &tmp).map_err(|e| format!("Đổi tên {}: {e}", staged.display()))?;
        staged_tmp.push((tmp, f.label, ext));
    }
    // Bước 2 — đặt tên cuối cùng, đánh số tiếp sau file cũ.
    let mut added = Vec::with_capacity(staged_tmp.len());
    for (k, (tmp, label, ext)) in staged_tmp.into_iter().enumerate() {
        let name = media_name(prefix, existing.len() + k, &ext);
        std::fs::rename(&tmp, media.join(&name)).map_err(|e| format!("Đổi tên {}: {e}", tmp.display()))?;
        added.push(InputFile { path: format!("{MEDIA_DIR}/{name}"), label });
    }
    existing.extend(added.iter().cloned());
    Ok(added)
}

/// Đổi tên danh sách file cùng một vai trò thành `<prefix>_000.<ext>`… ngay
/// trong `media`; trả về các mục input tương ứng.
fn rename_list(
    media: &Path,
    paths: &mut [PathBuf],
    names: &[String],
    prefix: &str,
) -> Result<Vec<InputFile>, String> {
    let mut out = Vec::with_capacity(paths.len());
    for (i, (p, name)) in paths.iter_mut().zip(names.iter()).enumerate() {
        let new_name = media_name(prefix, i, &clean_ext(name));
        let dst = media.join(&new_name);
        std::fs::rename(&*p, &dst).map_err(|e| format!("Đổi tên {}: {e}", p.display()))?;
        *p = dst.clone();
        out.push(InputFile {
            path: format!("{MEDIA_DIR}/{new_name}"),
            // Tên rỗng (trình duyệt không gửi filename) → để trống, hiển thị lấy tên file.
            label: (!name.trim().is_empty()).then(|| name.clone()),
        });
    }
    Ok(out)
}

/// Như [`rename_list`] cho vai trò đúng một file (`bgm.mp3`, `subtitle.srt`…).
/// `label` là tên hiển thị; đuôi file lấy từ `label`, thiếu thì lấy từ tên file tạm.
fn rename_one(
    media: &Path,
    slot: &mut Option<PathBuf>,
    label: &str,
    base: &str,
) -> Result<Option<InputFile>, String> {
    let Some(p) = slot.as_mut() else {
        return Ok(None);
    };
    let ext = clean_ext(label);
    let ext = if ext.is_empty() { clean_ext(&p.to_string_lossy()) } else { ext };
    let new_name = if ext.is_empty() { base.to_string() } else { format!("{base}.{ext}") };
    let dst = media.join(&new_name);
    std::fs::rename(&*p, &dst).map_err(|e| format!("Đổi tên {}: {e}", p.display()))?;
    *p = dst.clone();
    Ok(Some(InputFile {
        path: format!("{MEDIA_DIR}/{new_name}"),
        label: (!label.trim().is_empty()).then(|| label.to_string()),
    }))
}

/// Đọc multipart của API dự án vào `media` (thư mục tạm) bằng đúng bộ quy tắc
/// nhận file của `POST /api/jobs`, rồi đổi tên file theo vai trò.
async fn read_incoming(multipart: &mut Multipart, media: &Path) -> AppResult<Incoming> {
    tokio::fs::create_dir_all(media)
        .await
        .map_err(|e| AppError::internal(format!("Không tạo được thư mục tạm: {e}")))?;
    let mut req = JobRequest::default();
    let mut options: Option<JobOptions> = None;
    let mut extra: Vec<(String, String)> = Vec::new();
    read_multipart(
        multipart,
        media,
        &mut req.video_paths,
        &mut req.video_names,
        &mut req.audio_paths,
        &mut req.audio_names,
        &mut options,
        &mut req.uploads,
        &mut extra,
    )
    .await?;

    let mut inputs = ProjectInputs {
        videos: rename_list(media, &mut req.video_paths, &req.video_names, "video_").map_err(AppError::internal)?,
        audios: rename_list(media, &mut req.audio_paths, &req.audio_names, "audio_").map_err(AppError::internal)?,
        ..ProjectInputs::default()
    };
    inputs.bgm = rename_one(media, &mut req.uploads.bgm, extra_text(&extra, "bgm_name").unwrap_or_default(), "bgm")
        .map_err(AppError::internal)?;
    inputs.subtitle = rename_one(
        media,
        &mut req.uploads.subtitle,
        extra_text(&extra, "subtitle_name").unwrap_or("subtitle.srt"),
        "subtitle",
    )
    .map_err(AppError::internal)?;
    inputs.logo = rename_one(media, &mut req.uploads.logo, extra_text(&extra, "logo_name").unwrap_or("logo.png"), "logo")
        .map_err(AppError::internal)?;
    // Font: `read_multipart` đã đặt tên `font_<id đã làm sạch>`; dự án chỉ lưu
    // một file font — id (khóa của `uploads.fonts`) giữ nguyên để khớp với
    // `options.text.font`.
    if req.uploads.fonts.len() > 1 {
        return Err(AppError::bad_request("Dự án chỉ lưu được 1 file font."));
    }
    if let Some((id, path)) = req.uploads.fonts.iter_mut().next() {
        let ext = clean_ext(id);
        let new_name = if ext.is_empty() { "font".to_string() } else { format!("font.{ext}") };
        let dst = media.join(&new_name);
        std::fs::rename(&*path, &dst).map_err(|e| AppError::internal(format!("Đổi tên font: {e}")))?;
        *path = dst.clone();
        inputs.font = Some(InputFile {
            path: format!("{MEDIA_DIR}/{new_name}"),
            label: (!id.trim().is_empty()).then(|| id.clone()),
        });
    }
    Ok(Incoming { inputs, req, name: extra_text(&extra, "name").map(str::to_string), remove: parse_remove(&extra), options })
}

/// Kiểm tra file + options của một lần lưu dự án theo đúng quy tắc của
/// `POST /api/jobs`: audio bắt buộc (≤ 16 file), video trừ khi chỉ tách âm
/// thanh, tham số trong khoảng, trim đo được, phụ đề/logo có file… Trả về
/// options đã chuẩn hoá để ghi vào project.json (encoder giữ nguyên lựa chọn
/// của người dùng — chọn encoder theo máy là việc của lúc render).
async fn check_incoming(req: &JobRequest, options: JobOptions) -> AppResult<JobOptions> {
    crate::routes::check_inputs(req)?;
    let Validated { options, .. } = crate::routes::validate_job_options(&req.audio_paths, options, &req.uploads).await?;
    Ok(options)
}

/// Các vai trò có file mới trong request, kèm file của vai trò đó.
fn new_roles(inputs: &ProjectInputs) -> Vec<(&'static str, Vec<InputFile>)> {
    let mut roles = Vec::new();
    if !inputs.videos.is_empty() {
        roles.push(("videos", inputs.videos.clone()));
    }
    if !inputs.audios.is_empty() {
        roles.push(("audios", inputs.audios.clone()));
    }
    for (role, file) in [("bgm", &inputs.bgm), ("subtitle", &inputs.subtitle), ("logo", &inputs.logo), ("font", &inputs.font)] {
        if let Some(f) = file {
            roles.push((role, vec![f.clone()]));
        }
    }
    roles
}

/// Gỡ hẳn một vai trò khỏi inputs; trả về các mục bị gỡ.
fn take_role(inputs: &mut ProjectInputs, role: &str) -> Vec<InputFile> {
    match role {
        "videos" => std::mem::take(&mut inputs.videos),
        "audios" => std::mem::take(&mut inputs.audios),
        "bgm" => inputs.bgm.take().into_iter().collect(),
        "subtitle" => inputs.subtitle.take().into_iter().collect(),
        "logo" => inputs.logo.take().into_iter().collect(),
        "font" => inputs.font.take().into_iter().collect(),
        _ => Vec::new(),
    }
}

/// Gán file mới cho một vai trò (vai trò một file chỉ nhận mục đầu tiên).
fn set_role(inputs: &mut ProjectInputs, role: &str, files: Vec<InputFile>) {
    match role {
        "videos" => inputs.videos = files,
        "audios" => inputs.audios = files,
        "bgm" => inputs.bgm = files.into_iter().next(),
        "subtitle" => inputs.subtitle = files.into_iter().next(),
        "logo" => inputs.logo = files.into_iter().next(),
        "font" => inputs.font = files.into_iter().next(),
        _ => {}
    }
}

/// File trong `media/` của một mục input (chỉ khi `path` là đường dẫn tương
/// đối an toàn nằm trong `media/`); đường dẫn tuyệt đối hoặc trỏ ra ngoài
/// dự án không bao giờ bị đụng tới.
fn media_file_of(dir: &Path, f: &InputFile) -> Option<PathBuf> {
    let rel = inside_path(&f.path)?;
    rel.starts_with(MEDIA_DIR).then(|| dir.join(rel))
}

/// Tổng dung lượng các file sẽ bị gỡ (chưa xoá — dùng để kiểm tra giới hạn).
fn media_bytes(dir: &Path, files: &[InputFile]) -> u64 {
    files
        .iter()
        .filter_map(|f| media_file_of(dir, f))
        .filter_map(|p| std::fs::symlink_metadata(&p).ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

/// Xoá file trong `media/` của các mục bị gỡ khỏi dự án. File đang được một
/// job render dùng không bị ảnh hưởng (job làm việc trên bản chép riêng).
fn remove_media_files(dir: &Path, files: &[InputFile]) {
    for f in files {
        if let Some(p) = media_file_of(dir, f) {
            match std::fs::symlink_metadata(&p) {
                Ok(m) if m.is_file() => {
                    let _ = std::fs::remove_file(&p);
                }
                _ => {}
            }
        }
    }
}

/// Dọn thư mục tạm; không còn nữa thì coi như đã dọn xong.
async fn remove_dir_quiet(dir: &Path) {
    if let Err(e) = tokio::fs::remove_dir_all(dir).await {
        if e.kind() != std::io::ErrorKind::NotFound {
            tracing::warn!("Không xoá được thư mục tạm {dir:?}: {e}");
        }
    }
}

/// Chuyển các file mới của lần PUT (`fresh`, đang trong thư mục tạm) vào
/// `media/` của dự án rồi ghi `project.json` (caller đã kiểm tra giới hạn xong).
fn commit_update(
    root: &Path,
    slug: &str,
    staging: &Path,
    dir: &Path,
    doc: &Project,
    old_files: &[InputFile],
    fresh: &[InputFile],
) -> Result<(), String> {
    remove_media_files(dir, old_files);
    let media = dir.join(MEDIA_DIR);
    std::fs::create_dir_all(&media).map_err(|e| format!("Không tạo được thư mục media: {e}"))?;
    for f in fresh {
        let name = Path::new(&f.path).file_name().unwrap_or_default();
        let src = staging.join(MEDIA_DIR).join(name);
        std::fs::rename(&src, media.join(name)).map_err(|e| format!("Không chuyển được file vào media: {e}"))?;
    }
    write_stored(root, slug, doc)
}

/// Một file trong `media/` kèm URL để UI tải lại khi mở dự án.
#[derive(Debug, Clone, Serialize)]
pub struct MediaFile {
    /// `videos` | `audios` | `bgm` | `subtitle` | `logo` | `font`.
    pub role: &'static str,
    /// Thứ tự trong vai trò (từ 0); vai trò một file → 0.
    pub index: usize,
    /// Tên hiển thị (tên file gốc lúc upload).
    pub label: String,
    /// Tên file trong `media/`.
    pub media: String,
    /// URL tải file: `/api/projects/<slug>/media/<tên file>`.
    pub url: String,
    pub bytes: u64,
}

/// Nội dung `GET /api/projects/{slug}`: project.json + danh sách file + kết
/// quả kiểm tra file còn đủ không.
#[derive(Debug, Serialize)]
pub struct ProjectDetail {
    pub slug: String,
    pub version: u32,
    pub name: String,
    pub created_at: String,
    pub updated_at: String,
    pub inputs: ProjectInputs,
    /// Tuỳ chọn render (đúng `JobOptions`, kèm `output_name` nếu có tên).
    pub options: Value,
    pub outputs: Option<String>,
    /// Tổng dung lượng thư mục dự án (`project.json` + `media/`), byte.
    pub bytes: u64,
    pub files: Vec<MediaFile>,
    /// Lỗi chặn việc render (thiếu file…).
    pub errors: Vec<String>,
    /// Cảnh báo không chặn (đường dẫn tuyệt đối…).
    pub warnings: Vec<String>,
}

/// Dựng chi tiết một dự án trong kho (kèm kiểm tra file).
pub fn project_detail(root: &Path, stored: &StoredProject) -> ProjectDetail {
    let dir = root.join(&stored.slug);
    let issues = stored.doc.validate(&dir);
    let mut files: Vec<MediaFile> = Vec::new();
    let mut push = |role: &'static str, index: usize, f: &InputFile| {
        let media = Path::new(&f.path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        files.push(MediaFile {
            role,
            index,
            label: f.display_name().to_string(),
            url: format!("/api/projects/{}/media/{media}", stored.slug),
            bytes: media_file_of(&dir, f).and_then(|p| std::fs::metadata(p).ok()).map_or(0, |m| m.len()),
            media,
        });
    };
    for (i, f) in stored.doc.inputs.videos.iter().enumerate() {
        push("videos", i, f);
    }
    for (i, f) in stored.doc.inputs.audios.iter().enumerate() {
        push("audios", i, f);
    }
    for (role, slot) in [("bgm", &stored.doc.inputs.bgm), ("subtitle", &stored.doc.inputs.subtitle), ("logo", &stored.doc.inputs.logo), ("font", &stored.doc.inputs.font)] {
        if let Some(f) = slot {
            push(role, 0, f);
        }
    }
    ProjectDetail {
        slug: stored.slug.clone(),
        version: stored.doc.version,
        name: stored.doc.name.clone(),
        created_at: stored.doc.created_at.clone(),
        updated_at: stored.doc.updated_at.clone(),
        inputs: stored.doc.inputs.clone(),
        options: stored.doc.to_value()["options"].clone(),
        outputs: stored.doc.outputs.clone(),
        bytes: stored.bytes,
        files,
        errors: issues.errors,
        warnings: issues.warnings,
    }
}

/// GET /api/projects — danh sách dự án (sửa gần nhất trước) + giới hạn kho.
pub async fn list_projects() -> AppResult<Json<Value>> {
    let root = projects_dir();
    let (items, mut warnings) = list_stored(&root);
    let (max_gb, env_warning) =
        parse_projects_max_gb(std::env::var("RVM_PROJECTS_MAX_GB").ok().as_deref());
    warnings.extend(env_warning);
    let used_bytes: u64 = items.iter().map(|p| p.bytes).sum();
    Ok(Json(json!({
        "projects": items.iter().map(project_summary).collect::<Vec<_>>(),
        "max_projects": MAX_PROJECTS,
        "max_gb": max_gb,
        "used_bytes": used_bytes,
        "warnings": warnings,
    })))
}

/// Một dòng của `GET /api/projects` (không kèm options — lấy khi mở dự án).
fn project_summary(p: &StoredProject) -> Value {
    json!({
        "slug": p.slug,
        "name": p.doc.name,
        "created_at": p.doc.created_at,
        "updated_at": p.doc.updated_at,
        "bytes": p.bytes,
        "videos": p.doc.inputs.videos.len(),
        "audios": p.doc.inputs.audios.len(),
        "bgm": p.doc.inputs.bgm.is_some(),
        "subtitle": p.doc.inputs.subtitle.is_some(),
        "logo": p.doc.inputs.logo.is_some(),
        "font": p.doc.inputs.font.is_some(),
    })
}

/// GET /api/projects/{slug} — project.json + danh sách file (kèm URL tải) +
/// kết quả kiểm tra file còn đủ để render không.
pub async fn get_project(AxumPath(slug): AxumPath<String>) -> AppResult<Json<ProjectDetail>> {
    let root = projects_dir();
    let stored = read_stored(&root, &slug).map_err(AppError::not_found)?;
    Ok(Json(project_detail(&root, &stored)))
}

/// Đọc + kiểm tra một request tạo dự án; file đã nằm trong `media` (thư mục
/// tạm) với tên theo vai trò.
async fn build_new(multipart: &mut Multipart, media: &Path) -> AppResult<Project> {
    let inc = read_incoming(multipart, media).await?;
    let name = validate_name(&inc.name.clone().unwrap_or_default()).map_err(AppError::bad_request)?;
    let options = inc
        .options
        .clone()
        .ok_or_else(|| AppError::bad_request("Thiếu options JSON (presets, fit_mode, ...)"))?;
    let options = check_incoming(&inc.req, options).await?;
    let mut doc = Project::new(&name);
    doc.inputs = inc.inputs;
    doc.options = options;
    Ok(doc)
}

/// POST /api/projects — lưu một lần xuất thành dự án. Multipart nhận đúng các
/// field của `POST /api/jobs` (`videos`, `audio`, `subtitle`, `logo`, `bgm`,
/// `font`, `options`) thêm field text `name`. File được chép vào
/// `<data>/projects/<slug>/media/` với tên theo vai trò; `project.json` ghi
/// lại toàn bộ tuỳ chọn. Đủ 50 dự án → 409 `conflict`, vượt
/// `RVM_PROJECTS_MAX_GB` → 507 `disk_full`, kèm thông điệp rõ ràng; không bao
/// giờ tự xoá dự án nào.
pub async fn create_project(
    mut multipart: Multipart,
) -> AppResult<(StatusCode, Json<ProjectDetail>)> {
    let root = projects_dir();
    // Khoá quanh cả lượt nhận file: kiểm tra giới hạn rồi ghi phải liền nhau.
    let _guard = PROJECTS_LOCK.lock().await;
    tokio::fs::create_dir_all(&root)
        .await
        .map_err(|e| AppError::internal(format!("Không tạo được thư mục kho dự án: {e}")))?;
    let max_gb = projects_max_gb();
    // Đủ số dự án → từ chối ngay (409), trước khi nhận hàng trăm MB file.
    check_capacity(&root, max_gb, 0)?;

    // Nhận file vào thư mục tạm (tên bắt đầu bằng dấu chấm nên không nằm trong
    // danh sách dự án); chỉ khi mọi bước qua hết mới đổi tên thành `<slug>`.
    let staging = root.join(format!(".incoming-{}", uuid::Uuid::new_v4().simple()));
    let media = staging.join(MEDIA_DIR);
    let built = build_new(&mut multipart, &media).await;
    let doc = match built {
        Ok(doc) => doc,
        Err(e) => {
            remove_dir_quiet(&staging).await;
            return Err(e);
        }
    };
    if let Err(e) = check_capacity(&root, max_gb, dir_bytes(&staging)) {
        remove_dir_quiet(&staging).await;
        return Err(e.into());
    }
    let slug = free_slug(&root, &doc.name);
    std::fs::write(staging.join(PROJECT_FILE), doc.to_json())
        .map_err(|e| AppError::internal(format!("Không ghi được {PROJECT_FILE}: {e}")))?;
    // Đổi tên thư mục = một lượt nguyên vẹn: không bao giờ có dự án nửa vời.
    std::fs::rename(&staging, root.join(&slug))
        .map_err(|e| AppError::internal(format!("Không lưu được dự án: {e}")))?;
    let stored = read_stored(&root, &slug).map_err(AppError::internal)?;
    Ok((StatusCode::CREATED, Json(project_detail(&root, &stored))))
}

/// Kết quả áp một PUT lên project.json (chưa ghi xuống đĩa).
struct Edit {
    doc: Project,
    /// File cũ bị gỡ (do `remove`, hoặc do vai trò có file mới thay thế) —
    /// chỉ xoá sau khi mọi kiểm tra (kể cả giới hạn kho) đã qua.
    old_files: Vec<InputFile>,
    /// File mới của lần PUT này (đang nằm trong thư mục tạm) — chỉ những file
    /// này mới được chuyển vào `media/`.
    fresh: Vec<InputFile>,
}

/// Request để kiểm tra dự án SAU khi áp PUT: file cũ còn giữ nằm trong `media/`
/// của dự án, file mới (`fresh`, cùng tên file) nằm trong thư mục tạm `media` —
/// kể cả khi tên trùng với file cũ bị thay (vd `bgm.mp3` mới thay `bgm.mp3` cũ).
fn merged_request(doc: &Project, dir: &Path, media: &Path, fresh: &[InputFile]) -> JobRequest {
    let mut req = doc.to_job_request(dir);
    let resolve = |p: &PathBuf| -> PathBuf {
        let is_fresh = |rel: &Path| fresh.iter().any(|f| Path::new(&f.path) == rel);
        match p.strip_prefix(dir).ok().filter(|rel| is_fresh(rel)) {
            Some(rel) => {
                let staged = media.join(rel.file_name().unwrap_or_default());
                if staged.is_file() { staged } else { p.clone() }
            }
            None => p.clone(),
        }
    };
    for p in req.video_paths.iter_mut().chain(&mut req.audio_paths) {
        *p = resolve(p);
    }
    for slot in [&mut req.uploads.subtitle, &mut req.uploads.logo, &mut req.uploads.bgm].into_iter().flatten() {
        *slot = resolve(slot);
    }
    for p in req.uploads.fonts.values_mut() {
        *p = resolve(p);
    }
    req
}

/// Áp nội dung PUT lên `doc`: `remove` → file mới (danh sách thì thêm vào
/// sau, vai trò một file thì thay thế) → `options` → `name`. Chỉ kiểm tra,
/// chưa xoá/ghi gì. Mọi thay đổi về file hay options đều được kiểm tra lại
/// theo quy tắc của `POST /api/jobs` nên dự án không bao giờ rơi về trạng thái
/// không xuất được (mất hết audio, trim trỏ file đã gỡ…).
async fn apply_update(
    dir: &Path,
    mut doc: Project,
    multipart: &mut Multipart,
    media: &Path,
) -> AppResult<Edit> {
    let inc = read_incoming(multipart, media).await?;
    let mut old_files: Vec<InputFile> = Vec::new();
    let mut fresh: Vec<InputFile> = Vec::new();
    let mut changed = false;

    for target in &inc.remove {
        let taken = remove_target(&mut doc.inputs, &mut doc.options, target).map_err(AppError::bad_request)?;
        old_files.extend(taken);
        changed = true;
    }
    for (role, files) in new_roles(&inc.inputs) {
        match role {
            "videos" => fresh.extend(append_list(media, &mut doc.inputs.videos, files, "video_").map_err(AppError::internal)?),
            "audios" => fresh.extend(append_list(media, &mut doc.inputs.audios, files, "audio_").map_err(AppError::internal)?),
            _ => {
                old_files.extend(take_role(&mut doc.inputs, role));
                set_role(&mut doc.inputs, role, files.clone());
                fresh.extend(files);
            }
        }
        changed = true;
    }
    if changed || inc.options.is_some() {
        let req = merged_request(&doc, dir, media, &fresh);
        let options = inc.options.clone().unwrap_or_else(|| doc.options.clone());
        doc.options = check_incoming(&req, options).await?;
        changed = true;
    }
    if let Some(name) = &inc.name {
        let name = validate_name(name).map_err(AppError::bad_request)?;
        if name != doc.name {
            doc.name = name;
            changed = true;
        }
    }
    if changed {
        doc.touch();
    }
    Ok(Edit { doc, old_files, fresh })
}

/// PUT /api/projects/{slug} — sửa dự án. Multipart cùng kiểu với POST nhưng
/// mọi phần đều tuỳ chọn: file theo vai trò (`videos`/`audio` → THÊM vào sau
/// file cũ; `bgm`/`subtitle`/`logo`/`font` → thay file cũ), `options` (ghi
/// đè), `name` (đổi tên), `remove=bgm,media/audio_001.wav` (gỡ cả vai trò
/// hoặc đúng một file). Lỗi bất kỳ → dự án giữ nguyên.
pub async fn update_project(
    AxumPath(slug): AxumPath<String>,
    mut multipart: Multipart,
) -> AppResult<Json<ProjectDetail>> {
    let root = projects_dir();
    let _guard = PROJECTS_LOCK.lock().await;
    let stored = read_stored(&root, &slug).map_err(AppError::not_found)?;
    let dir = root.join(&slug);
    let max_gb = projects_max_gb();

    let staging = root.join(format!(".incoming-{}", uuid::Uuid::new_v4().simple()));
    let media = staging.join(MEDIA_DIR);
    let edit = match apply_update(&dir, stored.doc, &mut multipart, &media).await {
        Ok(edit) => edit,
        Err(e) => {
            remove_dir_quiet(&staging).await;
            return Err(e);
        }
    };
    let added = dir_bytes(&staging);
    let freed = media_bytes(&dir, &edit.old_files);
    // Hết chỗ → từ chối (507), file cũ giữ nguyên (chưa xoá gì).
    if let Err(e) = check_capacity(&root, max_gb, added.saturating_sub(freed)) {
        remove_dir_quiet(&staging).await;
        return Err(e.into());
    }
    if let Err(e) = commit_update(&root, &slug, &staging, &dir, &edit.doc, &edit.old_files, &edit.fresh) {
        remove_dir_quiet(&staging).await;
        return Err(AppError::internal(e));
    }
    remove_dir_quiet(&staging).await;
    let stored = read_stored(&root, &slug).map_err(AppError::internal)?;
    Ok(Json(project_detail(&root, &stored)))
}

/// DELETE /api/projects/{slug} — xoá dự án (project.json + media/). Job đang
/// render không bị ảnh hưởng (job làm việc trên bản chép riêng).
pub async fn delete_project(AxumPath(slug): AxumPath<String>) -> AppResult<Json<Value>> {
    let root = projects_dir();
    let _guard = PROJECTS_LOCK.lock().await;
    delete_stored(&root, &slug).map_err(AppError::not_found)?;
    Ok(Json(json!({ "ok": true, "slug": slug })))
}

/// POST /api/projects/{slug}/render — dựng đầu vào từ project.json rồi đi
/// đúng đường của `POST /api/jobs` (kiểm tra → preset → xếp hàng); response
/// giống `POST /api/jobs` thêm khoá `project`. Output vào kho video như thường.
pub async fn render_project(
    State(state): State<AppState>,
    AxumPath(slug): AxumPath<String>,
) -> AppResult<Json<Value>> {
    let root = projects_dir();
    let stored = read_stored(&root, &slug).map_err(AppError::not_found)?;
    let dir = root.join(&slug);
    let issues = stored.doc.validate(&dir);
    if !issues.is_ok() {
        return Err(AppError::bad_request(format!(
            "Dự án thiếu file, không xuất được:\n{}",
            issues.errors.join("\n")
        )));
    }
    let req = stored.doc.to_job_request(&dir);
    let job_id = uuid::Uuid::new_v4();
    let Json(mut resp) = enqueue_export(&state, job_id, &req).await?;
    resp["project"] = json!(slug);
    Ok(Json(resp))
}

/// MIME theo đuôi file cho `GET .../media/{file}`. Loại có thể mang script
/// (svg, html…) hoặc đuôi lạ → tải về dưới dạng octet-stream, không bao giờ
/// render inline.
fn media_mime(name: &str) -> (&'static str, bool) {
    let ext = name.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
    match ext.as_str() {
        "mp4" | "m4v" | "mov" => ("video/mp4", false),
        "webm" => ("video/webm", false),
        "mkv" => ("video/x-matroska", false),
        "avi" => ("video/x-msvideo", false),
        "mp3" => ("audio/mpeg", false),
        "m4a" | "aac" => ("audio/mp4", false),
        "wav" => ("audio/wav", false),
        "ogg" | "oga" | "opus" => ("audio/ogg", false),
        "flac" => ("audio/flac", false),
        "srt" => ("application/x-subrip", false),
        "vtt" => ("text/vtt", false),
        "png" => ("image/png", false),
        "jpg" | "jpeg" => ("image/jpeg", false),
        "webp" => ("image/webp", false),
        "gif" => ("image/gif", false),
        "bmp" => ("image/bmp", false),
        "ttf" => ("font/ttf", false),
        "otf" => ("font/otf", false),
        "woff" => ("font/woff", false),
        "woff2" => ("font/woff2", false),
        _ => ("application/octet-stream", true),
    }
}

/// GET /api/projects/{slug}/media/{file} — tải một file đầu vào của dự án
/// (UI dùng để khôi phục file khi mở dự án). Chỉ nhận tên file an toàn và
/// nằm thật trong `media/` của dự án.
pub async fn project_media(AxumPath((slug, file)): AxumPath<(String, String)>) -> AppResult<Response> {
    let missing = || AppError::not_found("Không tìm thấy file.");
    if !valid_slug(&slug) || !is_safe_media_name(&file) {
        return Err(missing());
    }
    let dir = projects_dir().join(&slug);
    let path = dir.join(MEDIA_DIR).join(&file);
    let meta = tokio::fs::metadata(&path).await.map_err(|_| missing())?;
    // Symlink trong media trỏ ra ngoài dự án → coi như không có.
    if !meta.is_file() || escapes_root(&dir, &path) {
        return Err(missing());
    }
    let (mime, download) = media_mime(&file);
    let handle = tokio::fs::File::open(&path).await.map_err(|_| missing())?;
    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(meta.len()));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    if download {
        if let Ok(v) = HeaderValue::from_str(&crate::naming::content_disposition(true, &file)) {
            headers.insert(header::CONTENT_DISPOSITION, v);
        }
    }
    Ok((headers, Body::from_stream(ReaderStream::new(handle))).into_response())
}

#[cfg(test)]
mod api_tests {
    use super::*;
    use crate::jobs::AudioTrim;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rvm-project-{tag}-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn doi_ten_file_theo_vai_tro() {
        let media = temp_dir("relabel");
        let mut videos = vec![media.join("input_video_000"), media.join("input_video_001")];
        let names = vec!["Đêm Radio.MP4".to_string(), "clip".to_string()];
        std::fs::write(&videos[0], b"a").unwrap();
        std::fs::write(&videos[1], b"b").unwrap();
        let files = rename_list(&media, &mut videos, &names, "video_").unwrap();
        assert_eq!(files[0].path, "media/video_000.mp4");
        assert_eq!(files[0].label.as_deref(), Some("Đêm Radio.MP4"));
        // File không có đuôi hợp lệ → giữ tên không đuôi (ffmpeg sniff nội dung).
        assert_eq!(files[1].path, "media/video_001");
        assert!(media.join("video_000.mp4").is_file());
        assert!(!media.join("input_video_000").exists());

        std::fs::write(media.join("input_bgm.mp3"), b"c").unwrap();
        let mut slot = Some(media.join("input_bgm.mp3"));
        let f = rename_one(&media, &mut slot, "", "bgm").unwrap().unwrap();
        assert_eq!(f.path, "media/bgm.mp3");
        assert!(f.label.is_none());
        std::fs::write(media.join("input_subtitle.srt"), b"1").unwrap();
        let mut srt = Some(media.join("input_subtitle.srt"));
        let f = rename_one(&media, &mut srt, "Tập 1.srt", "subtitle").unwrap().unwrap();
        assert_eq!((f.path.as_str(), f.label.as_deref()), ("media/subtitle.srt", Some("Tập 1.srt")));
        let mut none: Option<PathBuf> = None;
        assert!(rename_one(&media, &mut none, "x", "logo").unwrap().is_none());
        std::fs::remove_dir_all(&media).unwrap();
    }

    #[test]
    fn remove_chi_nhan_muc_hop_le() {
        let extra = vec![
            ("remove".to_string(), "bgm, media/audio_001.wav".to_string()),
            ("remove".to_string(), "bgm".to_string()),
            ("name".to_string(), "Dự án".to_string()),
        ];
        assert_eq!(parse_remove(&extra), vec!["bgm", "media/audio_001.wav"]);
        assert_eq!(parse_remove(&[("remove".to_string(), " , ,".to_string())]), Vec::<String>::new());
        assert_eq!(extra_text(&extra, "name"), Some("Dự án"));
        assert_eq!(extra_text(&extra, "missing"), None);
    }

    #[test]
    fn go_mot_file_audio_sua_chi_so_trim() {
        let mut inputs = ProjectInputs {
            audios: vec![
                InputFile::new(format!("{MEDIA_DIR}/audio_000.wav")),
                InputFile::new(format!("{MEDIA_DIR}/audio_001.mp3")),
                InputFile::new(format!("{MEDIA_DIR}/audio_002.m4a")),
            ],
            bgm: Some(InputFile::new(format!("{MEDIA_DIR}/bgm.mp3"))),
            ..ProjectInputs::default()
        };
        let mut options = JobOptions::default();
        options.audio_trim = vec![
            AudioTrim { index: 0, start: 0.0, end: 3.0 },
            AudioTrim { index: 1, start: 1.0, end: 2.0 },
            AudioTrim { index: 2, start: 0.5, end: 9.0 },
        ];
        // Gỡ theo tên file trần, theo đường dẫn, theo vai trò một file.
        let gone = remove_target(&mut inputs, &mut options, "audio_001.mp3").unwrap();
        assert_eq!(gone[0].path, format!("{MEDIA_DIR}/audio_001.mp3"));
        assert_eq!(inputs.audios.len(), 2);
        assert_eq!(inputs.audios[1].path, format!("{MEDIA_DIR}/audio_002.m4a"));
        let trims: Vec<(usize, f64, f64)> = options.audio_trim.iter().map(|t| (t.index, t.start, t.end)).collect();
        assert_eq!(trims, vec![(0, 0.0, 3.0), (1, 0.5, 9.0)], "trim của file bị gỡ biến mất, mục sau lùi 1 chỉ số");

        let gone = remove_target(&mut inputs, &mut options, "media/audio_000.wav").unwrap();
        assert_eq!(gone.len(), 1);
        assert_eq!(options.audio_trim[0].index, 0, "trim của audio_002 (giờ đứng đầu) về chỉ số 0");
        assert_eq!(remove_target(&mut inputs, &mut options, "bgm").unwrap().len(), 1);
        assert!(inputs.bgm.is_none());
        // Gỡ cả vai trò audios → mọi trim đi theo.
        assert_eq!(remove_target(&mut inputs, &mut options, "audios").unwrap().len(), 1);
        assert!(inputs.audios.is_empty() && options.audio_trim.is_empty());

        let err = remove_target(&mut inputs, &mut options, "audio_009.wav").unwrap_err();
        assert!(err.contains("audio_009.wav") && err.contains("không có trong dự án"), "{err}");
        let err = remove_target(&mut inputs, &mut options, "vai-tro-la").unwrap_err();
        assert!(err.contains("videos, audios, bgm"), "{err}");
    }

    #[test]
    fn them_file_danh_sach_danh_so_tiep() {
        let media = temp_dir("append");
        // File mới sau `read_incoming`: đánh số từ 0 trong thư mục tạm.
        std::fs::write(media.join("audio_000.mp3"), b"a").unwrap();
        std::fs::write(media.join("audio_001"), b"b").unwrap();
        let mut existing = vec![InputFile::new(format!("{MEDIA_DIR}/audio_000.wav"))];
        let added = append_list(
            &media,
            &mut existing,
            vec![InputFile::new(format!("{MEDIA_DIR}/audio_000.mp3")), InputFile::new(format!("{MEDIA_DIR}/audio_001"))],
            "audio_",
        )
        .unwrap();
        let expected = [
            format!("{MEDIA_DIR}/audio_000.wav"),
            format!("{MEDIA_DIR}/audio_001.mp3"),
            format!("{MEDIA_DIR}/audio_002"),
        ];
        assert_eq!(existing.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), expected);
        assert_eq!(added.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), &expected[1..]);
        // Tên đích `audio_001.mp3` không đè lên file mới thứ hai; nội dung đúng file.
        assert_eq!(std::fs::read(media.join("audio_001.mp3")).unwrap(), b"a");
        assert_eq!(std::fs::read(media.join("audio_002")).unwrap(), b"b");
        assert!(!media.join("audio_000.mp3").exists() && !media.join("audio_001").exists());
        std::fs::remove_dir_all(&media).unwrap();
    }

    #[test]
    fn them_nhieu_file_khi_tên_đích_trùng_tên_tạm() {
        // Cũ 1 file, mới 3 file: đích của file 0 là `video_001.mp4` — tên tạm của file 1.
        let media = temp_dir("append-many");
        // Thư mục tạm chỉ có 3 file mới (`video_000..002`); file cũ nằm ở media/ của dự án.
        for (k, data) in [b"0".as_slice(), b"1", b"2"].iter().enumerate() {
            std::fs::write(media.join(format!("video_{k:03}.mp4")), data).unwrap();
        }
        let mut existing = vec![InputFile::new(format!("{MEDIA_DIR}/video_000.mp4"))];
        let files: Vec<InputFile> = (0..3).map(|k| InputFile::new(format!("{MEDIA_DIR}/video_{k:03}.mp4"))).collect();
        append_list(&media, &mut existing, files, "video_").unwrap();
        assert_eq!(existing.len(), 4);
        assert_eq!(existing[0].path, format!("{MEDIA_DIR}/video_000.mp4"));
        for (k, data) in [b"0".as_slice(), b"1", b"2"].iter().enumerate() {
            assert_eq!(std::fs::read(media.join(format!("video_{:03}.mp4", k + 1))).unwrap(), *data, "file mới thứ {k}");
            assert_eq!(existing[k + 1].path, format!("{MEDIA_DIR}/video_{:03}.mp4", k + 1));
        }
        assert_eq!(std::fs::read_dir(&media).unwrap().count(), 3, "không còn tên tạm `.incoming-*`");
        std::fs::remove_dir_all(&media).unwrap();
    }

    #[test]
    fn go_vai_tro_khong_dung_file_ngoai_du_an() {
        let dir = temp_dir("roles");
        std::fs::create_dir_all(dir.join(MEDIA_DIR)).unwrap();
        std::fs::write(dir.join(MEDIA_DIR).join("video_000.mp4"), b"x").unwrap();
        let ext = temp_dir("ext").join("ngoai.mp4");
        std::fs::write(&ext, b"x").unwrap();

        let mut inputs = ProjectInputs {
            videos: vec![InputFile::new(format!("{MEDIA_DIR}/video_000.mp4")), InputFile::new(ext.to_string_lossy())],
            bgm: Some(InputFile::new(format!("{MEDIA_DIR}/bgm.mp3"))),
            ..ProjectInputs::default()
        };
        let taken = take_role(&mut inputs, "videos");
        assert_eq!(taken.len(), 2);
        assert!(inputs.videos.is_empty());
        remove_media_files(&dir, &taken);
        assert!(!dir.join(MEDIA_DIR).join("video_000.mp4").exists());
        assert!(ext.exists());
        assert!(take_role(&mut inputs, "bgm").len() == 1);
        assert!(inputs.bgm.is_none());

        // Chỉ file trong media/ mới bị đụng tới; `..` và file ngoài media → không.
        assert!(media_file_of(&dir, &InputFile::new(format!("{MEDIA_DIR}/../project.json"))).is_none());
        assert!(media_file_of(&dir, &InputFile::new("project.json")).is_none());
        assert_eq!(
            media_file_of(&dir, &InputFile::new(format!("{MEDIA_DIR}/a.mp4"))),
            Some(dir.join(MEDIA_DIR).join("a.mp4"))
        );
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::remove_dir_all(ext.parent().unwrap()).unwrap();
    }

    #[test]
    fn vai_tro_mot_file_thay_file_cu_danh_sach_them_vao_sau() {
        // File mới sau `read_incoming`: danh sách đánh số từ 0 trong thư mục tạm,
        // vai trò một file mang đúng tên vai trò.
        let media = temp_dir("roles-new");
        std::fs::write(media.join("video_000.mp4"), b"v").unwrap();
        std::fs::write(media.join("logo.png"), b"x").unwrap();
        let mut inputs = ProjectInputs {
            videos: vec![InputFile::new(format!("{MEDIA_DIR}/video_000.mp4"))],
            logo: Some(InputFile::new(format!("{MEDIA_DIR}/logo.png"))),
            ..ProjectInputs::default()
        };
        let inc = ProjectInputs {
            videos: vec![InputFile::new(format!("{MEDIA_DIR}/video_000.mp4"))],
            logo: Some(InputFile::new(format!("{MEDIA_DIR}/logo.png"))),
            ..ProjectInputs::default()
        };
        let roles = new_roles(&inc);
        assert_eq!(roles.iter().map(|(r, _)| *r).collect::<Vec<_>>(), vec!["videos", "logo"]);
        let mut old = Vec::new();
        let mut fresh = Vec::new();
        for (role, files) in roles {
            match role {
                "videos" => fresh.extend(append_list(&media, &mut inputs.videos, files, "video_").unwrap()),
                _ => {
                    old.extend(take_role(&mut inputs, role));
                    set_role(&mut inputs, role, files.clone());
                    fresh.extend(files);
                }
            }
        }
        assert_eq!(old.len(), 1, "chỉ logo cũ bị thay");
        assert_eq!(
            inputs.videos.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
            vec!["media/video_000.mp4", "media/video_001.mp4"],
            "video mới thêm vào SAU video cũ"
        );
        assert_eq!(inputs.logo.as_ref().map(|f| f.path.as_str()), Some("media/logo.png"));
        assert_eq!(fresh.len(), 2);
        assert!(media.join("video_001.mp4").is_file());
        assert!(new_roles(&ProjectInputs::default()).is_empty());
        std::fs::remove_dir_all(&media).unwrap();
    }

    #[test]
    fn merged_request_lay_file_moi_trong_thu_muc_tam() {
        let dir = temp_dir("merged");
        std::fs::create_dir_all(dir.join(MEDIA_DIR)).unwrap();
        std::fs::write(dir.join(MEDIA_DIR).join("audio_000.wav"), b"old").unwrap();
        // Bgm cũ vẫn còn trên đĩa; bgm mới (cùng tên) nằm trong thư mục tạm.
        std::fs::write(dir.join(MEDIA_DIR).join("bgm.mp3"), b"old-bgm").unwrap();
        let staging = temp_dir("merged-staging");
        std::fs::write(staging.join("audio_001.wav"), b"new").unwrap();
        std::fs::write(staging.join("bgm.mp3"), b"new-bgm").unwrap();
        let mut doc = Project::new("T");
        doc.inputs.audios = vec![
            InputFile::new(format!("{MEDIA_DIR}/audio_000.wav")),
            InputFile::new(format!("{MEDIA_DIR}/audio_001.wav")),
        ];
        doc.inputs.bgm = Some(InputFile::new(format!("{MEDIA_DIR}/bgm.mp3")));
        let fresh = vec![
            InputFile::new(format!("{MEDIA_DIR}/audio_001.wav")),
            InputFile::new(format!("{MEDIA_DIR}/bgm.mp3")),
        ];
        let req = merged_request(&doc, &dir, &staging, &fresh);
        assert_eq!(
            req.audio_paths,
            vec![dir.join(MEDIA_DIR).join("audio_000.wav"), staging.join("audio_001.wav")]
        );
        assert_eq!(req.uploads.bgm, Some(staging.join("bgm.mp3")), "bgm mới (trùng tên file cũ) được kiểm tra, không phải file cũ");
        // Không có file mới → mọi đường dẫn trỏ vào media/ của dự án.
        let req = merged_request(&doc, &dir, &staging, &[]);
        assert_eq!(req.audio_paths[1], dir.join(MEDIA_DIR).join("audio_001.wav"));
        // File mới chưa có ở đâu (đã bị gỡ khỏi đĩa) → giữ đường dẫn trong dự án để validate báo thiếu.
        std::fs::remove_file(staging.join("audio_001.wav")).unwrap();
        let req = merged_request(&doc, &dir, &staging, &fresh);
        assert_eq!(req.audio_paths[1], dir.join(MEDIA_DIR).join("audio_001.wav"));
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::remove_dir_all(&staging).unwrap();
    }

    #[test]
    fn mime_an_toan_theo_duoi_file() {
        assert_eq!(media_mime("video_000.mp4"), ("video/mp4", false));
        assert_eq!(media_mime("audio_000.mp3"), ("audio/mpeg", false));
        assert_eq!(media_mime("logo.png"), ("image/png", false));
        assert_eq!(media_mime("font.ttf"), ("font/ttf", false));
        assert_eq!(media_mime("subtitle.srt"), ("application/x-subrip", false));
        // Loại có thể mang script / đuôi lạ → chỉ tải về, không render inline.
        assert_eq!(media_mime("x.svg"), ("application/octet-stream", true));
        assert_eq!(media_mime("x.html"), ("application/octet-stream", true));
        assert_eq!(media_mime("audio_000"), ("application/octet-stream", true));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jobs::AudioTrim;
    use crate::textover::FontChoice;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rvm_project_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn touch(p: &Path) {
        std::fs::write(p, b"x").unwrap();
    }

    const PRESETS: &str = r#"[{"id":"tiktok_9x16"},{"id":"custom","custom_width":1080,"custom_height":1080}]"#;

    fn default_options() -> String {
        format!("{{\"presets\": {PRESETS}}}")
    }

    fn doc(inputs: &str, options: &str) -> String {
        format!(
            "{{\"version\":1,\"name\":\"Kênh Radio Đêm\",\
             \"created_at\":\"2026-12-01T00:00:00Z\",\"updated_at\":\"2026-12-05T00:00:00Z\",\
             \"inputs\":{inputs},\"options\":{options}}}"
        )
    }

    /// Thư mục dự án mẫu có đủ mọi loại file trong `media/`.
    fn sample_dir(tag: &str) -> PathBuf {
        let root = tmp(tag);
        let media = root.join("media");
        std::fs::create_dir_all(&media).unwrap();
        for f in ["video_000.mp4", "video_001.mp4", "audio_000.mp3", "bgm.mp3", "sub.srt", "logo.png", "Roboto.ttf"] {
            touch(&media.join(f));
        }
        root
    }

    fn sample_inputs() -> String {
        r#"{"videos":[{"path":"media/video_000.mp4","label":"Quảng cáo.mp4"},{"path":"media/video_001.mp4"}],
           "audios":[{"path":"media/audio_000.mp3","label":"Tập 1.mp3"}],
           "bgm":{"path":"media/bgm.mp3"},"subtitle":{"path":"media/sub.srt"},
           "logo":{"path":"media/logo.png"},"font":{"path":"media/Roboto.ttf"}}"#
            .replace('\n', "")
    }

    // ---------------------------------------------------------------------
    // Schema: đọc / kiểm tra
    // ---------------------------------------------------------------------

    #[test]
    fn doc_hop_le() {
        let root = sample_dir("hop_le");
        let options = format!("{{\"presets\": {PRESETS}, \"output_name\": \"Tập 1\", \"volume\": 80}}");
        let (p, warnings) = parse_project(&doc(&sample_inputs(), &options)).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(p.version, 1);
        assert_eq!(p.name, "Kênh Radio Đêm");
        assert_eq!(p.inputs.videos.len(), 2);
        assert_eq!(p.inputs.videos[0].label.as_deref(), Some("Quảng cáo.mp4"));
        assert_eq!(p.inputs.videos[1].display_name(), "video_001.mp4");
        assert_eq!(p.inputs.audios[0].display_name(), "Tập 1.mp3");
        assert_eq!(p.inputs.bgm.as_ref().map(|f| f.path.as_str()), Some("media/bgm.mp3"));
        assert_eq!(p.inputs.subtitle.as_ref().map(|f| f.path.as_str()), Some("media/sub.srt"));
        assert_eq!(p.inputs.logo.as_ref().map(|f| f.path.as_str()), Some("media/logo.png"));
        assert_eq!(p.inputs.font.as_ref().map(|f| f.path.as_str()), Some("media/Roboto.ttf"));
        assert_eq!(p.options.presets.len(), 2);
        assert_eq!(p.options.output_name.as_deref(), Some("Tập 1"));
        assert_eq!(p.options.audio().volume, 80.0);
        assert_eq!(p.options.audio().fade_out, 0.0, "field không khai nhận giá trị mặc định");
        let issues = p.validate(&root);
        assert!(issues.is_ok(), "{issues:?}");
        assert!(issues.warnings.is_empty(), "{issues:?}");
        // Ghi ra rồi đọc lại được nguyên vẹn (kể cả "Tên sản phẩm").
        let again = Project::parse(&p.to_json()).unwrap().0;
        assert_eq!(again.inputs, p.inputs);
        assert_eq!(again.options.output_name.as_deref(), Some("Tập 1"));
        assert_eq!(again.options.audio().volume, 80.0);
    }

    #[test]
    fn thieu_file_bao_loi_ro() {
        let root = tmp("thieu_file");
        std::fs::create_dir_all(root.join("media")).unwrap();
        touch(&root.join("media/audio_000.mp3"));
        let inputs = r#"{"videos":[{"path":"media/video_000.mp4"}],"audios":[{"path":"media/audio_000.mp3"}]}"#;
        let (p, _) = parse_project(&doc(inputs, &default_options())).unwrap();
        let issues = p.validate(&root);
        assert!(!issues.is_ok());
        assert_eq!(issues.errors.len(), 1, "{issues:?}");
        assert!(issues.errors[0].contains("File video thứ 1"), "{}", issues.errors[0]);
        assert!(issues.errors[0].contains("media/video_000.mp4"), "{}", issues.errors[0]);
        assert!(issues.errors[0].contains("không tồn tại"), "{}", issues.errors[0]);
        // File phụ (logo, nhạc nền…) thiếu cũng bị báo, kèm vai trò.
        let inputs2 = r#"{"audios":[{"path":"media/audio_000.mp3"}],"logo":{"path":"media/logo.png"}}"#;
        let (p2, _) = parse_project(&doc(inputs2, &default_options())).unwrap();
        assert!(p2.validate(&root).errors[0].starts_with("File logo:"), "{:?}", p2.validate(&root).errors);
        // Tạo đủ file còn thiếu → hợp lệ.
        touch(&root.join("media/video_000.mp4"));
        assert!(p.validate(&root).is_ok(), "{:?}", p.validate(&root));
        // Không có audio nào → lỗi.
        let (p3, _) = parse_project(&doc("{}", &default_options())).unwrap();
        assert!(p3.validate(&root).errors.iter().any(|e| e.contains("audio")), "{:?}", p3.validate(&root));
    }

    #[test]
    fn version_la_bi_tu_choi() {
        let err = parse_project(r#"{"version":2,"inputs":{}}"#).unwrap_err();
        assert!(err.contains("Phiên bản dự án 2"), "{err}");
        assert!(err.contains("không được hỗ trợ"), "{err}");
        let err = parse_project(r#"{"version":99,"name":"x"}"#).unwrap_err();
        assert!(err.contains("99"), "{err}");
        // "1" dạng chuỗi → lỗi rõ ràng, không coi là phiên bản 1.
        let err = parse_project(r#"{"version":"1"}"#).unwrap_err();
        assert!(err.contains("\"version\" phải là số nguyên"), "{err}");
        // Thiếu version → coi là phiên bản 1.
        let (p, _) = parse_project("{}").unwrap();
        assert_eq!(p.version, 1);
        assert_eq!(p.name, "");
    }

    #[test]
    fn truong_la_bi_bo_qua_va_canh_bao() {
        let text = r##"{"version":1,"name":"A","foo":1,
            "inputs":{"videos":[{"path":"a.mp4","ten":"x"}],"nhac":{"path":"n.mp3"}},
            "options":{"presets":[{"id":"p1","ten":"q"}],"volume":80,"volume2":1,
                       "split":{"mode":"split","cutz":1},"mix":{"foo":2},
                       "text":{"font":{"kind":"system","family":"Roboto"},
                               "accent_layer":{"color":"#fff","dx":1,"dy":2,"zzz":1},
                               "scenes":[{"content":"a","position":"top","xyz":3}]}}}"##;
        let (p, warnings) = parse_project(text).unwrap();
        let joined = warnings.join("\n");
        for expect in [
            "\"foo\"",
            "inputs.videos[0].ten",
            "inputs.nhac",
            "options.presets[0].ten",
            "options.volume2",
            "options.split.cutz",
            "options.mix.foo",
            "options.text.accent_layer.zzz",
            "options.text.scenes[0].xyz",
        ] {
            assert!(joined.contains(expect), "thiếu cảnh báo cho {expect}:\n{joined}");
        }
        assert_eq!(warnings.len(), 9, "{warnings:?}");
        // Trường hợp lệ vẫn được nhận đủ.
        assert_eq!(p.options.audio().volume, 80.0);
        assert_eq!(p.options.presets[0].id, "p1");
        assert_eq!(p.options.split.mode, "split");
        assert!(matches!(&p.options.text.font, FontChoice::System { family } if family == "Roboto"));
        // Field nội bộ (không nhận từ JSON) cũng được báo là trường lạ.
        let (_, warnings) = parse_project(r#"{"options":{"naming_date":"2026-01-01"}}"#).unwrap();
        assert!(warnings.iter().any(|w| w.contains("options.naming_date")), "{warnings:?}");
    }

    #[test]
    fn khong_canh_bao_truong_hop_le() {
        // Mọi field mà job nhận nhưng bản serialize lại bỏ qua khi rỗng, cùng
        // các struct lồng — không được báo nhầm là trường lạ.
        let text = r#"{"presets":[{"id":"p1","custom_width":null}],
            "volume":80,"fade_out":1,"fast_mode":true,"quality":"high",
            "output_name":null,"audio_trim":[],"split":{"cuts":{"p1":[10,20]}},
            "output_pattern":"{ten}","merge_names":"a.mp4\tA",
            "audio":{"volume":90},
            "text":{"font":{"kind":"upload","id":"Roboto.ttf"},"scenes":[{"content":"a","start_sec":null}]},
            "subtitle":{"font":{"kind":"default"}}}"#;
        let v: Value = serde_json::from_str(text).unwrap();
        let parsed: JobOptions = serde_json::from_value(v.clone()).unwrap();
        let unknown = unknown_options_fields(&v, &parsed);
        assert!(unknown.is_empty(), "{unknown:?}");
        // Có khối `audio` lồng → nó thắng hoàn toàn so với dạng flat.
        assert_eq!(parsed.audio().volume, 90.0, "dạng lồng thắng dạng flat");
        assert_eq!(parsed.audio().fade_out, 0.0, "có khối lồng thì field flat bị bỏ qua");
        // Chỉ có dạng flat (như UI gửi) → đã gộp vào audio.
        let flat: JobOptions = serde_json::from_str(
            r#"{"presets":[],"volume":80,"fade_out":1,"fast_mode":true,"quality":"high"}"#,
        )
        .unwrap();
        assert_eq!(flat.audio().volume, 80.0);
        assert_eq!(flat.audio().fade_out, 1.0);
        assert!(flat.audio().fast_mode && flat.audio().quality == "high");
        // Danh sách "biết nhưng không serialize" không thối rữa: khi có giá
        // trị thì các field đó xuất hiện ở bản serialize (tên field còn tồn tại).
        let populated: JobOptions = serde_json::from_str(
            r#"{"presets":[],"output_name":"x","audio_trim":[{"index":0,"start":0,"end":1}],
               "output_pattern":"{ten}","merge_names":"a\tb","split":{"cuts":{"p1":[1]}}}"#,
        )
        .unwrap();
        let ser = serde_json::to_value(&populated).unwrap();
        for key in ["audio_trim", "output_pattern", "merge_names"] {
            assert!(ser.get(key).is_some(), "field {key} không còn serialize ra JSON");
        }
        assert!(ser["split"].get("cuts").is_some(), "split.cuts không còn serialize ra JSON");
        // `output_name` là ngoại lệ có chủ ý: JobOptions không bao giờ ghi ra
        // (template kênh không lưu tên sản phẩm) — project.json chèn riêng.
        assert!(ser.get("output_name").is_none(), "JobOptions không ghi tên sản phẩm");
        let mut doc = Project::new("Dự án");
        doc.options = populated;
        assert_eq!(doc.to_value()["options"]["output_name"], "x", "project.json giữ tên sản phẩm");
        assert_eq!(doc.to_json(), Project::parse(&doc.to_json()).unwrap().0.to_json(), "ghi ra đọc lại không đổi");
    }

    #[test]
    fn path_traversal_bi_tu_choi() {
        let root = tmp("traversal");
        std::fs::create_dir_all(root.join("media")).unwrap();
        touch(&root.join("media/video_000.mp4"));
        touch(&root.join("media/audio_000.mp3"));
        let outside = tmp("traversal_outside");
        touch(&outside.join("video_000.mp3"));

        for bad in ["../video_000.mp4", "media/../../video_000.mp4", "media/../media/../../../audio_000.mp3"] {
            let inputs = format!(r#"{{"videos":[{{"path":"{bad}"}}],"audios":[{{"path":"media/audio_000.mp3"}}]}}"#);
            let (p, _) = parse_project(&doc(&inputs, &default_options())).unwrap();
            let issues = p.validate(&root);
            assert_eq!(issues.errors.len(), 1, "{bad}: {issues:?}");
            assert!(issues.errors[0].contains("path traversal"), "{bad}: {}", issues.errors[0]);
            // Đầu vào dựng ra không bao giờ trỏ ra ngoài thư mục dự án.
            let req = p.to_job_request(&root);
            assert!(req.video_paths[0].starts_with(&root), "{}", req.video_paths[0].display());
        }
        // `..` nằm gọn trong thư mục dự án vẫn hợp lệ.
        let inputs = r#"{"audios":[{"path":"media/../media/audio_000.mp3"}],"videos":[{"path":"./media/video_000.mp4"}]}"#;
        let (p, _) = parse_project(&doc(inputs, &default_options())).unwrap();
        assert!(p.validate(&root).is_ok(), "{:?}", p.validate(&root));
        assert_eq!(p.to_job_request(&root).audio_paths[0], root.join("media/audio_000.mp3"));
        // Đường dẫn rỗng / không có gì → lỗi rõ ràng.
        let (p, _) = parse_project(&doc(r#"{"audios":[{"path":"  "}]}"#, &default_options())).unwrap();
        assert!(p.validate(&root).errors[0].contains("đường dẫn rỗng"), "{}", p.validate(&root).errors[0]);

        // Đường dẫn tuyệt đối: nhận nhưng cảnh báo.
        let abs = outside.join("video_000.mp3");
        // Dựng JSON bằng serde_json (không format! thủ công): đường dẫn tuyệt đối trên
        // Windows chứa '\' — nhét thẳng vào chuỗi JSON sẽ thành escape không hợp lệ.
        let inputs = serde_json::json!({
            "videos": [{"path": abs.display().to_string()}],
            "audios": [{"path": "media/audio_000.mp3"}],
        })
        .to_string();
        let (p, _) = parse_project(&doc(&inputs, &default_options())).unwrap();
        let issues = p.validate(&root);
        assert!(issues.is_ok(), "{issues:?}");
        assert_eq!(issues.warnings.len(), 1, "{issues:?}");
        assert!(issues.warnings[0].contains("đường dẫn tuyệt đối"), "{}", issues.warnings[0]);
        assert_eq!(p.to_job_request(&root).video_paths[0], abs);

        // Symlink trong media/ trỏ ra ngoài → coi như path traversal.
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&abs, root.join("media/link.mp4")).unwrap();
            let inputs = r#"{"videos":[{"path":"media/link.mp4"}],"audios":[{"path":"media/audio_000.mp3"}]}"#;
            let (p, _) = parse_project(&doc(inputs, &default_options())).unwrap();
            let issues = p.validate(&root);
            assert_eq!(issues.errors.len(), 1, "{issues:?}");
            assert!(issues.errors[0].contains("path traversal"), "{}", issues.errors[0]);
        }
    }

    #[test]
    fn to_job_request_trim_split_mix() {
        let root = sample_dir("request");
        let options = r#"{"presets":[{"id":"tiktok_9x16"},{"id":"custom","custom_width":1080,"custom_height":1920}],
            "audio_trim":[{"index":0,"start":1.5,"end":20.25}],
            "split":{"mode":"split","label_enabled":true,"cuts":{"tiktok_9x16":[12.0]}},
            "mix":{"bgm_volume":30,"ducking":true,"loudnorm":true},
            "text":{"enabled":true,"content":"Xin chào","font":{"kind":"upload","id":"Roboto.ttf"}},
            "output_name":"Tập 1","output_pattern":"{ten} {phan}"}"#;
        let (p, warnings) = parse_project(&doc(&sample_inputs(), options)).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(p.validate(&root).is_ok(), "{:?}", p.validate(&root));
        let req = p.to_job_request(&root);

        // Trim giữ nguyên index/start/end.
        assert_eq!(req.options.audio_trim, vec![AudioTrim { index: 0, start: 1.5, end: 20.25 }]);
        // Split: chế độ chia + điểm cắt tay theo preset.
        assert!(req.options.split.enabled());
        assert!(req.options.split.label_enabled);
        assert_eq!(req.options.split.cuts.get("tiktok_9x16"), Some(&vec![12.0]));
        // Mix: nhạc nền + ducking + loudnorm.
        assert_eq!(req.options.mix.bgm_volume, 30.0);
        assert!(req.options.mix.ducking && req.options.mix.loudnorm);
        assert!(req.options.mix.needed(req.uploads.bgm.is_some()));
        // Phần còn lại của options đi nguyên vào job.
        assert_eq!(req.options.presets.len(), 2);
        assert_eq!(req.options.presets[1].custom_height, Some(1920));
        assert_eq!(req.options.output_name.as_deref(), Some("Tập 1"));
        assert_eq!(req.options.output_pattern.as_deref(), Some("{ten} {phan}"));

        // File: đúng đường dẫn đã giải theo thư mục dự án + đúng tên hiển thị.
        let media = |f: &str| root.join("media").join(f);
        assert_eq!(req.video_paths, vec![media("video_000.mp4"), media("video_001.mp4")]);
        assert_eq!(req.video_names, vec!["Quảng cáo.mp4", "video_001.mp4"]);
        assert_eq!(req.audio_paths, vec![media("audio_000.mp3")]);
        assert_eq!(req.audio_names, vec!["Tập 1.mp3"]);
        assert_eq!(req.uploads.bgm.as_deref(), Some(media("bgm.mp3").as_path()));
        assert_eq!(req.uploads.subtitle.as_deref(), Some(media("sub.srt").as_path()));
        assert_eq!(req.uploads.logo.as_deref(), Some(media("logo.png").as_path()));
        assert_eq!(req.uploads.fonts.get("Roboto.ttf"), Some(&media("Roboto.ttf")));
        // Id font trong options khớp đúng khóa của font trong uploads.
        match &req.options.text.font {
            FontChoice::Upload { id } => assert!(req.uploads.fonts.contains_key(id), "font \"{id}\" thiếu file"),
            other => panic!("font phải là upload, nhận được {other:?}"),
        }
        assert_eq!(req.input_paths().len(), 7);
    }

    #[test]
    fn json_hong_khong_panic() {
        for bad in [
            "",
            "not json",
            "[]",
            "null",
            r#"{"version":1,"inputs":{"videos":"x"}}"#,
            r#"{"version":1,"options":5}"#,
            r#"{"version":1,"options":{"presets":"p1"}}"#,
            r#"{"version":1,"inputs":{"videos":[{"label":"không có path"}]}}"#,
            r#"{"version":1,"inputs":{"audios":[{"path":5}]}}"#,
        ] {
            assert!(parse_project(bad).is_err(), "phải báo lỗi, nhận được: {bad:?}");
        }
    }

    #[test]
    fn output_dir_va_options_mac_dinh() {
        let root = Path::new("/tmp/p");
        let (p, _) = parse_project("{}").unwrap();
        assert_eq!(p.output_dir(root), root.join("out"));
        assert!(p.options.presets.is_empty());
        let (p, _) = parse_project(r#"{"outputs":"xu-at/xuat"}"#).unwrap();
        assert_eq!(p.output_dir(root), root.join("xu-at/xuat"));
        let (p, _) = parse_project(r#"{"outputs":"/var/out"}"#).unwrap();
        assert_eq!(p.output_dir(root), Path::new("/var/out"));
        // Khối options thiếu field: nhận giá trị mặc định, không lỗi cấu trúc.
        let (p, warnings) = parse_project(r#"{"options":{"volume":80}}"#).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(p.options.audio().volume, 80.0);
        assert!(p.options.presets.is_empty());
        // Dự án mới + thời điểm sửa.
        let mut p = Project::new("  Kênh một  ");
        assert_eq!(p.name, "Kênh một");
        assert_eq!(p.version, PROJECT_VERSION);
        assert!(p.created_at.ends_with('Z') && p.updated_at == p.created_at);
        p.updated_at.clear();
        p.touch();
        assert!(!p.updated_at.is_empty());
    }

    // ---------------------------------------------------------------------
    // Kho dự án trên đĩa
    // ---------------------------------------------------------------------

    #[test]
    fn ten_file_media_va_slug_an_toan() {
        for bad in ["", ".", "..", ".git", "a/b", "a\\b", "../../etc/passwd", "a b", "tên.mp4", "a\0b"] {
            assert!(!is_safe_media_name(bad), "phải từ chối: {bad:?}");
        }
        assert!(!is_safe_media_name(&"a".repeat(200)));
        for good in ["video_000.mp4", "audio_001.mp3", "font_Roboto_ttf", "sub.srt", "a-b_c.d", "logo.jpeg"] {
            assert!(is_safe_media_name(good), "phải nhận: {good}");
        }
        assert!(!valid_slug("../x") && !valid_slug("A") && !valid_slug(""));
        assert!(!valid_slug("-a") && !valid_slug("a-"));
        assert!(valid_slug("kenh-radio-dem-2"));

        assert_eq!(slug_base("Kênh Radio Đêm"), "kenh-radio-dem");
        assert_eq!(slug_base("  Radi-o  "), "radi-o");
        assert_eq!(slug_base("###"), "du-an");
        assert_eq!(slug_base("template"), "template");
        assert_eq!(slug_base(&"x".repeat(100)).chars().count(), SLUG_BASE_CHARS);

        assert_eq!(media_name("video_", 0, "mp4"), "video_000.mp4");
        assert_eq!(media_name("audio_", 12, ""), "audio_012");
        assert_eq!(clean_ext("Clip.MP4"), "mp4");
        assert_eq!(clean_ext("archive.tar.gz"), "gz");
        assert_eq!(clean_ext("noext"), "");
        assert_eq!(clean_ext("a."), "");

        assert!(validate_name("   ").is_err());
        assert!(validate_name(&"a".repeat(MAX_NAME_CHARS + 1)).is_err());
        assert!(validate_name("a\nb").is_err());
        assert_eq!(validate_name("  Kênh một ").unwrap(), "Kênh một");
    }

    #[test]
    fn free_slug_trung_ten_them_so_thu_tu() {
        let root = tmp("slug");
        assert_eq!(free_slug(&root, "Kênh Radio Đêm"), "kenh-radio-dem");
        std::fs::create_dir_all(root.join("kenh-radio-dem")).unwrap();
        std::fs::create_dir_all(root.join("kenh-radio-dem-2")).unwrap();
        assert_eq!(free_slug(&root, "Kênh Radio Đêm"), "kenh-radio-dem-3");
        assert!(valid_slug(&free_slug(&root, &"x".repeat(100))), "slug quá dài");
    }

    #[test]
    fn kho_doc_ghi_xoa_va_bo_qua_thu_muc_hong() {
        let root = tmp("kho");
        let mut a = Project::new("Kênh A");
        a.inputs.audios.push(InputFile::new("media/audio_000.mp3"));
        write_stored(&root, "kenh-a", &a).unwrap();
        assert!(root.join("kenh-a").join(PROJECT_FILE).is_file());
        assert!(!root.join("kenh-a").join(".project.json.tmp").exists(), "không để lại file tạm");

        // Thư mục hỏng: chưa có project.json / JSON rác / tên không phải slug.
        std::fs::create_dir_all(root.join("chua-xong")).unwrap();
        std::fs::create_dir_all(root.join("rac")).unwrap();
        std::fs::write(root.join("rac").join(PROJECT_FILE), "{").unwrap();
        std::fs::create_dir_all(root.join("Không hợp lệ")).unwrap();
        std::fs::write(root.join("Không hợp lệ").join(PROJECT_FILE), "{}").unwrap();

        let (items, warnings) = list_stored(&root);
        assert_eq!(items.len(), 1, "{items:?}");
        assert_eq!(items[0].slug, "kenh-a");
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        let read = read_stored(&root, "kenh-a").unwrap();
        assert_eq!(read.doc.name, "Kênh A");
        assert!(read.bytes > 0);

        // Sửa gần nhất đứng trước.
        let mut b = Project::new("Kênh B");
        b.updated_at = "2999-01-01T00:00:00Z".into();
        write_stored(&root, "kenh-b", &b).unwrap();
        let (items, _) = list_stored(&root);
        assert_eq!(items.iter().map(|p| p.slug.as_str()).collect::<Vec<_>>(), vec!["kenh-b", "kenh-a"]);

        // Slug lạ (path traversal) bị từ chối ở mọi hàm, không đụng gì vào đĩa.
        assert!(read_stored(&root, "../kenh-a").is_err());
        assert!(read_stored(&root, "").is_err());
        assert!(delete_stored(&root, "..").is_err());
        assert!(root.join("kenh-a").is_dir(), "slug không hợp lệ không được xoá gì");
        assert!(delete_stored(&root, "kenh-a").is_ok());
        assert!(!root.join("kenh-a").exists());
        assert!(read_stored(&root, "kenh-a").is_err());
    }

    #[test]
    fn gioi_han_kho_tu_choi_khong_tu_xoa() {
        let root = tmp("gioi_han");
        assert!(check_capacity(&root, 10, 5_000_000_000).is_ok());
        // Vượt dung lượng → từ chối, không xoá dữ liệu cũ.
        let mut p1 = Project::new("P1");
        p1.name = "x".repeat(1000);
        write_stored(&root, "p1", &p1).unwrap();
        assert!(check_capacity(&root, 1, 0).is_ok(), "dưới 1 GB thì nhận");
        let err = check_capacity(&root, 1, 1_000_000_000).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("không còn đủ chỗ"), "{msg}");
        assert!(msg.contains("RVM_PROJECTS_MAX_GB"), "{msg}");
        assert!(matches!(err, CapacityError::Quota { .. }), "vượt dung lượng là lỗi quota");
        assert!(root.join("p1").join(PROJECT_FILE).is_file(), "không được tự xoá dự án");
        // Đủ 50 dự án → từ chối tạo mới, kể cả khi thêm 0 byte.
        for i in 0..MAX_PROJECTS {
            write_stored(&root, &format!("p-{i:02}"), &Project::new("x")).unwrap();
        }
        let err = check_capacity(&root, 10, 0).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("50 dự án"), "{msg}");
        assert_eq!(err, CapacityError::ProjectLimit);
        assert_eq!(list_stored(&root).0.len(), MAX_PROJECTS + 1);
    }

    #[test]
    fn loi_kho_du_an_map_sang_ma_http_dung() {
        use axum::http::StatusCode;
        use axum::response::IntoResponse;
        use crate::error::AppError;
        let full = AppError::from(CapacityError::ProjectLimit).into_response();
        assert_eq!(full.status(), StatusCode::CONFLICT);
        let quota = AppError::from(CapacityError::Quota { used: 1, add_bytes: 2, max_gb: 3 }).into_response();
        assert_eq!(quota.status(), StatusCode::INSUFFICIENT_STORAGE);
    }

    #[test]
    fn doc_gioi_han_tu_env() {
        assert_eq!(parse_projects_max_gb(None), (DEFAULT_PROJECTS_MAX_GB, None));
        assert_eq!(parse_projects_max_gb(Some(" 3 ")), (3, None));
        assert_eq!(parse_projects_max_gb(Some("1000")), (1000, None));
        let (gb, warning) = parse_projects_max_gb(Some("0"));
        assert_eq!(gb, DEFAULT_PROJECTS_MAX_GB);
        assert!(warning.unwrap().contains("ngoài khoảng"));
        let (gb, warning) = parse_projects_max_gb(Some("1001"));
        assert_eq!(gb, DEFAULT_PROJECTS_MAX_GB);
        assert!(warning.is_some());
        let (gb, warning) = parse_projects_max_gb(Some("abc"));
        assert_eq!(gb, DEFAULT_PROJECTS_MAX_GB);
        assert!(warning.unwrap().contains("không phải số nguyên"));
        assert_eq!(parse_projects_max_gb(Some("")), (DEFAULT_PROJECTS_MAX_GB, None));
    }
}
