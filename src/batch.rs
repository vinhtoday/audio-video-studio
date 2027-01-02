//! K5: lô dự án trên web (Batch Dashboard) — chọn nhiều dự án, xếp hàng render
//! lần lượt qua hàng đợi có sẵn (`RVM_MAX_JOBS`), theo dõi tiến độ trực tiếp,
//! huỷ cả lô, và tiếp tục phần chưa xong sau khi app bị tắt / khởi động lại.
//!
//! Trạng thái lô nằm trong `<data>/batches.json` (ghi nguyên vẹn) để mở lại app
//! vẫn thấy lô nào đã xong, lô nào bị gián đoạn để bấm "Tiếp tục". Trạng thái
//! trực tiếp (đang chạy / tiến độ) luôn tính từ job trong `JobStore`; trạng
//! thái đã lưu chỉ dùng khi job không còn (sau khi khởi động lại).

use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::{AppError, AppResult};
use crate::jobs::JobStatus;
use crate::project::now_iso;
use crate::routes::AppState;

/// Số lô giữ lại trong `batches.json` (cũ nhất bị xoá khi vượt).
pub const MAX_BATCHES: usize = 50;
/// Trần số dự án trong một lô (= số dự án tối đa của kho).
pub const MAX_PROJECTS_PER_BATCH: usize = 50;

/// Trạng thái đã lưu của một dự án trong lô.
pub const STATUS_QUEUED: &str = "queued";
pub const STATUS_RUNNING: &str = "running";
pub const STATUS_DONE: &str = "done";
pub const STATUS_ERROR: &str = "error";
pub const STATUS_CANCELLED: &str = "cancelled";
/// Job của lần chạy trước không còn (app khởi động lại giữa chừng).
pub const STATUS_INTERRUPTED: &str = "interrupted";

/// Một dự án trong lô.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BatchProject {
    pub slug: String,
    /// Id của các job (mỗi biến thể ghép một job) của lần xếp hàng gần nhất.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub job_ids: Vec<String>,
    /// Trạng thái đã lưu — `queued` | `running` | `done` | `error` | `cancelled` | `interrupted`.
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl BatchProject {
    pub fn new(slug: &str) -> Self {
        Self { slug: slug.to_string(), job_ids: Vec::new(), status: STATUS_QUEUED.to_string(), error: None }
    }

    pub fn is_live(&self) -> bool {
        matches!(self.status.as_str(), STATUS_QUEUED | STATUS_RUNNING)
    }
}

/// Một lô: danh sách dự án + tuỳ chọn preset ghi đè (None = preset từng dự án).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Batch {
    pub id: String,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presets: Option<Vec<String>>,
    pub projects: Vec<BatchProject>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Stored {
    version: u32,
    batches: Vec<Batch>,
}

/// Kho lô: trong bộ nhớ + file `batches.json`. `path = None` (CLI headless,
/// unit test) → chỉ trong bộ nhớ, không ghi.
#[derive(Clone)]
pub struct BatchRegistry {
    batches: Arc<tokio::sync::Mutex<Vec<Batch>>>,
    path: Option<PathBuf>,
}

impl BatchRegistry {
    /// Đọc `<data>/batches.json`; thiếu / hỏng → rỗng. Dự án của lần chạy
    /// trước còn "đang chạy" nhưng job không còn → đánh dấu `interrupted`.
    pub fn load(path: PathBuf) -> Self {
        let mut stored: Stored = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .filter(|s: &Stored| s.version == 1)
            .unwrap_or_default();
        for b in &mut stored.batches {
            for p in &mut b.projects {
                if p.is_live() {
                    p.status = STATUS_INTERRUPTED.to_string();
                }
            }
        }
        Self { batches: Arc::new(tokio::sync::Mutex::new(stored.batches)), path: Some(path) }
    }

    /// Chỉ trong bộ nhớ (CLI headless, unit test).
    pub fn detached() -> Self {
        Self { batches: Arc::new(tokio::sync::Mutex::new(Vec::new())), path: None }
    }

    fn persist(batches: &[Batch], path: Option<&PathBuf>) {
        let Some(path) = path else { return };
        use std::io::Write;
        let tmp = path.with_extension("json.tmp");
        let result = (|| -> std::io::Result<()> {
            let mut f = std::fs::File::create(&tmp)?;
            // Danh sách mới nhất trước → giữ MAX_BATCHES mục đầu.
            let kept: Vec<Batch> = batches.iter().take(MAX_BATCHES).cloned().collect();
            f.write_all(serde_json::to_string_pretty(&Stored { version: 1, batches: kept })
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?
                .as_bytes())?;
            f.sync_all()?;
            Ok(())
        })();
        if result.is_ok() && std::fs::rename(&tmp, path).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }

