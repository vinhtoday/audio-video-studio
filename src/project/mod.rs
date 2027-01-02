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

mod schema;
mod store;
mod validate;

#[cfg(test)]
mod test_support;

#[cfg(test)]
mod schema_tests;

#[cfg(test)]
mod store_tests;

pub use schema::{PROJECT_VERSION, PROJECT_FILE, MEDIA_DIR, InputFile, ProjectInputs, Project, ProjectIssues};
#[allow(unused_imports)]
pub use schema::{DEFAULT_OUTPUTS, now_iso};
use schema::TOP_KEYS;
pub(crate) use schema::INPUT_ROLES;
pub use validate::parse_project;
#[cfg(test)]
use validate::unknown_options_fields;
pub(crate) use validate::{inside_path, escapes_root};
pub use store::{
    MAX_PROJECTS,
    PROJECTS_LOCK,
    parse_projects_max_gb,
    projects_max_gb,
    projects_dir,
    valid_slug,
    free_slug,
    validate_name,
    is_safe_media_name,
    clean_ext,
    media_name,
    dir_bytes,
    StoredProject,
    read_stored,
    list_stored,
    write_stored,
    write_project_file,
    delete_stored,
    check_capacity,
};
#[allow(unused_imports)]
pub use store::{DEFAULT_PROJECTS_MAX_GB, MAX_PROJECTS_GB_CAP, MAX_NAME_CHARS, slug_base, CapacityError};
#[cfg(test)]
use store::SLUG_BASE_CHARS;

#[cfg(test)]
use test_support::{PRESETS, default_options, doc, sample_dir, sample_inputs, tmp, touch};

#[allow(unused_imports)]
pub use crate::routes::{MediaFile, ProjectDetail, project_detail};
pub use crate::routes::{
    create_project,
    delete_project,
    get_project,
    list_projects,
    project_media,
    render_project,
    update_project,
};
