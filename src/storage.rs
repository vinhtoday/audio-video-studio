//! A3: giới hạn lưu trữ cho kho video đã xuất (library/).
//!
//! Gồm 3 phần tách bạch:
//! 1. **SettingsStore** — đọc/ghi `settings.json` cạnh file chạy; biến môi
//!    trường `RVM_LIBRARY_MAX_GB` / `RVM_LIBRARY_MAX_FILES` ghi đè giá trị
//!    file (ưu tiên cho ops); validate 1–500 GB và 10–5000 file.
//! 2. **Hàm thuần `plan_cleanup`** — quyết định file nào cần xoá để kho về
//!    dưới ngưỡng: cũ nhất trước (mtime), không bao giờ đụng file của job
//!    đang chạy hoặc vừa xuất; file đơn lớn hơn cả giới hạn thì giữ lại và
//!    trả cảnh báo. Thuần để unit test đầy đủ.
//! 3. **Thao tác fs thật** (quét library, xoá) — bọc `spawn_blocking` để
//!    không chặn tokio runtime.

use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Thư mục kho output: dùng jobs::library_dir() (M8: theo thư mục dữ liệu).
/// Giới hạn mặc định của kho (đề mục A3).
pub const DEFAULT_MAX_GB: u64 = 5;
pub const DEFAULT_MAX_FILES: usize = 200;

pub const MIN_GB: u64 = 1;
pub const MAX_GB: u64 = 500;
pub const MIN_FILES: usize = 10;
pub const MAX_FILES: usize = 5000;

/// K2: lựa chọn giới hạn của người dùng cho một nền tảng — lưu trong
/// `settings.json` (không đụng `presets_config.json`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PresetLimitChoice {
    /// id tier trong `tiers` của preset; None = tier mặc định của preset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<String>,
    /// Số giây tuỳ chỉnh (0 = không giới hạn); có giá trị thì thắng tier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_sec: Option<u64>,
}

/// Trần trên của custom_sec — bằng MAX_PRESET_LIMIT_SEC (một ngày).
pub const MAX_CUSTOM_LIMIT_SEC: u64 = crate::presets::MAX_PRESET_LIMIT_SEC;

/// preset_id → lựa chọn giới hạn (BTreeMap để JSON trong file ổn định).
pub type PresetLimits = std::collections::BTreeMap<String, PresetLimitChoice>;

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct LibrarySettings {
    pub max_gb: u64,
    pub max_files: usize,
}

impl Default for LibrarySettings {
    fn default() -> Self {
        Self { max_gb: DEFAULT_MAX_GB, max_files: DEFAULT_MAX_FILES }
    }
}

/// Validate một cặp giới hạn (dùng cho cả PUT API và env override).
/// Trả về Err(thông báo lỗi tiếng Việt) khi sai khoảng.
pub fn validate_settings(max_gb: u64, max_files: usize) -> Result<(), String> {
    if !(MIN_GB..=MAX_GB).contains(&max_gb) {
        return Err(format!("Giới hạn dung lượng phải từ {MIN_GB} đến {MAX_GB} GB."));
    }
    if !(MIN_FILES..=MAX_FILES).contains(&max_files) {
        return Err(format!("Giới hạn số file phải từ {MIN_FILES} đến {MAX_FILES}."));
    }
    Ok(())
}

/// Nơi giữ setting hiện tại — dùng RwLock vì đọc xảy ra mỗi lần render /
/// dọn kho, ghi chỉ khi người dùng sửa qua API.
#[derive(Clone)]
pub struct SettingsStore {
    inner: Arc<tokio::sync::RwLock<LibrarySettings>>,
    /// K2: lựa chọn giới hạn nền tảng — cùng file settings.json, khóa riêng
    /// để đổi một thứ không chặn việc đọc thứ kia.
    limits: Arc<tokio::sync::RwLock<PresetLimits>>,
    /// K3: serialise hai nhánh ghi (kho video / giới hạn nền tảng) — nếu
    /// không, hai request cùng lúc có thể ghi file với giá trị cũ của nhánh
    /// kia rồi cập nhật bộ nhớ theo hai thứ tự khác nhau.
    write_lock: Arc<tokio::sync::Mutex<()>>,
}

impl SettingsStore {
    /// Nạp settings.json + áp env override. File hỏng/thiếu → dùng mặc định
    /// (ghi log, không crash — app phải chạy được).
    pub fn load() -> Self {
        let s = Self::load_from_disk();
        tracing::info!(
            "Giới hạn kho video: {} GB, {} file (mặc định {DEFAULT_MAX_GB} GB / {DEFAULT_MAX_FILES} file)",
            s.max_gb,
            s.max_files
        );
        let limits = Self::read_limits_file(&crate::datadir::settings_path()).unwrap_or_default();
        Self {
            inner: Arc::new(tokio::sync::RwLock::new(s)),
            limits: Arc::new(tokio::sync::RwLock::new(limits)),
            write_lock: Arc::new(tokio::sync::Mutex::new(())),
        }
    }

