//! Kho dự án trên đĩa (`<data>/projects/<slug>/`): giới hạn, slug, tên file
//! an toàn, đọc/ghi/xoá dự án (nguyên văn từ `project.rs`).


use std::path::{Path, PathBuf};

use super::{PROJECT_FILE, Project, parse_project};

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
pub(super) const SLUG_BASE_CHARS: usize = 60;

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
        tracing::warn!(target: "radio_video_merger::project", "{w}");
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

/// Ghi `project.json` của dự án (xem [`write_project_file`]).
pub fn write_stored(root: &Path, slug: &str, doc: &Project) -> std::io::Result<()> {
    let dir = root.join(slug);
    std::fs::create_dir_all(&dir)?;
    write_project_file(&dir.join(PROJECT_FILE), doc)
}

/// Ghi `project.json` tới `path` theo kiểu nguyên vẹn: ghi file tạm cạnh đích,
/// fsync, rồi đổi tên đè lên file cũ (một lượt rename — không bao giờ để lại
/// file nửa vời, kể cả khi hết đĩa hoặc bị tắt giữa chừng). Lỗi → xoá file tạm,
/// file cũ (nếu có) giữ nguyên. Trả lỗi đĩa gốc để caller nhận ra hết chỗ.
pub fn write_project_file(path: &Path, doc: &Project) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = path.with_file_name(format!(".{}.tmp", path.file_name().unwrap_or_default().to_string_lossy()));
    let result = (|| -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(doc.to_json().as_bytes())?;
        f.sync_all()?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    match std::fs::rename(&tmp, path) {
        Ok(()) => {
            // Đưa cả mục lịch thư mục xuống đĩa để lượt rename sống sót mất điện
            // (chỉ có ý nghĩa trên unix; lỗi ở đây không làm hỏng giao dịch).
            #[cfg(unix)]
            if let Ok(d) = std::fs::File::open(path.parent().unwrap_or(Path::new("."))) {
                let _ = d.sync_all();
            }
            Ok(())
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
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