    pub async fn list(&self) -> Vec<Batch> {
        self.batches.lock().await.clone()
    }

    pub async fn get(&self, id: &str) -> Option<Batch> {
        self.batches.lock().await.iter().find(|b| b.id == id).cloned()
    }

    /// Thêm lô mới (id mới) rồi lưu.
    pub async fn insert(&self, mut batch: Batch) -> Batch {
        batch.id = uuid::Uuid::new_v4().simple().to_string();
        batch.created_at = now_iso();
        let mut guard = self.batches.lock().await;
        guard.insert(0, batch.clone());
        if guard.len() > MAX_BATCHES {
            guard.truncate(MAX_BATCHES);
        }
        Self::persist(&guard, self.path.as_ref());
        batch
    }

    /// Sửa một lô TRONG KHOÁ rồi lưu; trả kết quả của `f` (đọc-ghi một lượt
    /// nguyên vẹn — vd. "lấy dự án chưa xong rồi đánh dấu đã xếp lại").
    pub async fn update<R, F: FnOnce(&mut Batch) -> R>(&self, id: &str, f: F) -> Option<R> {
        let mut guard = self.batches.lock().await;
        let b = guard.iter_mut().find(|b| b.id == id)?;
        let out = f(b);
        Self::persist(&guard, self.path.as_ref());
        Some(out)
    }

    pub async fn remove(&self, id: &str) -> Option<Batch> {
        let mut guard = self.batches.lock().await;
        let pos = guard.iter().position(|b| b.id == id)?;
        let b = guard.remove(pos);
        Self::persist(&guard, self.path.as_ref());
        Some(b)
    }

    /// Huỷ mọi job đang chạy / đang chờ của lô. Trả về số job đã huỷ.
    pub async fn cancel(&self, id: &str, store: &crate::jobs::JobStore) -> AppResult<usize> {
        let batch = self.get(id).await.ok_or_else(|| AppError::not_found("Không tìm thấy lô."))?;
        let mut cancelled = 0;
        for p in &batch.projects {
            for jid in &p.job_ids {
                if let Ok(uuid) = uuid::Uuid::parse_str(jid) {
                    if store.cancel(&uuid).await {
                        cancelled += 1;
                    }
                }
            }
        }
        Ok(cancelled)
    }

    /// Trạng thái trực tiếp của lô: mọi dự án kèm tiến độ, đếm theo trạng
    /// thái. Dự án có job trong store → tính từ job (đang chạy / xong); job
    /// không còn (app khởi động lại) → trạng thái đã lưu. Trạng thái kết thúc
    /// được ghi lại vào file để lần mở sau không cần job nữa.
    pub async fn view(&self, id: &str, state: &AppState) -> Option<Value> {
        let batch = self.get(id).await?;
        let root = crate::project::projects_dir();
        let mut projects: Vec<Value> = Vec::with_capacity(batch.projects.len());
        let mut counts: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
        let mut progress_sum = 0.0;
        let mut changes: Vec<(String, String, Option<String>)> = Vec::new();
        for p in &batch.projects {
            let name = crate::project::read_stored(&root, &p.slug).map(|s| s.doc.name).unwrap_or_else(|_| p.slug.clone());
            let (status, progress, done, total, error) = live_view(p, &state.store).await;
            // Dự án vừa được đánh dấu "đang xếp hàng lại" (chưa có job mới) → tạm coi là
            // gián đoạn trên UI nhưng KHÔNG ghi lại, để lượt poll không làm nó hiện là
            // "chưa xong" trong lúc request Tiếp tục đang chạy (bấm đúp sẽ xếp trùng).
            let enqueuing = p.job_ids.is_empty() && p.status == STATUS_QUEUED;
            if !enqueuing && (status != p.status || error != p.error) {
                changes.push((p.slug.clone(), status.to_string(), error.clone()));
            }
            *counts.entry(status).or_insert(0) += 1;
            progress_sum += progress;
            projects.push(json!({
                "slug": p.slug, "name": name, "job_ids": p.job_ids, "status": status,
                "progress": progress, "done_count": done, "total_count": total, "error": error,
            }));
        }
        if !changes.is_empty() {
            self.update(id, |b| {
                for (slug, status, error) in changes {
                    if let Some(p) = b.projects.iter_mut().find(|p| p.slug == slug) {
                        p.status = status;
                        p.error = error;
                    }
                }
            })
            .await;
        }
        let total = batch.projects.len();
        Some(json!({
            "id": batch.id, "created_at": batch.created_at, "presets": batch.presets,
            "projects": projects,
            "total": total,
            "done": counts.get(STATUS_DONE).copied().unwrap_or(0),
            "failed": counts.get(STATUS_ERROR).copied().unwrap_or(0),
            "cancelled": counts.get(STATUS_CANCELLED).copied().unwrap_or(0),
            "interrupted": counts.get(STATUS_INTERRUPTED).copied().unwrap_or(0),
            "queued": counts.get(STATUS_QUEUED).copied().unwrap_or(0),
            "running": counts.get(STATUS_RUNNING).copied().unwrap_or(0),
            "progress": if total == 0 { 0.0 } else { progress_sum / total as f64 },
        }))
    }