    /// Bản có đường dẫn để unit test dùng thư mục tạm.
    fn load_from_disk() -> LibrarySettings {
        let mut s = Self::read_file(&crate::datadir::settings_path()).unwrap_or_default();
        // Env override: chỉ áp khi hợp lệ, sai khoảng thì bỏ qua + log.
        if let Ok(v) = std::env::var("RVM_LIBRARY_MAX_GB") {
            match v.parse::<u64>() {
                Ok(gb) if validate_settings(gb, s.max_files).is_ok() => s.max_gb = gb,
                _ => tracing::warn!("RVM_LIBRARY_MAX_GB={v} không hợp lệ (1–500), bỏ qua."),
            }
        }
        if let Ok(v) = std::env::var("RVM_LIBRARY_MAX_FILES") {
            match v.parse::<usize>() {
                Ok(n) if validate_settings(s.max_gb, n).is_ok() => s.max_files = n,
                _ => tracing::warn!("RVM_LIBRARY_MAX_FILES={v} không hợp lệ (10–5000), bỏ qua."),
            }
        }
        s
    }

    /// Đọc settings.json; lỗi parse/thiếu file → None (caller về mặc định).
    fn read_file(path: &Path) -> Option<LibrarySettings> {
        let text = std::fs::read_to_string(path).ok()?;
        let v: serde_json::Value = serde_json::from_str(&text).ok()?;
        let max_gb = v.get("library_max_gb")?.as_u64()?;
        let max_files = v.get("library_max_files")?.as_u64()? as usize;
        validate_settings(max_gb, max_files).ok()?;
        Some(LibrarySettings { max_gb, max_files })
    }

    pub async fn get(&self) -> LibrarySettings {
        *self.inner.read().await
    }

    /// Đọc nhanh từ ngữ cảnh sync (JobStore dùng khi dọn kho). Khóa đọc của
    /// tokio RwLock không chặn lâu (ghi hiếm khi xảy ra) nhưng nếu lock đang
    /// bận ở nhánh write thì fallback về mặc định an toàn.
    pub fn inner_blocking_get(&self) -> LibrarySettings {
        match self.inner.try_read() {
            Ok(g) => *g,
            Err(_) => LibrarySettings::default(),
        }
    }

    /// Ghi giá trị mới (đã validate trước) vào settings.json + bộ nhớ.
    /// Ghi file hỏng (đĩa đầy, quyền) → vẫn cập nhật bộ nhớ nhưng trả Err
    /// để API báo rõ cho người dùng.
    pub async fn set(&self, s: LibrarySettings) -> Result<(), String> {
        // K2: ghi kèm lựa chọn giới hạn nền tảng để không xoá mất khoá đó.
        let _w = self.write_lock.lock().await;
        let limits = self.limits.read().await.clone();
        write_settings(&s, &limits)?;
        *self.inner.write().await = s;
        Ok(())
    }

    /// K2: lựa chọn giới hạn nền tảng hiện có (bản trong bộ nhớ).
    pub async fn get_limits(&self) -> PresetLimits {
        self.limits.read().await.clone()
    }

    /// K2: thay toàn bộ lựa chọn giới hạn nền tảng — ghi file giữ nguyên
    /// phần giới hạn kho. Lỗi đĩa → vẫn cập nhật bộ nhớ nhưng trả Err để API
    /// báo rõ cho người dùng.
    pub async fn set_limits(&self, limits: PresetLimits) -> Result<(), String> {
        let _w = self.write_lock.lock().await;
        let lib = *self.inner.read().await;
        let saved = write_settings(&lib, &limits);
        *self.limits.write().await = limits;
        saved
    }
}

