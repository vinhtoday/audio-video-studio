//! Schema `project.json`: hằng số, `InputFile` / `ProjectInputs` / `Project` /
//! `ProjectIssues` và các phương thức dựng — đọc/ghi JSON của `Project`
//! (nguyên văn từ `project.rs`).


use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::jobs::{JobOptions};

use super::parse_project;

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
    /// M3: ảnh nền thẻ tiêu đề dùng chung (`part_title_image`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_title_image: Option<InputFile>,
    /// M3: ảnh thẻ riêng từng phần — khoá "part_image_<index>", giá trị là
    /// tham chiếu tương đối tới file trong `media/`.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub part_images: std::collections::BTreeMap<String, InputFile>,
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
pub(super) const TOP_KEYS: [&str; 7] = ["version", "name", "created_at", "updated_at", "inputs", "options", "outputs"];

/// Mọi field của `inputs` (`videos`, `audios` nhận danh sách; bốn field còn
/// lại nhận đúng một file).
pub(crate) const INPUT_ROLES: [&str; 7] =
    ["videos", "audios", "bgm", "subtitle", "logo", "font", "part_title_image"];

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
}