    /// Danh sách lô (mới nhất trước) kèm tóm tắt đếm theo trạng thái đã lưu
    /// (không cần job — nhẹ, dùng cho danh sách).
    pub async fn summary(&self, store: &crate::jobs::JobStore) -> Vec<Value> {
        let batches = self.list().await;
        let mut out = Vec::with_capacity(batches.len());
        for b in batches {
            let mut c: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
            let mut progress_sum = 0.0;
            for p in &b.projects {
                let (status, progress, _, _, _) = live_view(p, store).await;
                *c.entry(status.to_string()).or_insert(0) += 1;
                progress_sum += progress;
            }
            let n = b.projects.len().max(1);
            out.push(json!({
                "id": b.id, "created_at": b.created_at, "presets": b.presets, "total": b.projects.len(),
                "name": b.projects.first().map(|p| p.slug.clone()).unwrap_or_default(),
                "done": c.get(STATUS_DONE).copied().unwrap_or(0),
                "failed": c.get(STATUS_ERROR).copied().unwrap_or(0),
                "cancelled": c.get(STATUS_CANCELLED).copied().unwrap_or(0),
                "interrupted": c.get(STATUS_INTERRUPTED).copied().unwrap_or(0),
                "queued": c.get(STATUS_QUEUED).copied().unwrap_or(0),
                "running": c.get(STATUS_RUNNING).copied().unwrap_or(0),
                "progress": progress_sum / n as f64,
            }));
        }
        out
    }
}

/// Trạng thái trực tiếp của một dự án trong lô: từ job trong store (đang chạy
/// / đã xong) hoặc trạng thái đã lưu (job không còn sau khi app khởi động lại).
/// Trả (trạng thái, tiến độ 0–100, số job con xong, tổng job con, lỗi).
async fn live_view(p: &BatchProject, store: &crate::jobs::JobStore) -> (&'static str, f64, usize, usize, Option<String>) {
    let mut statuses = Vec::new();
    for jid in &p.job_ids {
        if let Ok(uuid) = uuid::Uuid::parse_str(jid) {
            if let Some(s) = store.get_status(&uuid).await {
                statuses.push(s);
            }
        }
    }
    if statuses.is_empty() {
        // Không còn job nào trong store (sau khi khởi động lại hoặc job bị xoá
        // tay): dự án chưa kết thúc → gián đoạn; đã kết thúc → giữ trạng thái.
        let status = if p.is_live() { STATUS_INTERRUPTED } else { persisted_status(&p.status) };
        return (status, if status == STATUS_DONE { 100.0 } else { 0.0 }, 0, 0, p.error.clone());
    }
    let total: usize = statuses.iter().map(|s| s.total_count).sum();
    let done: usize = statuses.iter().filter(|s| s.status == JobStatus::Done).map(|s| s.total_count).sum::<usize>()
        + statuses.iter().filter(|s| s.status != JobStatus::Done).map(|s| s.done_count).sum::<usize>();
    let any_error = statuses.iter().any(|s| s.status == JobStatus::Error);
    let any_running = statuses.iter().any(|s| s.status == JobStatus::Running);
    let all_done = statuses.iter().all(|s| s.status == JobStatus::Done);
    let all_stopped = statuses.iter().all(|s| !matches!(s.status, JobStatus::Queued | JobStatus::Running));
    let any_cancelled = statuses.iter().any(|s| s.status == JobStatus::Cancelled);
    let progress = if statuses.is_empty() { 0.0 } else { statuses.iter().map(|s| s.progress).sum::<f64>() / statuses.len() as f64 };
    // Còn job anh em (biến thể ghép) đang chạy/chờ → dự án CHƯA kết thúc kể cả khi
    // một job đã lỗi (lỗi đó chỉ là ghi chú). Nếu báo `error` ngay, UI hiện nút
    // Tiếp tục và cho xoá lô trong khi job còn sống → xếp trùng / mất theo dõi.
    let first_error = || statuses.iter().filter_map(|s| s.error.as_deref()).next().map(str::to_string);
    let (status, error): (&'static str, Option<String>) = if all_done {
        (STATUS_DONE, None)
    } else if any_running {
        (STATUS_RUNNING, first_error())
    } else if !all_stopped {
        (STATUS_QUEUED, first_error())
    } else if any_cancelled && !any_error {
        (STATUS_CANCELLED, None)
    } else if any_error {
        (STATUS_ERROR, first_error().or_else(|| p.error.clone()))
    } else {
        (STATUS_QUEUED, None)
    };
    (status, progress.clamp(0.0, 100.0), done, total, error)
}