/// Ghi settings.json: giới hạn kho + lựa chọn giới hạn nền tảng (K2) cùng
/// một file — đổi phần nào cũng giữ nguyên phần kia.
fn write_settings(s: &LibrarySettings, limits: &PresetLimits) -> Result<(), String> {
    let json = serde_json::json!({
        "library_max_gb": s.max_gb,
        "library_max_files": s.max_files,
        "preset_limits": limits,
    });
    let text = serde_json::to_string_pretty(&json)
        .map_err(|e| format!("Không tạo JSON settings: {e}"))?;
    // Ghi tạm rồi đổi tên: mất điện / hết đĩa giữa chừng không để lại file
    // settings.json cụt (lúc khởi động sẽ rơi về mặc định và mất giới hạn).
    let path = crate::datadir::settings_path();
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text + "\n")
        .map_err(|e| format!("Không ghi được {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &path)
        .map_err(|e| format!("Không cập nhật được {}: {e}", path.display()))?;
    Ok(())
}

impl SettingsStore {
    /// K2: đọc mục `preset_limits` từ settings.json; mục lạ / sai kiểu bị bỏ
    /// (không làm hỏng phần giới hạn kho). None khi không có / không đọc được.
    fn read_limits_file(path: &Path) -> Option<PresetLimits> {
        let text = std::fs::read_to_string(path).ok()?;
        let v: serde_json::Value = serde_json::from_str(&text).ok()?;
        let raw = v.get("preset_limits")?.as_object()?;
        let mut out = PresetLimits::new();
        for (id, item) in raw {
            let Ok(c) = serde_json::from_value::<PresetLimitChoice>(item.clone()) else { continue };
            if c.custom_sec.is_some_and(|n| n > MAX_CUSTOM_LIMIT_SEC) {
                continue;
            }
            out.insert(id.clone(), c);
        }
        Some(out)
    }
}

// ---------------------------------------------------------------------------
// Hàm thuần: chọn file cần xoá
// ---------------------------------------------------------------------------

/// 1 file trong kho, dạng dữ liệu thô cho hàm thuần.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibFile {
    /// Đường dẫn tuyệt đối/relative đến file (để xoá sau này).
    pub path: PathBuf,
    /// Dung lượng byte.
    pub size: u64,
    /// Thời gian sửa đổi (epoch mili-giây) — nhỏ hơn = cũ hơn.
    pub modified_ms: u64,
    /// ID job sở hữu (tên thư mục cha) — để bảo vệ job đang chạy.
    pub job_id: String,
}

/// Kết quả lập kế hoạch dọn kho.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct CleanupPlan {
    /// Danh sách file cần xoá (đã sắp theo thứ tự xoá: cũ nhất trước).
    pub to_delete: Vec<LibFile>,
    /// Dung lượng giữ lại sau khi xoá (byte).
    pub kept_bytes: u64,
    /// Số file giữ lại sau khi xoá.
    pub kept_files: usize,
    /// Cảnh báo (file đơn lớn hơn giới hạn…), rỗng nếu không có.
    pub warnings: Vec<String>,
}

/// Chọn file cần xoá để kho về dưới BOTH hai ngưỡng.
///
/// Nguyên tắc:
/// - chỉ xét file KHÔNG thuộc `protected_jobs` (job đang chạy / vừa xuất);
/// - xoá CŨ NHẤT trước (mtime nhỏ nhất); các file được bảo vệ vẫn tính vào
///   tổng để quyết định có cần xoá hay không;
/// - nếu 1 file đơn lẻ (sau khi đã bỏ mọi file có thể xoá) vẫn vượt giới
///   hạn dung lượng → GIỮ lại + cảnh báo (không bao giờ tự xoá hết kho);
/// - kho rỗng / đã dưới ngưỡng → không xoá gì.
pub fn plan_cleanup(
    files: &[LibFile],
    max_bytes: u64,
    max_files: usize,
    protected_jobs: &[String],
) -> CleanupPlan {
    let mut plan = CleanupPlan::default();
    if files.is_empty() {
        return plan;
    }

    let mut deletable: Vec<&LibFile> = files
        .iter()
        .filter(|f| !protected_jobs.contains(&f.job_id))
        .collect();
    // Cũ nhất trước: mtime nhỏ nhất được xoá đầu tiên.
    deletable.sort_by_key(|a| a.modified_ms);

    let total_bytes: u64 = files.iter().map(|f| f.size).sum();
    let total_files = files.len();
    let mut cur_bytes = total_bytes;
    let mut cur_files = total_files;

    for f in deletable {
        let over_bytes = cur_bytes > max_bytes;
        let over_files = cur_files > max_files;
        if !over_bytes && !over_files {
            break; // đã dưới cả 2 ngưỡng
        }
        // File đơn lẻ lớn hơn cả giới hạn dung lượng → KHÔNG tự xoá: giữ lại
        // và cảnh báo người dùng (xoá output lớn vì dọn dẹp là mất dữ liệu
        // thật). Ưu tiên xoá các file nhỏ cũ hơn phía sau.
        if f.size > max_bytes {
            continue;
        }
        plan.to_delete.push(f.clone());
        cur_bytes = cur_bytes.saturating_sub(f.size);
        cur_files -= 1;
    }

    // Còn vượt dung lượng → chắc chắn có file đơn quá lớn (hoặc toàn bộ bị
    // bảo vệ). Giữ lại + cảnh báo người dùng tự xử lý.
    if cur_bytes > max_bytes {
        let over_gb = (cur_bytes - max_bytes) as f64 / 1e9;
        plan.warnings.push(format!(
            "Kho còn vượt {over_gb:.2} GB nhưng không thể tự xoá: các file còn lại \
             thuộc job đang chạy hoặc có file đơn lẻ lớn hơn giới hạn. Hãy tăng \
             giới hạn hoặc xoá thủ công."
        ));
    }

    plan.kept_bytes = cur_bytes;
    plan.kept_files = cur_files;
    plan
}