/// Trạng thái đã lưu → hằng số (giá trị lạ của file cũ coi như `error`).
fn persisted_status(raw: &str) -> &'static str {
    match raw {
        STATUS_QUEUED => STATUS_QUEUED,
        STATUS_RUNNING => STATUS_RUNNING,
        STATUS_DONE => STATUS_DONE,
        STATUS_CANCELLED => STATUS_CANCELLED,
        STATUS_INTERRUPTED => STATUS_INTERRUPTED,
        _ => STATUS_ERROR,
    }
}

/// Theo dõi một dự án vừa xếp hàng tới khi mọi job của nó dừng rồi GHI lại trạng
/// thái — kể cả khi không có dashboard nào đang poll: đóng tab ngay sau khi job
/// xong không làm dự án bị coi là "gián đoạn" sau khi mở lại app.
pub async fn watch_project(state: AppState, batch_id: String, slug: String) {
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        let Some(batch) = state.batches.get(&batch_id).await else { return };
        let Some(p) = batch.projects.into_iter().find(|p| p.slug == slug) else { return };
        if p.job_ids.is_empty() {
            return; // xếp hàng lỗi — trạng thái `error` đã ghi
        }
        let (status, _, _, _, error) = live_view(&p, &state.store).await;
        let terminal = matches!(status, STATUS_DONE | STATUS_ERROR | STATUS_CANCELLED | STATUS_INTERRUPTED);
        if status != p.status || error != p.error {
            state
                .batches
                .update(&batch_id, |b| {
                    if let Some(q) = b.projects.iter_mut().find(|q| q.slug == slug) {
                        q.status = status.to_string();
                        q.error = error.clone();
                    }
                })
                .await;
        }
        if terminal {
            return;
        }
    }
}

/// Kiểm tra danh sách dự án của một lô mới: 1–50 slug, hợp lệ, không trùng
/// (giữ thứ tự người dùng chọn). Trả 400 với lý do rõ.
pub(crate) fn validate_slugs(slugs: &[String]) -> AppResult<Vec<String>> {
    if slugs.is_empty() {
        return Err(AppError::bad_request("Chọn ít nhất 1 dự án để xuất hàng loạt."));
    }
    let mut out: Vec<String> = Vec::with_capacity(slugs.len());
    for s in slugs {
        let s = s.trim();
        if !crate::project::valid_slug(s) {
            return Err(AppError::bad_request(format!("Định danh dự án \"{s}\" không hợp lệ.")));
        }
        if !out.iter().any(|x| x == s) {
            out.push(s.to_string());
        }
    }
    if out.len() > MAX_PROJECTS_PER_BATCH {
        return Err(AppError::bad_request(format!("Một lô tối đa {MAX_PROJECTS_PER_BATCH} dự án.")));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jobs::JobStatus;
    use crate::jobs::test_support::job_with_children_setlabel;

    fn project(slug: &str, status: &str, job_ids: Vec<&str>) -> BatchProject {
        BatchProject { slug: slug.to_string(), job_ids: job_ids.iter().map(|s| s.to_string()).collect(), status: status.to_string(), error: None }
    }

    fn batch_of(slugs: &[&str]) -> Batch {
        Batch {
            id: String::new(),
            created_at: String::new(),
            presets: None,
            projects: slugs.iter().map(|s| BatchProject::new(s)).collect(),
        }
    }

    #[test]
    fn slug_cua_lo_hop_le_khong_trung_giu_thu_tu() {
        assert!(validate_slugs(&[]).is_err(), "lô rỗng → 400");
        let ok = validate_slugs(&[" tap-01 ".to_string(), "tap-02".to_string(), "tap-01".to_string()]).unwrap();
        assert_eq!(ok, vec!["tap-01", "tap-02"], "cắt khoảng trắng, bỏ trùng, giữ thứ tự người chọn");
        let bad = validate_slugs(&["Tap 01!".to_string()]).unwrap_err().to_string();
        assert!(bad.contains("không hợp lệ"), "{bad}");
        let many: Vec<String> = (0..=MAX_PROJECTS_PER_BATCH).map(|i| format!("p-{i}")).collect();
        assert!(validate_slugs(&many).unwrap_err().to_string().contains("tối đa 50"));
        assert_eq!(validate_slugs(&many[..MAX_PROJECTS_PER_BATCH]).unwrap().len(), MAX_PROJECTS_PER_BATCH);
    }

    #[tokio::test]
    async fn kho_lo_trong_bo_nho_crud_va_gioi_han() {
        let reg = BatchRegistry::detached();
        let a = reg.insert(batch_of(&["a"])).await;
        assert!(!a.id.is_empty() && !a.created_at.is_empty(), "insert sinh id + thời điểm");
        let b = reg.insert(batch_of(&["b"])).await;
        assert_ne!(a.id, b.id);
        assert_eq!(reg.list().await.iter().map(|x| x.id.clone()).collect::<Vec<_>>(), vec![b.id.clone(), a.id.clone()], "mới nhất trước");

        let changed = reg.update(&a.id, |x| {
            x.projects[0].status = STATUS_DONE.to_string();
            x.projects[0].slug.clone()
        })
        .await
        .unwrap();
        assert_eq!(changed, "a", "update trả kết quả của closure (đọc-ghi một lượt nguyên vẹn)");
        assert_eq!(reg.get(&a.id).await.unwrap().projects[0].status, STATUS_DONE);
        assert!(reg.update("khong-co", |_| {}).await.is_none(), "id lạ → None");

        let removed = reg.remove(&a.id).await.unwrap();
        assert_eq!(removed.id, a.id);
        assert!(reg.get(&a.id).await.is_none());

        for i in 0..MAX_BATCHES {
            let mut b = batch_of(&["x"]);
            b.presets = Some(vec![format!("p{i}")]);
            reg.insert(b).await;
        }
        let list = reg.list().await;
        assert_eq!(list.len(), MAX_BATCHES, "vượt trần → lô cũ nhất bị xoá");
        assert_eq!(list[0].presets.as_deref(), Some([format!("p{}", MAX_BATCHES - 1)].as_slice()), "mới nhất ở đầu");
        assert!(reg.get(&b.id).await.is_none(), "lô cũ bị rơi khỏi danh sách");
    }

    #[tokio::test]
    async fn load_danh_dau_gian_doan_va_ghi_nguyen() {
        let dir = std::env::temp_dir().join(format!("rvm-batch-test-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("batches.json");
        assert!(BatchRegistry::load(path.clone()).list().await.is_empty(), "thiếu file → rỗng");

        let mut stored = Stored { version: 1, batches: vec![batch_of(&["chay", "cho", "xong", "loi"])] };
        for (p, st) in stored.batches[0].projects.iter_mut().zip([STATUS_RUNNING, STATUS_QUEUED, STATUS_DONE, STATUS_ERROR]) {
            p.status = st.to_string();
        }
        std::fs::write(&path, serde_json::to_string_pretty(&stored).unwrap()).unwrap();
        let reg = BatchRegistry::load(path.clone());
        let statuses: Vec<String> = reg.list().await[0].projects.iter().map(|p| p.status.clone()).collect();
        assert_eq!(statuses, [STATUS_INTERRUPTED, STATUS_INTERRUPTED, STATUS_DONE, STATUS_ERROR].map(str::to_string).to_vec());

        // Sửa qua registry → file được ghi đè nguyên vẹn (tmp đã đổi tên), đọc lại thấy.
        let id = reg.list().await[0].id.clone();
        reg.update(&id, |b| b.projects[3].error = Some("hết đĩa".to_string())).await;
        assert!(!path.with_extension("json.tmp").exists(), "không còn file tạm");
        let reloaded: Stored = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(reloaded.version, 1);
        assert_eq!(reloaded.batches[0].projects[3].error.as_deref(), Some("hết đĩa"));

        // File hỏng / version lạ → rỗng, không panic.
        std::fs::write(&path, "{khong phai json").unwrap();
        assert!(BatchRegistry::load(path.clone()).list().await.is_empty());
        std::fs::write(&path, r#"{"version":2,"batches":[]}"#).unwrap();
        assert!(BatchRegistry::load(path.clone()).list().await.is_empty(), "version khác → bỏ");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    type View = (&'static str, f64, usize, usize, Option<String>);

    async fn status_of(p: &BatchProject, store: &crate::jobs::JobStore) -> View {
        live_view(p, store).await
    }

    async fn insert_job(store: &crate::jobs::JobStore, id: &uuid::Uuid, label: &str, set: impl FnOnce(&mut crate::jobs::Job)) {
        let mut j = job_with_children_setlabel(id, label);
        set(&mut j);
        store.insert(j).await;
    }

    fn err(s: &str) -> Option<String> {
        Some(s.to_string())
    }

    #[tokio::test]
    async fn live_view_tinh_tu_job_hoac_trang_thai_da_luu() {
        let store = crate::jobs::JobStore::new();
        // Không còn job (app khởi động lại): đang chạy/chờ → gián đoạn; đã kết thúc → giữ.
        assert_eq!(status_of(&project("a", STATUS_RUNNING, vec![]), &store).await, (STATUS_INTERRUPTED, 0.0, 0, 0, None));
        assert_eq!(status_of(&project("a", STATUS_QUEUED, vec![]), &store).await, (STATUS_INTERRUPTED, 0.0, 0, 0, None));
        assert_eq!(status_of(&project("a", STATUS_DONE, vec![]), &store).await, (STATUS_DONE, 100.0, 0, 0, None));
        assert_eq!(status_of(&project("a", STATUS_ERROR, vec![]), &store).await, (STATUS_ERROR, 0.0, 0, 0, None));
        // Id không phải UUID được bỏ qua (không panic) — coi như không còn job.
        assert_eq!(status_of(&project("a", STATUS_QUEUED, vec!["khong-phai-uuid"]), &store).await.0, STATUS_INTERRUPTED);

        let running = uuid::Uuid::new_v4();
        insert_job(&store, &running, "đang chạy", |j| {
            j.status = JobStatus::Running;
            j.progress = 40.0;
            j.done_count = 1;
            j.total_count = 4;
        }).await;
        let queued = uuid::Uuid::new_v4();
        insert_job(&store, &queued, "chờ", |j| j.status = JobStatus::Queued).await;
        let p = project("a", STATUS_RUNNING, vec![&running.to_string(), &queued.to_string()]);
        assert_eq!(status_of(&p, &store).await, (STATUS_RUNNING, 20.0, 1, 4, None), "trung bình tiến độ, một job chạy → đang chạy");

        let failed = uuid::Uuid::new_v4();
        insert_job(&store, &failed, "lỗi", |j| {
            j.status = JobStatus::Error;
            j.error = err("ffmpeg đã dừng");
            j.done_count = 2;
            j.total_count = 4;
        }).await;
        let p = project("a", STATUS_RUNNING, vec![&failed.to_string(), &queued.to_string()]);
        let (st, _, _, _, e) = status_of(&p, &store).await;
        // Một job lỗi nhưng job anh em còn chờ/chạy → dự án CHƯA kết thúc (không hiện nút Tiếp tục).
        assert_eq!((st, e), (STATUS_QUEUED, err("ffmpeg đã dừng")), "còn job anh em → vẫn chờ, lỗi chỉ là ghi chú");
        store.cancel(&queued).await;
        let p = project("a", STATUS_RUNNING, vec![&failed.to_string(), &queued.to_string()]);
        assert_eq!(status_of(&p, &store).await.0, STATUS_ERROR, "mọi job đã dừng + một job lỗi → dự án lỗi");
        insert_job(&store, &queued, "chờ lại", |j| j.status = JobStatus::Queued).await;

        store.update(&failed, |j| j.status = JobStatus::Cancelled).await;
        let p = project("a", STATUS_RUNNING, vec![&failed.to_string(), &queued.to_string()]);
        assert_eq!(status_of(&p, &store).await.0, STATUS_QUEUED, "còn job chờ → vẫn chờ");

        store.cancel(&queued).await;
        let p = project("a", STATUS_RUNNING, vec![&failed.to_string(), &queued.to_string()]);
        assert_eq!(status_of(&p, &store).await.0, STATUS_CANCELLED, "mọi job đã huỷ, không lỗi → đã huỷ");

        let ok = uuid::Uuid::new_v4();
        insert_job(&store, &ok, "xong", |j| {
            j.status = JobStatus::Done;
            j.progress = 100.0;
            j.done_count = 3;
            j.total_count = 3;
        }).await;
        assert_eq!(status_of(&project("a", STATUS_RUNNING, vec![&ok.to_string()]), &store).await, (STATUS_DONE, 100.0, 3, 3, None));
        assert_eq!(status_of(&project("a", STATUS_RUNNING, vec![&ok.to_string(), &failed.to_string()]), &store).await.0, STATUS_CANCELLED,
            "xong + đã huỷ (đã huỷ mà không lỗi) → đã huỷ, không phải xong");
    }

    #[tokio::test]
    async fn summary_tom_tat_theo_trang_thai_truc_tiep() {
        let store = crate::jobs::JobStore::new();
        let reg = BatchRegistry::detached();
        let id = uuid::Uuid::new_v4();
        insert_job(&store, &id, "xong", |j| {
            j.status = JobStatus::Done;
            j.progress = 100.0;
        }).await;
        let mut b = batch_of(&["a", "b"]);
        b.projects[0].job_ids = vec![id.to_string()];
        reg.insert(b).await;
        let s = reg.summary(&store).await;
        assert_eq!(s[0]["total"], 2);
        assert_eq!(s[0]["done"], 1);
        assert_eq!(s[0]["interrupted"], 1, "dự án không còn job mà còn 'chờ' → gián đoạn");
        assert_eq!(s[0]["progress"], 50.0);
    }

    #[tokio::test]
    async fn huy_lo_huy_moi_job_con_song() {
        let store = crate::jobs::JobStore::new();
        let reg = BatchRegistry::detached();
        let live = uuid::Uuid::new_v4();
        let done = uuid::Uuid::new_v4();
        insert_job(&store, &live, "đang chạy", |j| j.status = JobStatus::Running).await;
        insert_job(&store, &done, "xong", |j| j.status = JobStatus::Done).await;
        let mut b = batch_of(&["a"]);
        b.projects[0].job_ids = vec![live.to_string(), done.to_string(), "le".to_string()];
        let b = reg.insert(b).await;
        assert_eq!(reg.cancel(&b.id, &store).await.unwrap(), 1, "chỉ job còn sống bị huỷ");
        assert!(store.get_status(&live).await.unwrap().status == JobStatus::Cancelled);
        assert!(store.get_status(&done).await.unwrap().status == JobStatus::Done, "job đã xong không bị đụng");
        assert!(reg.cancel("khong-co", &store).await.is_err(), "id lạ → lỗi 404");
    }

    #[tokio::test]
    async fn watcher_ghi_lai_khi_job_xong_va_dung_lai() {
        let state = AppState { store: crate::jobs::JobStore::new(), registry: crate::presets::Registry::load(None), settings: crate::storage::SettingsStore::load(), batches: BatchRegistry::detached() };
        let jid = uuid::Uuid::new_v4();
        insert_job(&state.store, &jid, "đang chạy", |j| j.status = JobStatus::Running).await;
        let mut b = batch_of(&["a"]);
        b.projects[0].job_ids = vec![jid.to_string()];
        let b = state.batches.insert(b).await;
        let handle = tokio::spawn(watch_project(state.clone(), b.id.clone(), "a".to_string()));
        state.store.finish(&jid).await;
        state.store.update(&jid, |j| j.status = JobStatus::Done).await;
        tokio::time::timeout(std::time::Duration::from_secs(6), handle).await.unwrap().unwrap();
        assert_eq!(state.batches.get(&b.id).await.unwrap().projects[0].status, STATUS_DONE, "job xong → trạng thái được ghi dù không có dashboard poll");
    }
}