/// Kế hoạch "dọn về X% giới hạn" cho nút Dọn ngay (A3: 70%).
/// Cùng logic chọn file với [plan_cleanup], chỉ khác ngưỡng mục tiêu.
pub fn plan_cleanup_to_ratio(
    files: &[LibFile],
    max_bytes: u64,
    max_files: usize,
    ratio: f64,
    protected_jobs: &[String],
) -> CleanupPlan {
    let target_bytes = ((max_bytes as f64) * ratio) as u64;
    let target_files = ((max_files as f64) * ratio) as usize;
    plan_cleanup(files, target_bytes, target_files, protected_jobs)
}

// ---------------------------------------------------------------------------
// Thao tác fs thật — chạy trong spawn_blocking
// ---------------------------------------------------------------------------

/// Quét library/ thành danh sách [LibFile]. Chạy trong blocking thread.
pub fn scan_library_sync(lib_dir: &Path) -> Vec<LibFile> {
    let mut out = Vec::new();
    let Ok(job_dirs) = std::fs::read_dir(lib_dir) else {
        return out;
    };
    for jd in job_dirs.flatten() {
        if !jd.path().is_dir() {
            continue;
        }
        let job_id = jd.file_name().to_string_lossy().into_owned();
        let Ok(files) = std::fs::read_dir(jd.path()) else {
            continue;
        };
        for f in files.flatten() {
            let p = f.path();
            let Ok(meta) = std::fs::metadata(&p) else { continue };
            if !meta.is_file() {
                continue;
            }
            let modified_ms = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            out.push(LibFile {
                path: p,
                size: meta.len(),
                modified_ms,
                job_id: job_id.clone(),
            });
        }
    }
    out
}

/// Kết quả thực thi dọn kho (để API/UI hiển thị).
#[derive(Debug, Default, serde::Serialize)]
pub struct CleanupResult {
    /// Số file đã xoá.
    pub deleted: usize,
    /// Số byte đã giải phóng.
    pub freed_bytes: u64,
    /// Cảnh báo từ kế hoạch (file đơn quá lớn…).
    pub warnings: Vec<String>,
    /// Dung lượng + số file trong kho SAU khi dọn.
    pub kept_bytes: u64,
    pub kept_files: usize,
}

/// Thực thi 1 kế hoạch dọn kho: xoá file, thu thập kết quả. Blocking.
fn execute_plan_sync(plan: &CleanupPlan) -> CleanupResult {
    let mut res = CleanupResult {
        warnings: plan.warnings.clone(),
        kept_bytes: plan.kept_bytes,
        kept_files: plan.kept_files,
        ..Default::default()
    };
    for f in &plan.to_delete {
        match std::fs::remove_file(&f.path) {
            Ok(()) => {
                res.deleted += 1;
                res.freed_bytes += f.size;
            }
            Err(e) => {
                // File bị khoá/xoá bởi request khác → tiếp tục, không chết.
                tracing::warn!("Không xoá được {}: {e}", f.path.display());
                res.kept_bytes += f.size;
                res.kept_files += 1;
            }
        }
    }
    // Thư mục job rỗng → xoá luôn cho gọn (đồng bộ với library_delete).
    // Làm SAU khi xoá hết file. Windows: file vừa xoá có thể còn trạng thái
    // "delete pending" — remove_file trả Ok nhưng tên vẫn hiện trong mục lục
    // CHO TỚI KHI handle mở (thường là Defender quét file vừa ghi) được thả;
    // đã quan sát trên CI Windows còn hiện lâu hơn 0,4 s. Nếu các mục còn
    // lại đều là file kế hoạch VỪA XOÁ (pending) → chờ thêm (tối đa ~10 s)
    // rồi mới remove_dir; còn có file khác thật sự → dừng ngay để không làm
    // chậm thao tác dọn. Mỗi lượt đọc mục lục ở lệnh riêng để handle ReadDir
    // được thả trước remove_dir (Windows không xoá được thư mục còn handle
    // đọc mở).
    let mut parents: Vec<std::path::PathBuf> = plan
        .to_delete
        .iter()
        .filter_map(|f| f.path.parent().map(|p| p.to_path_buf()))
        .collect();
    parents.sort();
    parents.dedup();
    for dir in parents {
        for _ in 0..100 {
            let con_lai: Vec<std::ffi::OsString> = match std::fs::read_dir(&dir) {
                Ok(rd) => rd.flatten().map(|e| e.file_name()).collect(),
                Err(_) => Vec::new(),
            };
            if con_lai.is_empty() {
                if std::fs::remove_dir(&dir).is_ok() || !dir.exists() {
                    break;
                }
            } else {
                // Chỉ dừng khi còn file THẬT không thuộc kế hoạch. Trên
                // Windows, mục "delete pending" (handle chưa thả) có thể
                // được liệt kê với tên khác thường (kể cả dạng 8.3) nên so
                // tên có thể khớp nhầm thành "file lạ" và thoát sớm — nhưng
                // mở file pending sẽ lỗi, còn file thật thì metadata OK.
                let con_file_that = con_lai.iter().any(|n| {
                    let p = dir.join(n);
                    !plan.to_delete.iter().any(|f| f.path == p) && std::fs::metadata(&p).is_ok()
                });
                if con_file_that {
                    break; // còn file thật không thuộc kế hoạch → thư mục không rỗng
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
    res
}

/// Dọn kho về dưới giới hạn (dùng sau mỗi job xong + lúc khởi động).
/// Toàn bộ fs sync chạy trong `spawn_blocking`.
pub async fn enforce_library_limits(
    settings: LibrarySettings,
    protected_jobs: Vec<String>,
) -> CleanupResult {
    let max_bytes = settings.max_gb * 1_000_000_000;
    let max_files = settings.max_files;
    let result = tokio::task::spawn_blocking(move || {
        let files = scan_library_sync(&crate::jobs::library_dir());
        let plan = plan_cleanup(&files, max_bytes, max_files, &protected_jobs);
        execute_plan_sync(&plan)
    })
    .await
    .unwrap_or_else(|e| {
        tracing::error!("Task dọn kho panic: {e}");
        CleanupResult::default()
    });
    if result.deleted > 0 {
        tracing::info!(
            "Dọn kho: xoá {} file, giải phóng {:.2} GB",
            result.deleted,
            result.freed_bytes as f64 / 1e9
        );
    }
    result
}

/// Dọn kho về `ratio` (0–1) của giới hạn — cho nút "Dọn ngay" (70%).
pub async fn cleanup_library_to_ratio(
    settings: LibrarySettings,
    ratio: f64,
    protected_jobs: Vec<String>,
) -> CleanupResult {
    let max_bytes = settings.max_gb * 1_000_000_000;
    let max_files = settings.max_files;
    tokio::task::spawn_blocking(move || {
        let files = scan_library_sync(&crate::jobs::library_dir());
        let plan = plan_cleanup_to_ratio(&files, max_bytes, max_files, ratio, &protected_jobs);
        execute_plan_sync(&plan)
    })
    .await
    .unwrap_or_else(|e| {
        tracing::error!("Task dọn kho panic: {e}");
        CleanupResult::default()
    })
}

/// Thống kê kho hiện tại (cho API/UI). Blocking chạy trong spawn_blocking.
#[derive(Debug, Default, serde::Serialize)]
pub struct LibraryUsage {
    pub total_bytes: u64,
    pub total_files: usize,
}

pub async fn library_usage() -> LibraryUsage {
    tokio::task::spawn_blocking(|| {
        let files = scan_library_sync(&crate::jobs::library_dir());
        LibraryUsage {
            total_bytes: files.iter().map(|f| f.size).sum(),
            total_files: files.len(),
        }
    })
    .await
    .unwrap_or_default()
}

/// Dung lượng đĩa còn trống tại `path` (byte) — fs4 dùng statvfs trên
/// Linux/macOS và GetDiskFreeSpaceExW trên Windows. `path` có thể chưa được
/// tạo (vd. `library/` trước job đầu tiên) → leo lên tổ tiên gần nhất tồn
/// tại: cùng filesystem nên số chỗ trống không đổi.
pub fn disk_free_bytes(path: &Path) -> std::io::Result<u64> {
    let mut cur = Some(path);
    while let Some(p) = cur {
        if p.exists() {
            return fs4::free_space(p);
        }
        cur = p.parent();
    }
    // Hết tổ tiên (path rỗng/lay hoang) → đo tại thư mục đang chạy.
    fs4::free_space(std::path::Path::new("."))
}

/// Thử tạo một hard link trong `dir` (hai file tạm rồi xoá ngay) — đúng hay sai
/// tùy hệ thống file: NTFS/ext4/APFS có, FAT/exFAT và một số ổ mạng không.
pub fn probe_hard_links(dir: &Path) -> bool {
    let a = dir.join(format!(".rvm-hl-probe-{}", uuid::Uuid::new_v4().simple()));
    let b = dir.join(format!(".rvm-hl-probe-{}", uuid::Uuid::new_v4().simple()));
    let ok = std::fs::write(&a, b"x").is_ok() && std::fs::hard_link(&a, &b).is_ok();
    let _ = std::fs::remove_file(&a);
    let _ = std::fs::remove_file(&b);
    ok
}

/// Thư mục dữ liệu của app có hard link được không — đo MỘT lần rồi nhớ
/// (xem [`probe_hard_links`]). Quyết định kho video lưu output bằng hard link
/// (không tốn thêm đĩa) hay copy, và hệ số an toàn đĩa của hộp ước tính.
/// Thư mục chưa tạo / không ghi được → coi như không (an toàn: dùng copy).
pub fn hard_links_supported() -> bool {
    static CACHE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CACHE.get_or_init(|| {
        let dir = crate::datadir::data_dir();
        std::fs::create_dir_all(&dir).is_ok() && probe_hard_links(&dir)
    })
}

// ---------------------------------------------------------------------------
// Unit tests — hàm thuần
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn f(job: &str, name: &str, size: u64, ms: u64) -> LibFile {
        LibFile {
            path: PathBuf::from(format!("library/{job}/{name}")),
            size,
            modified_ms: ms,
            job_id: job.into(),
        }
    }

    const GB: u64 = 1_000_000_000;

    #[test]
    fn disk_free_leo_to_tien_khi_duong_dan_chua_ton_tai() {
        // `library/` chưa tạo (job đầu trên data dir mới) vẫn phải đo được
        // chỗ trống qua tổ tiên tồn tại — không trả 0 rồi UI tưởng hết chỗ.
        let base = std::env::temp_dir();
        let kid = base.join("chua-tao-nhe_diskfree");
        assert!(!kid.exists());
        let free = disk_free_bytes(&kid).expect("phải đo được qua tổ tiên");
        assert!(free > 0, "sẽ không bao giờ đúng khi đĩa thật trống 0: {free}");
        // Thư mục tồn tại vẫn đo như cũ.
        assert!(disk_free_bytes(&base).unwrap() > 0);
    }

    #[test]
    fn kho_rong_khong_xoa_gi() {
        let plan = plan_cleanup(&[], GB, 10, &[]);
        assert!(plan.to_delete.is_empty());
        assert_eq!(plan.kept_bytes, 0);
        assert_eq!(plan.kept_files, 0);
        assert!(plan.warnings.is_empty());
    }

    #[test]
    fn duoi_nguong_khong_xoa() {
        let files = vec![f("j1", "a.mp4", 100, 1), f("j2", "b.mp4", 200, 2)];
        let plan = plan_cleanup(&files, GB, 10, &[]);
        assert!(plan.to_delete.is_empty());
        assert_eq!(plan.kept_files, 2);
    }

    #[test]
    fn vuot_dung_luong_xoa_cu_nhat_truoc() {
        let files = vec![
            f("j1", "moi.mp4", 3 * GB, 3000), // mới nhất
            f("j2", "cu.mp4", 2 * GB, 1000),  // cũ nhất
            f("j3", "giua.mp4", 2 * GB, 2000),
        ];
        // Limit 5 GB, tổng 7 GB → cần xoá. Cũ nhất (2GB) ra đi trước → còn 5GB
        // (== ngưỡng, không "vượt") → dừng.
        let plan = plan_cleanup(&files, 5 * GB, 200, &[]);
        assert_eq!(plan.to_delete.len(), 1);
        assert_eq!(plan.to_delete[0].path, PathBuf::from("library/j2/cu.mp4"));
        assert_eq!(plan.kept_bytes, 5 * GB);
        assert!(plan.warnings.is_empty());
    }

    #[test]
    fn vuot_dung_luong_xoa_den_khi_du() {
        let files = vec![
            f("j1", "a.mp4", 2 * GB, 5000),
            f("j2", "b.mp4", 2 * GB, 100),
            f("j3", "c.mp4", 2 * GB, 200),
            f("j4", "d.mp4", 2 * GB, 300),
        ];
        // Tổng 8 GB, limit 5 GB → xoá cũ nhất đến khi còn ≤5: b, c (còn 4 GB).
        let plan = plan_cleanup(&files, 5 * GB, 200, &[]);
        let names: Vec<_> = plan.to_delete.iter().map(|x| x.path.clone()).collect();
        assert_eq!(
            names,
            vec![PathBuf::from("library/j2/b.mp4"), PathBuf::from("library/j3/c.mp4")]
        );
        assert_eq!(plan.kept_bytes, 4 * GB);
    }

    #[test]
    fn vuot_so_file() {
        // Dung lượng thấp nhưng 5 file > limit 3 file → xoá 2 cũ nhất.
        let files = vec![
            f("j1", "1.mp4", 10, 5),
            f("j2", "2.mp4", 10, 1),
            f("j3", "3.mp4", 10, 4),
            f("j4", "4.mp4", 10, 2),
            f("j5", "5.mp4", 10, 3),
        ];
        let plan = plan_cleanup(&files, GB, 3, &[]);
        assert_eq!(plan.to_delete.len(), 2);
        // Thứ tự xoá theo mtime tăng dần: 2.mp4 (1), 4.mp4 (2).
        assert_eq!(plan.to_delete[0].path, PathBuf::from("library/j2/2.mp4"));
        assert_eq!(plan.to_delete[1].path, PathBuf::from("library/j4/4.mp4"));
        assert_eq!(plan.kept_files, 3);
    }

    #[test]
    fn bao_ve_job_dang_chay() {
        let files = vec![
            f("dang-chay", "vua-xuat.mp4", 4 * GB, 9000), // mới nhất, đang chạy
            f("j2", "cu.mp4", 4 * GB, 100),
        ];
        // Limit 5 GB, tổng 8 GB. File cũ nhất thuộc j2 → xoá được, nhưng sau
        // khi xoá vẫn còn 4 GB ≤ 5 GB → đạt. Dù sao file j2 cũ hơn nên bị xoá
        // trước; job đang chạy KHÔNG bao giờ nằm trong to_delete.
        let plan = plan_cleanup(&files, 5 * GB, 200, &["dang-chay".into()]);
        assert_eq!(plan.to_delete.len(), 1);
        assert_eq!(plan.to_delete[0].path, PathBuf::from("library/j2/cu.mp4"));

        // Ngược lại: chỉ có file của job đang chạy → không xoá gì + cảnh báo.
        let only = vec![f("dang-chay", "vua-xuat.mp4", 8 * GB, 9000)];
        let plan = plan_cleanup(&only, 5 * GB, 200, &["dang-chay".into()]);
        assert!(plan.to_delete.is_empty());
        assert_eq!(plan.kept_bytes, 8 * GB);
        assert_eq!(plan.warnings.len(), 1);
    }

    #[test]
    fn file_don_qua_lon_giu_lai_va_canh_bao() {
        // 1 file 8 GB, limit 5 GB → không file nào khác để xoá → giữ + cảnh báo.
        let files = vec![
            f("j1", "lon.mp4", 8 * GB, 100),
            f("j2", "nho.mp4", GB, 50), // cũ hơn, xoá được
        ];
        let plan = plan_cleanup(&files, 5 * GB, 200, &[]);
        // Xoá file nhỏ cũ nhất trước, nhưng vẫn còn 8 GB > 5 GB → cảnh báo.
        assert_eq!(plan.to_delete.len(), 1);
        assert_eq!(plan.kept_bytes, 8 * GB);
        assert_eq!(plan.warnings.len(), 1);
        assert!(plan.warnings[0].contains("không thể tự xoá"));
    }

    #[test]
    fn vuot_ca_hai_ngang_mot_luc() {
        // 4 file × 2 GB (tổng 8 GB > 5 GB) và limit 3 file → phải giải quyết
        // cả hai: xoá cũ nhất 1 file là vừa đủ cả dung lượng (6→? ) — kiểm
        // từng bước: sau 1 file xoá còn 3 file (đúng ngưỡng file) nhưng 6 GB
        // vẫn vượt → xoá tiếp file cũ thứ hai → 4 GB, 2 file.
        let files = vec![
            f("j1", "a.mp4", 2 * GB, 400),
            f("j2", "b.mp4", 2 * GB, 100),
            f("j3", "c.mp4", 2 * GB, 200),
            f("j4", "d.mp4", 2 * GB, 300),
        ];
        let plan = plan_cleanup(&files, 5 * GB, 3, &[]);
        assert_eq!(plan.to_delete.len(), 2);
        assert_eq!(plan.kept_files, 2);
        assert_eq!(plan.kept_bytes, 4 * GB);
    }

    #[test]
    fn don_ve_70_phan_tram() {
        let files = vec![
            f("j1", "a.mp4", 2 * GB, 100),
            f("j2", "b.mp4", 2 * GB, 200),
            f("j3", "c.mp4", 2 * GB, 300),
            f("j4", "d.mp4", 2 * GB, 400),
        ];
        // Limit 5 GB → mục tiêu 70% = 3.5 GB → xoá cũ nhất đến ≤3.5 GB:
        // a (còn 6), b (còn 4)... 4 vẫn > 3.5 → xoá nốt c → còn 2 GB.
        let plan = plan_cleanup_to_ratio(&files, 5 * GB, 200, 0.7, &[]);
        assert_eq!(plan.to_delete.len(), 3);
        assert_eq!(plan.kept_bytes, 2 * GB);
        assert_eq!(plan.kept_files, 1);
        // File MỚI NHẤT (d.mp4, mtime 400) luôn được giữ; 3 file cũ bị xoá
        // theo thứ tự tuổi tăng dần.
        assert!(plan.to_delete.iter().all(|x| !x.path.ends_with("d.mp4")));
        assert_eq!(plan.to_delete[0].path, PathBuf::from("library/j1/a.mp4"));
    }

    // ---- settings -----------------------------------------------------------

    #[test]
    fn validate_khoang_gia_tri() {
        assert!(validate_settings(1, 10).is_ok());
        assert!(validate_settings(500, 5000).is_ok());
        assert!(validate_settings(5, 200).is_ok());
        assert!(validate_settings(0, 200).is_err()); // GB dưới 1
        assert!(validate_settings(501, 200).is_err()); // GB trên 500
        assert!(validate_settings(5, 9).is_err()); // file dưới 10
        assert!(validate_settings(5, 5001).is_err()); // file trên 5000
    }

    #[test]
    fn read_file_settings() {
        let dir = std::env::temp_dir().join(format!("rvm_test_settings_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");

        // Hợp lệ.
        std::fs::write(&path, r#"{"library_max_gb": 10, "library_max_files": 50}"#).unwrap();
        let s = SettingsStore::read_file(&path).unwrap();
        assert_eq!((s.max_gb, s.max_files), (10, 50));

        // Thiếu field / sai kiểu / JSON hỏng / ngoài khoảng → None.
        std::fs::write(&path, r#"{"library_max_gb": 10}"#).unwrap();
        assert!(SettingsStore::read_file(&path).is_none());
        std::fs::write(&path, "not json").unwrap();
        assert!(SettingsStore::read_file(&path).is_none());
        std::fs::write(&path, r#"{"library_max_gb": 9999, "library_max_files": 50}"#).unwrap();
        assert!(SettingsStore::read_file(&path).is_none());
        assert!(SettingsStore::read_file(&dir.join("khong-ton-tai.json")).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn scan_va_execute_trong_thu_muc_tam() {
        // Quét thật file tạm rồi thực thi kế hoạch xoá (integration thuần fs).
        let dir = std::env::temp_dir().join(format!("rvm_test_lib_{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(dir.join("j_old")).unwrap();
        std::fs::create_dir_all(dir.join("j_new")).unwrap();
        // 2 file "cũ" 1.5 KB + 1 file "mới" 1.5 KB (dung lượng nhỏ nhưng dùng
        // ngưỡng byte thấp để ép vượt).
        std::fs::write(dir.join("j_old/a.bin"), vec![0u8; 1500]).unwrap();
        std::fs::write(dir.join("j_old/b.bin"), vec![0u8; 1500]).unwrap();
        std::fs::write(dir.join("j_new/c.bin"), vec![0u8; 1500]).unwrap();
        // j_old cũ hơn j_new 1–2 giờ. PHẢI mở với quyền WRITE để set_modified
        // hoạt động trên Windows (handle read-only không đủ quyền SetFileTime;
        // trước đây .ok() nuốt lỗi → mtime không đổi → plan_cleanup chọn sai
        // file — xoá c.bin mới thay vì b.bin cũ — test đỏ ngẫu nhiên trên CI
        // Windows). Mỗi file một mtime RIÊNG để không phụ thuộc thứ tự sắp
        // của std::sort khi mtime bằng nhau. Sau đó đọc lại để khẳng định
        // mtime thật sự đã được set (fail ngay tại setup với thông điệp rõ).
        let gio = std::time::Duration::from_secs(3600);
        let now = std::time::SystemTime::now();
        let set_mtime = |p: &std::path::Path, t: std::time::SystemTime| {
            std::fs::OpenOptions::new()
                .write(true)
                .open(p)
                .unwrap()
                .set_modified(t)
                .expect("set_modified phải thành công (Windows cần handle có quyền write)");
        };
        set_mtime(&dir.join("j_old/a.bin"), now - 2 * gio);
        set_mtime(&dir.join("j_old/b.bin"), now - gio);
        for (p, moc) in [
            (dir.join("j_old/a.bin"), now - gio - gio / 2),
            (dir.join("j_old/b.bin"), now - gio / 2),
        ] {
            let m = std::fs::metadata(&p).unwrap().modified().unwrap();
            assert!(
                m < moc,
                "mtime của {} không được set như chủ ý ({m:?} ≥ {moc:?})",
                p.display()
            );
        }

        let files = scan_library_sync(&dir);
        assert_eq!(files.len(), 3);
        let plan = plan_cleanup(&files, 2000, 10, &[]); // limit 2000 byte
        let res = execute_plan_sync(&plan);
        // 2 file cũ (3000 byte) bị xoá, còn file mới 1500 ≤ 2000.
        assert_eq!(res.deleted, 2);
        if dir.join("j_old").exists() {
            // In chi tiết từng mục còn lại (tên, có thuộc kế hoạch không,
            // metadata có mở được không) + danh sách đường dẫn kế hoạch —
            // để log CI cho thấy nguyên nhân nếu vẫn hỏng trên nền tảng nào.
            let con_lai: Vec<String> = std::fs::read_dir(dir.join("j_old"))
                .map(|rd| {
                    rd.map(|e| e.unwrap())
                        .map(|e| {
                            let p = e.path();
                            format!(
                                "{:?} (thuộc kế hoạch: {}, metadata: {:?})",
                                e.file_name(),
                                plan.to_delete.iter().any(|f| f.path == p),
                                std::fs::metadata(&p).is_ok()
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            let ds_duong_dan: Vec<_> = plan.to_delete.iter().map(|f| f.path.display().to_string()).collect();
            panic!(
                "j_old chưa bị dọn — còn {con_lai:?}; kế hoạch xoá: {ds_duong_dan:?}; kết quả: {res:?}"
            );
        }
        assert!(dir.join("j_new/c.bin").exists());
        // Sau dọn: chỉ còn 1 file.
        assert_eq!(scan_library_sync(&dir).len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }
}
