//! Hàng đợi job: `JobStore` (trạng thái job cha/con, giới hạn song song,
//! huỷ, thử lại, tiến độ job cha) và thu kết quả các task render.


use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use tokio::sync::RwLock;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::split::{Span};

use super::{
    ChildJob,
    ChildPart,
    Job,
    JobErrorKind,
    JobEvent,
    JobStatus,
    JobStatusResponse,
    PresetError,
    RetryPayload,
    headless_save,
    job_dir_abs,
    library_dir,
    library_save,
    library_taken_display_names,
};

/// Store chia sẻ giữa các route và các task chạy nền.
#[derive(Clone)]
pub struct JobStore {
    pub(super) jobs: Arc<RwLock<HashMap<Uuid, Job>>>,
    /// A3: giới hạn kho — run_job cần dọn sau mỗi job con mà không nhận
    /// AppState; giữ tham chiếu SettingsStore (None trong unit test).
    settings: Option<crate::storage::SettingsStore>,
    /// C3: encoder video dò thấy trên máy này lúc khởi động (luôn có libx264).
    /// Chưa dò (unit test) → chỉ libx264.
    encoders: Arc<Vec<crate::encoder::VideoEncoder>>,
    /// C4: cổng chạy song song — tối đa `max_jobs` job chạy cùng lúc; job khác
    /// chờ FIFO theo `seq` ([`JobStore::acquire_job_slot`]).
    gate: Arc<tokio::sync::Semaphore>,
    /// C4: số job tối đa chạy cùng lúc (RVM_MAX_JOBS, 1..=4 — hiện trong API).
    max_jobs: usize,
    /// C4: đếm thứ tự job đã tạo (gán vào `Job.seq` khi insert).
    seq: Arc<std::sync::atomic::AtomicU64>,
    /// CLI headless (`render`): có giá trị → output chuyển thẳng ra thư mục
    /// này thay vì vào kho video; không nén zip, không dọn kho.
    output_dir: Option<PathBuf>,
    /// CLI headless: kênh báo file output đã hoàn tất (mỗi file một sự kiện).
    events: Option<tokio::sync::mpsc::UnboundedSender<JobEvent>>,
}

impl JobStore {
    pub fn new() -> Self {
        let max_jobs = parse_max_jobs(std::env::var("RVM_MAX_JOBS").ok().as_deref());
        Self {
            jobs: Arc::new(RwLock::new(HashMap::new())),
            settings: None,
            encoders: Arc::new(vec![crate::encoder::VideoEncoder::Libx264]),
            gate: Arc::new(tokio::sync::Semaphore::new(max_jobs)),
            max_jobs,
            seq: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            output_dir: None,
            events: None,
        }
    }

    /// Chế độ headless của CLI `render`: output đưa thẳng ra `dir`, mỗi file
    /// hoàn tất báo qua `events`. Không đụng kho video của app.
    pub fn with_output_dir(
        mut self,
        dir: PathBuf,
        events: tokio::sync::mpsc::UnboundedSender<JobEvent>,
    ) -> Self {
        self.output_dir = Some(dir);
        self.events = Some(events);
        self
    }

    /// Thư mục nhận output khi chạy headless (None → lưu vào kho video như thường).
    pub fn output_dir(&self) -> Option<&std::path::Path> {
        self.output_dir.as_deref()
    }

    /// Phân loại lỗi của job (chỉ có nghĩa khi job đang ở trạng thái lỗi).
    pub async fn error_kind(&self, id: &Uuid) -> Option<JobErrorKind> {
        self.jobs.read().await.get(id).map(|j| j.error_kind)
    }

    /// C4: số job tối đa chạy cùng lúc (RVM_MAX_JOBS, mặc định 1, tối đa 4).
    pub fn max_jobs(&self) -> usize {
        self.max_jobs
    }

    /// C3: gắn danh sách encoder đã dò (main gọi sau `encoder::detect_available`).
    pub fn with_encoders(mut self, encoders: Vec<crate::encoder::VideoEncoder>) -> Self {
        self.encoders = Arc::new(crate::encoder::working_encoders(&encoders, |_| true));
        self
    }

    /// C3: encoder dùng được trên máy này (libx264 luôn đứng đầu).
    pub fn encoders(&self) -> Vec<crate::encoder::VideoEncoder> {
        self.encoders.as_ref().clone()
    }

    /// A3: gắn settings vào store (main gọi sau khi load settings.json).
    pub fn with_settings(mut self, s: crate::storage::SettingsStore) -> Self {
        self.settings = Some(s);
        self
    }

    /// A3: snapshot giới hạn hiện tại (None khi không cấu hình — bỏ qua dọn).
    fn settings_snapshot(&self) -> Option<crate::storage::LibrarySettings> {
        self.settings.as_ref().map(|s| s.inner_blocking_get())
    }

    pub async fn insert(&self, mut job: Job) {
        // C4: thứ tự tạo — hàng đợi FIFO sắp theo số này.
        job.seq = self.seq.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.jobs.write().await.insert(job.id, job);
    }

    pub async fn get_status(&self, id: &Uuid) -> Option<JobStatusResponse> {
        let jobs = self.jobs.read().await;
        let job = jobs.get(id)?;
        let mut resp: JobStatusResponse = job.into();
        if resp.status == JobStatus::Queued {
            resp.queue_pos = Some(
                1 + jobs
                    .values()
                    .filter(|j| j.status == JobStatus::Queued && j.seq < job.seq)
                    .count(),
            );
        }
        Some(resp)
    }

    /// C4: danh sách mọi job cho `/api/queue` — mới nhất trước, job đang chờ
    /// kèm vị trí (1 = kế tiếp được chạy).
    pub async fn queue_snapshot(&self) -> Vec<JobStatusResponse> {
        let jobs = self.jobs.read().await;
        let mut queued: Vec<u64> = jobs
            .values()
            .filter(|j| j.status == JobStatus::Queued)
            .map(|j| j.seq)
            .collect();
        queued.sort_unstable();
        let mut out: Vec<JobStatusResponse> = jobs
            .values()
            .map(|j| {
                let mut r: JobStatusResponse = j.into();
                if r.status == JobStatus::Queued {
                    r.queue_pos = Some(1 + queued.iter().position(|s| *s == j.seq).unwrap_or(0));
                }
                r
            })
            .collect();
        out.sort_by_key(|r| std::cmp::Reverse(r.seq));
        out
    }

    /// C4: chờ slot hàng đợi (tối đa `RVM_MAX_JOBS` job chạy cùng lúc). Trả về
    /// permit giữ slot — thả khi job xong/lỗi/huỷ. Job bị huỷ/bị xoá/không còn
    /// "queued" khi đang chờ → None (không chạy, không tốn slot).
    /// Có slot → job chuyển sang Running ngay để UI thấy nó thật sự chạy.
    pub async fn acquire_job_slot(&self, id: &Uuid) -> Option<tokio::sync::OwnedSemaphorePermit> {
        let permit = self
            .gate
            .clone()
            .acquire_owned()
            .await
            .expect("semaphore hàng đợi không bao giờ bị đóng");
        {
            let jobs = self.jobs.read().await;
            match jobs.get(id) {
                Some(j) if j.status == JobStatus::Queued => {}
                _ => return None,
            }
        }
        self.update(id, |j| {
            if j.status == JobStatus::Queued {
                j.status = JobStatus::Running;
            }
        })
        .await;
        Some(permit)
    }

    /// C4: đưa job lỗi về trạng thái ban đầu để chạy lại ("Thử lại"). Giữ
    /// nguyên id/children/name_plan; input còn nguyên trong job dir (fail
    /// không dọn khi job có retry). Trả về dữ liệu chạy lại; None khi job
    /// không lỗi hoặc không có retry.
    pub async fn reset_for_retry(&self, id: &Uuid) -> Option<Arc<RetryPayload>> {
        let mut jobs = self.jobs.write().await;
        let job = jobs.get_mut(id)?;
        if job.status != JobStatus::Error {
            return None;
        }
        let payload = job.retry.clone()?;
        job.status = JobStatus::Queued;
        job.error = None;
        job.progress = 0.0;
        job.zip = None;
        job.done_count = 0;
        job.finalizing = true;
        job.cancel = None;
        for c in job.children.iter_mut() {
            c.status = JobStatus::Queued;
            c.progress = 0.0;
            c.error = None;
            c.filename = None;
        }
        Some(payload)
    }

    /// K3: đưa job bị HUỶ/LỖI về hàng đợi để "Tiếp tục các phần chưa xong".
    /// Phần đã xong + hợp lệ (`skip`) GIỮ nguyên Done + filename; phần còn
    /// lại về Queued. Trả dữ liệu chạy lại; None khi không tiếp tục được.
    pub async fn reset_for_resume(
        &self,
        id: &Uuid,
        skip: Arc<Vec<String>>,
        outputs: Vec<(String, PathBuf)>,
    ) -> Option<Arc<RetryPayload>> {
        let mut jobs = self.jobs.write().await;
        let job = jobs.get_mut(id)?;
        if !matches!(job.status, JobStatus::Cancelled | JobStatus::Error) {
            return None;
        }
        let payload = job.retry.clone()?;
        job.status = JobStatus::Queued;
        job.error = None;
        job.progress = 0.0;
        job.zip = None;
        job.finalizing = true;
        job.cancel = None;
        job.resume_skip = Some(skip.clone());
        job.resume_outputs = Some(outputs);
        let mut done = 0usize;
        for c in job.children.iter_mut() {
            if skip.contains(&c.key) && c.status == JobStatus::Done {
                done += 1;
                continue;
            }
            c.status = JobStatus::Queued;
            c.progress = 0.0;
            c.error = None;
            c.filename = None;
        }
        job.done_count = done;
        Some(payload)
    }

    /// K3: đọc (không đổi trạng thái) dữ liệu chạy lại của job huỷ/lỗi.
    pub async fn peek_retry(&self, id: &Uuid) -> Option<Arc<RetryPayload>> {
        let jobs = self.jobs.read().await;
        let job = jobs.get(id)?;
        if !matches!(job.status, JobStatus::Cancelled | JobStatus::Error) {
            return None;
        }
        job.retry.clone()
    }

    /// K3: job có chia phần (khoá `.phanN`) — huỷ bỏ GIỮ LẠI workspace để
    /// "Tiếp tục các phần chưa xong" còn input + parts.json.
    pub async fn has_split_parts(&self, id: &Uuid) -> bool {
        self.jobs
            .read()
            .await
            .get(id)
            .map(|j| j.children.iter().any(|c| c.key.contains(".phan")))
            .unwrap_or(false)
    }

    /// K3: khoá các phần đã xong hợp lệ (bỏ qua render) của job đang chạy.
    pub async fn resume_skip_keys(&self, id: &Uuid) -> std::collections::HashSet<String> {
        self.jobs
            .read()
            .await
            .get(id)
            .and_then(|j| j.resume_skip.as_ref())
            .map(|v| v.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// K3: lấy (và xoá) output đã xong từ lần trước để nạp vào bộ zip.
    pub async fn take_resume_outputs(&self, id: &Uuid) -> Vec<(String, PathBuf)> {
        self.jobs
            .write()
            .await
            .get_mut(id)
            .and_then(|j| j.resume_outputs.take())
            .unwrap_or_default()
    }

    /// K3: job cần bảo vệ khi DỌN KHO: đang chạy/chờ + huỷ/lỗi còn tiếp tục
    /// được (còn input) — file phần đã xong của chúng phải sống tới khi
    /// người dùng bấm "Tiếp tục" hoặc xoá job.
    pub async fn protected_job_ids(&self) -> Vec<String> {
        let jobs = self.jobs.read().await;
        jobs.values()
            .filter(|j| {
                matches!(j.status, JobStatus::Queued | JobStatus::Running)
                    || (matches!(j.status, JobStatus::Cancelled | JobStatus::Error)
                        && j.retry.is_some())
            })
            .map(|j| j.id.to_string())
            .collect()
    }

    pub async fn update<F>(&self, id: &Uuid, f: F)
    where
        F: FnOnce(&mut Job),
    {
        let mut jobs = self.jobs.write().await;
        if let Some(job) = jobs.get_mut(id) {
            f(job);
        }
    }

    /// B4: thêm ghi chú không nghiêm trọng cho job (UI hiện khi xong).
    pub async fn add_note(&self, id: &Uuid, note: String) {
        self.update(id, |j| {
            if !j.notes.contains(&note) {
                j.notes.push(note);
            }
        })
        .await;
    }

    /// Lấy đường dẫn zip nếu job xong và có zip.
    pub async fn get_zip(&self, id: &Uuid) -> Option<PathBuf> {
        let jobs = self.jobs.read().await;
        jobs.get(id).and_then(|j| j.zip.clone())
    }

    /// A2/C2: tên file zip tải về theo kế hoạch đặt tên của job ("<Tên sản
    /// phẩm>.zip", hoặc theo mẫu `{ten}{ngay}…`; không tên → `radio_outputs.zip`).
    pub async fn get_output_zip_name(&self, id: &Uuid) -> Option<String> {
        let jobs = self.jobs.read().await;
        jobs.get(id).map(|j| j.name_plan.zip_name())
    }

    /// Lay duong dan 1 file output cua job con (theo preset id): uu tien
    /// workspace (dang render / xong gan day), fallback library/<job_id>/
    /// <preset_id>__<filename> (job cu sau khi workspace da don).
    /// A2: tên hiển thị (tên tải về) của 1 job con — chính là `child.filename`
    /// (đã là "Tên sản phẩm" nếu người dùng đặt), không lẫn tiền tố kho.
    /// `key` = khoá job con (preset_id, hoặc `<preset>.phan<N>` khi chia phần).
    pub async fn get_child_display_name(&self, id: &Uuid, key: &str) -> Option<String> {
        self.child(id, key).await?.filename
    }

    /// Một job con theo khoá.
    pub async fn child(&self, id: &Uuid, key: &str) -> Option<ChildJob> {
        let jobs = self.jobs.read().await;
        jobs.get(id)?
            .children
            .iter()
            .find(|c| c.key == key)
            .cloned()
    }

    /// B2: khoá mọi job con theo thứ tự (xếp thứ tự entry zip).
    pub async fn child_keys(&self, id: &Uuid) -> Vec<String> {
        self.jobs
            .read()
            .await
            .get(id)
            .map(|j| j.children.iter().map(|c| c.key.clone()).collect())
            .unwrap_or_default()
    }

    /// B2: mở rộng các job con theo kế hoạch chia phần: preset có ≥ 2 phần
    /// được thay bằng bấy nhiêu job con (khoá `<preset>.phan<N>`), các job
    /// con khác giữ nguyên. Gọi MỘT lần trong run_job sau khi biết độ dài
    /// audio (create_job tạo job con trước khi probe).
    pub async fn expand_children(&self, id: &Uuid, plans: &HashMap<String, Vec<Span>>) {
        let mut jobs = self.jobs.write().await;
        let Some(job) = jobs.get_mut(id) else { return };
        // K3: job "Tiếp tục" đã mở rộng từ lần chạy trước (khoá `.phanN`) —
        // KHÔNG mở rộng lần nữa để giữ trạng thái Done của phần đã xong.
        if job.children.iter().any(|c| c.key.contains(".phan")) {
            return;
        }
        let mut expanded: Vec<ChildJob> = Vec::with_capacity(job.children.len());
        for c in job.children.drain(..) {
            match plans.get(&c.preset_id) {
                Some(spans) if spans.len() > 1 => {
                    let total = spans.len();
                    for (i, (start, end)) in spans.iter().enumerate() {
                        let index = i + 1;
                        expanded.push(ChildJob {
                            key: ChildJob::part_key(&c.preset_id, index),
                            preset_id: c.preset_id.clone(),
                            label: format!("{} — Phần {index}/{total}", c.label),
                            status: c.status,
                            progress: c.progress,
                            error: None,
                            filename: None,
                            part: Some(ChildPart { index, total, start: *start, end: *end }),
                        });
                    }
                }
                _ => expanded.push(c),
            }
        }
        job.children = expanded;
        recompute_parent(job);
    }

    /// B2: run_job đã xong mọi bước cuối (zip, dọn) → gỡ cờ `finalizing`
    /// và tính lại trạng thái cha (lúc này mới chuyển "done").
    pub async fn finish(&self, id: &Uuid) {
        let mut jobs = self.jobs.write().await;
        if let Some(job) = jobs.get_mut(id) {
            job.finalizing = false;
            recompute_parent(job);
        }
    }

    /// A3: ID (dạng string, trùng tên thư mục trong library/) của mọi job
    /// đang chờ/đang chạy — dọn kho phải bảo vệ output các job này.
    pub async fn active_job_ids(&self) -> Vec<String> {
        let jobs = self.jobs.read().await;
        jobs.iter()
            .filter(|(_, j)| matches!(j.status, JobStatus::Queued | JobStatus::Running))
            .map(|(id, _)| id.to_string())
            .collect()
    }

    /// `key` = khoá job con; file kho lưu theo preset THẬT (`<preset_id>__<filename>`).
    pub async fn get_child_output(&self, id: &Uuid, key: &str) -> Option<PathBuf> {
        let jobs = self.jobs.read().await;
        let job = jobs.get(id)?;
        let child = job.children.iter().find(|c| c.key == key)?;
        let filename = child.filename.as_ref()?.clone();
        let ws_path = job_dir_abs(&job.id).join(&filename);
        if tokio::fs::try_exists(&ws_path).await.unwrap_or(false) {
            return Some(ws_path);
        }
        // Fallback: kho library (output da copy o drain_preset_results).
        let lib = library_dir()
            .join(job.id.to_string())
            .join(format!("{}__{filename}", child.preset_id));
        if tokio::fs::try_exists(&lib).await.unwrap_or(false) {
            return Some(lib);
        }
        None
    }

    /// Đánh dấu cancelled và kill ffmpeg. Trả về true nếu job đang chạy.
    pub async fn cancel(&self, id: &Uuid) -> bool {
        let mut jobs = self.jobs.write().await;
        match jobs.get_mut(id) {
            Some(job) if matches!(job.status, JobStatus::Queued | JobStatus::Running) => {
                job.status = JobStatus::Cancelled;
                // Các job con chưa kịp chạy cũng đánh dấu cancelled cho nhất quán.
                for c in job.children.iter_mut() {
                    if c.status == JobStatus::Queued {
                        c.status = JobStatus::Cancelled;
                    }
                }
                if let Some(token) = job.cancel.as_ref() {
                    token.cancel();
                }
                // KHÔNG `take()` token: pipeline tra token theo job_id cho từng
                // bước còn lại — token đã huỷ giữ lại thì các bước sau dừng
                // ngay, không chạy nốt ffmpeg trên file đã bị dọn.
                true
            }
            _ => false,
        }
    }

    /// Job đã bị huỷ (trạng thái "cancelled")? Mọi lỗi phát sinh SAU khi huỷ
    /// chỉ là hệ quả của việc huỷ — xem [`fail`] và `recompute_parent`.
    pub async fn was_cancelled(&self, id: &Uuid) -> bool {
        let jobs = self.jobs.read().await;
        jobs.get(id).map(|j| j.status == JobStatus::Cancelled).unwrap_or(false)
    }

    /// Xoá job khỏi store, trả về đường dẫn thư mục để caller dọn file.
    pub async fn remove(&self, id: &Uuid) -> Option<PathBuf> {
        let mut job = self.jobs.write().await.remove(id)?;
        if let Some(token) = job.cancel.take() {
            token.cancel();
        }
        Some(job_dir_abs(&job.id))
    }

    /// Kill mọi ffmpeg còn sống (khi tắt app).
    pub async fn kill_all(&self) {
        let mut jobs = self.jobs.write().await;
        for job in jobs.values_mut() {
            if let Some(token) = job.cancel.take() {
                token.cancel();
            }
        }
    }

    pub(super) async fn get_cancel_token(&self, id: &Uuid) -> Option<CancellationToken> {
        let jobs = self.jobs.read().await;
        jobs.get(id).and_then(|j| j.cancel.clone())
    }

    /// Cập nhật 1 job con theo khoá rồi tính lại tổng trạng thái job cha.
    pub(crate) async fn update_child(&self, id: &Uuid, key: &str, f: impl FnOnce(&mut ChildJob)) {
        let mut jobs = self.jobs.write().await;
        let Some(job) = jobs.get_mut(id) else { return };
        if let Some(child) = job.children.iter_mut().find(|c| c.key == key) {
            f(child);
        }
        recompute_parent(job);
    }

    /// Đánh dấu 1 job con bắt đầu chạy thật (đã có slot) rồi tính lại cha.
    pub(crate) async fn mark_child_running(&self, id: &Uuid, key: &str) {
        self.update_child(id, key, |c| {
            if c.status == JobStatus::Queued {
                c.status = JobStatus::Running;
            }
        })
        .await;
    }

    /// Cập nhật tiến độ job con (được gọi từ callback ffmpeg).
    pub(super) async fn set_child_progress(&self, id: &Uuid, key: &str, pct: f64) {
        self.update_child(id, key, |c| {
            // Progress chỉ có nghĩa khi con đang chạy — con đã done/error thì
            // giữ nguyên mốc của nó.
            if c.status == JobStatus::Queued || c.status == JobStatus::Running {
                c.progress = pct;
            }
        })
        .await;
    }
}

/// C4: đọc `RVM_MAX_JOBS` — số job chạy cùng lúc. Mặc định 1; kẹp vào
/// 1..=4 (lớn hơn → 4 kèm cảnh báo log; 0/âm/không phải số → 1). Thuần để
/// test; [`JobStore::new`] gọi với biến môi trường thật.
pub fn parse_max_jobs(raw: Option<&str>) -> usize {
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return 1;
    };
    match raw.parse::<u32>() {
        Ok(n) if (1..=4).contains(&n) => n as usize,
        Ok(n) if n > 4 => {
            tracing::warn!(target: "radio_video_merger::jobs", "RVM_MAX_JOBS={n} vượt tối đa 4 — dùng 4 job cùng lúc.");
            4
        }
        _ => {
            tracing::warn!(target: "radio_video_merger::jobs", "RVM_MAX_JOBS=\"{raw}\" không hợp lệ (1..=4) — dùng mặc định 1.");
            1
        }
    }
}

/// Progress cha từ trung bình các job con — HÀM THUẦN để test riêng.
///
/// Quy tắc "không bao giờ lùi": kẹp 0–100, rồi lấy max với giá trị cha đã
/// báo trước đó. Job con mới bắt đầu (progress về 0) không kéo cha xuống —
/// ví dụ 2 con, con 1 xong (100) + con 2 mới bắt đầu (0) → cha giữ 50 chứ
/// không rơi về 50→0 hay dao động.
pub fn parent_progress(children: &[f64], previous: f64) -> f64 {
    if children.is_empty() {
        return previous.clamp(0.0, 100.0);
    }
    let avg = children.iter().sum::<f64>() / children.len() as f64;
    avg.clamp(0.0, 100.0).max(previous.clamp(0.0, 100.0))
}

/// Tính lại progress/status/done_count của job cha từ các job con.
fn recompute_parent(job: &mut Job) {
    let total = job.children.len();
    if total == 0 {
        return;
    }
    let done = job.children.iter().filter(|c| c.status == JobStatus::Done).count();
    let error = job.children.iter().filter(|c| c.status == JobStatus::Error).count();
    let cancelled = job.children.iter().filter(|c| c.status == JobStatus::Cancelled).count();
    job.done_count = done;
    job.total_count = total;
    let child_p: Vec<f64> = job.children.iter().map(|c| c.progress).collect();
    job.progress = parent_progress(&child_p, job.progress);

    if done + error + cancelled < total {
        // Vẫn còn job con đang chạy/đợi.
        if job.status == JobStatus::Queued {
            job.status = JobStatus::Running;
        }
        return;
    }
    // Tất cả job con đã kết thúc.
    if cancelled > 0 && done + error < total {
        job.status = JobStatus::Cancelled;
        return;
    }
    if error > 0 {
        // Job đã bị huỷ: job con lỗi là hệ quả của việc huỷ (route huỷ dọn
        // thư mục job, các bước còn lại bỏ chạy) → vẫn báo "đã huỷ", không
        // đổi thành "lỗi" / "xong một phần".
        if job.status == JobStatus::Cancelled {
            return;
        }
        if done > 0 {
            // Một phần thành công: vẫn done nhưng kèm thông báo lỗi.
            // (còn `finalizing` → chờ run_job nén zip xong rồi mới done)
            if !job.finalizing {
                job.status = JobStatus::Done;
            }
            // B2: job con là phần chia thì gọi là "file" cho đúng.
            let unit = if job.children.iter().any(|c| c.part.is_some()) { "file" } else { "preset" };
            job.error = Some(format!(
                "{done}/{total} {unit} thành công; {error} {unit} lỗi."
            ));
        } else {
            job.status = JobStatus::Error;
        }
        return;
    }
    // Mọi job con đều xong: zip được tạo ở cuối run_job (cần file thật) —
    // khi còn `finalizing` chỉ nâng tiến độ lên 100, trạng thái "done" chờ
    // `finish()` để UI không thấy "xong" khi chưa có file zip. Huỷ TRONG pha
    // nén zip: cleanup_job_dir buộc lại "đã huỷ" SAU finish() (recompute theo
    // job con lật thành Done); huỷ QUÁ MUỘN (mọi job con xong từ trước) vẫn
    // "xong" — không mất kết quả (queue_tests::huy_roi_khong_bi_ghi_de…).
    if job.finalizing {
        return;
    }
    job.status = JobStatus::Done;
    job.progress = 100.0;
}

/// Số preset render song song tối đa. Mỗi ffmpeg x264 tự dùng nhiều luồng CPU
/// nên K quá lớn chỉ giành CPU nhau: mặc định `ncpu/2`, chặn trong 1..=4.
/// Ép số cụ thể bằng biến môi trường `RVM_PART_PARALLEL` (1–4).
/// K3: số PHẦN của một job render song song (`RVM_PART_PARALLEL`). Mặc định
/// max(1, số lõi / 4), tối đa 4 — mỗi ffmpeg x264 tự dùng nhiều luồng CPU và
/// RAM (filter graph + buffer) tăng theo số tiến trình, nên mặc định thấp để
/// máy ít lõi / ít RAM không bị swap.
pub(crate) fn part_parallel() -> usize {
    if let Ok(v) = std::env::var("RVM_PART_PARALLEL") {
        if let Ok(n) = v.trim().parse::<usize>() {
            if (1..=4).contains(&n) {
                return n;
            }
        }
    }
    let ncpu = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    (ncpu / 4).clamp(1, 4)
}

/// Kết quả một job con trả về từ task render: (khoá job con, output).
pub(super) type PartResult = (String, Result<PathBuf, PresetError>);

/// K3: khoá toàn cục của pha "chọn tên hiển thị duy nhất + lưu kho" — hai
/// job chạy song song (RVM_MAX_JOBS > 1) nếu cùng nạp danh sách tên rồi mới
/// lưu, cả hai nhận được cùng một tên gốc → kho có 2 file trùng tên hiển
/// thị. Khoá được giữ quanh MỖI lần lưu output (ngắn), không chặn render.
static LIBRARY_NAME_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Thu kết quả các task preset đã spawn (4b/4c): cập nhật status từng job con
/// ngay khi nó xong. Mỗi task trả về 1 hoặc nhiều job con (B2: task của preset
/// "giữ nguyên gốc" chạy tuần tự các phần). Trả về:
/// - `Ok(Some(outputs))` — loạt chạy xong bình thường (`(khoá, đường dẫn)`);
/// - `Ok(None)` — có job con bị huỷ (đã huỷ token cha dừng phần còn lại);
/// - `Err(msg)` — lỗi fatal (đĩa/thư mục), đã huỷ token cha.
pub(super) async fn drain_preset_results(
    store: &JobStore,
    job_id: &Uuid,
    parent_token: &CancellationToken,
    mut set: tokio::task::JoinSet<Vec<PartResult>>,
) -> Result<Option<Vec<(String, PathBuf)>>, String> {
    let mut ok_outputs: Vec<(String, PathBuf)> = Vec::new();
    let mut batch_cancelled = false;
    // A2: danh sách tên hiển thị đã chiếm chỗ trong kho (toàn bộ library/) —
    // nạp MỘT lần rồi thêm dần mỗi output, để " (2)", " (3)" không bao giờ
    // ghi đè file cũ.
    // CLI headless: chỉ cần né tên với file đã có sẵn trong thư mục output.
    let mut taken_names: Vec<String> = match store.output_dir() {
        Some(dir) => std::fs::read_dir(dir)
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default(),
        None => library_taken_display_names(),
    };
    while let Some(joined) = set.join_next().await {
        let results = match joined {
            Ok(v) => v,
            Err(e) => {
                // Task panic — lỗi nghiêm trọng, dừng cả job.
                parent_token.cancel();
                return Err(format!("Task render preset lỗi: {e}"));
            }
        };
        for (key, res) in results {
        // preset THẬT của job con (khoá `.phanN` → phần của preset đó): kho
        // lưu và zip gom theo preset, không theo khoá phần.
        let preset_id = store
            .child(job_id, &key)
            .await
            .map(|c| c.preset_id)
            .unwrap_or_else(|| key.split_once(".phan").map(|(b, _)| b.to_string()).unwrap_or_else(|| key.clone()));
        match res {
            Ok(mut out_path) => {
                // F4: stem cũ — để đổi tên cả bộ file đi kèm khi video bị đổi tên.
                let old_stem = out_path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let mut filename =
                    out_path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                // Trùng tên trong kho → đổi thành "tên (2).mp4"… (đổi cả file
                // trong workspace để child.filename / zip entry khớp tên tải về).
                // K3: khoá + nạp lại tên kho TRONG khoá — job khác chạy song song
                // (RVM_MAX_JOBS > 1) có thể vừa lưu tên trùng sau lần nạp đầu.
                let _save_lock = LIBRARY_NAME_LOCK.lock().await;
                let mut occupied: Vec<String> = match store.output_dir() {
                    Some(_) => Vec::new(), // headless: thư mục --out theo lần chạy
                    None => library_taken_display_names(),
                };
                occupied.extend(taken_names.iter().cloned());
                filename = crate::naming::unique_display_name(&filename, &occupied);
                taken_names.push(filename.clone());
                if out_path.file_name().map(|n| n.to_string_lossy() != filename).unwrap_or(false) {
                    let renamed = out_path
                        .parent()
                        .unwrap_or(std::path::Path::new("."))
                        .join(&filename);
                    if let Err(e) = tokio::fs::rename(&out_path, &renamed).await {
                        tracing::warn!(target: "radio_video_merger::jobs", job = %job_id, "Không đổi tên trùng: {e}");
                    } else {
                        out_path = renamed;
                    }
                }
                // F4: file đi kèm (ảnh bìa/caption/ghi công) đổi tên cùng stem
                // video rồi lưu kho/headless cùng bộ.
                let new_stem = std::path::Path::new(&filename)
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| old_stem.clone());
                if old_stem != new_stem {
                    for ext in ["jpg", "txt", "credits.txt"] {
                        let from = out_path.with_file_name(format!("{old_stem}.{ext}"));
                        if tokio::fs::try_exists(&from).await.unwrap_or(false) {
                            let to = out_path.with_file_name(format!("{new_stem}.{ext}"));
                            let _ = tokio::fs::rename(&from, &to).await;
                        }
                    }
                }
                for ext in ["jpg", "txt", "credits.txt"] {
                    let side = out_path.with_file_name(format!("{new_stem}.{ext}"));
                    if tokio::fs::try_exists(&side).await.unwrap_or(false) {
                        let side_name =
                            side.file_name().unwrap_or_default().to_string_lossy().into_owned();
                        let r = match store.output_dir() {
                            Some(dir) => headless_save(dir, &side, &side_name).map(|_| ()),
                            None => library_save(job_id, &preset_id, &side),
                        };
                        if let Err(e) = r {
                            tracing::warn!(target: "radio_video_merger::jobs", job = %job_id, "Không lưu file đi kèm: {e}");
                        }
                    }
                }
                // Lưu vào kho: library/<job_id>/<preset_id>__<filename>. CLI
                // headless: chuyển thẳng ra thư mục --out.
                let saved = match store.output_dir() {
                    Some(dir) => headless_save(dir, &out_path, &filename),
                    None => library_save(job_id, &preset_id, &out_path).map(|_| None),
                };
                if let Err(e) = &saved {
                    tracing::warn!(target: "radio_video_merger::jobs", job = %job_id, "Không lưu output: {e}");
                }
                if let Ok(Some(dest)) = saved {
                    out_path = dest;
                }
                drop(_save_lock); // hết phần chạm kho — thả khoá cho job khác
                // CLI headless: báo file đã xong (`{"event":"output",...}`)
                // với đường dẫn file đã chuyển ra thư mục đích.
                let output_path = out_path.clone();
                ok_outputs.push((key.clone(), out_path));
                store
                    .update_child(job_id, &key, |c| {
                        c.status = JobStatus::Done;
                        c.progress = 100.0;
                        c.filename = Some(filename.clone());
                    })
                    .await;
                // K3: ghi vào manifest parts.json — "Tiếp tục" sẽ bỏ qua phần này.
                if let Some(mut m) = crate::jobs::PartsManifest::load(job_id) {
                    m.mark_done(&key, &filename);
                    let _ = m.save(job_id);
                }
                if let Some(tx) = store.events.as_ref() {
                    let _ = tx.send(JobEvent::Output { file: output_path.to_string_lossy().into_owned() });
                }
                // A3: sau mỗi job con hoàn tất → dọn kho nếu vượt giới hạn.
                // Bảo vệ: job cha này (và mọi job khác đang chạy) không bị xoá.
                // K3: job dài có thể có HÀNG NGHÌN phần — quét toàn bộ kho sau
                // mỗi phần là phản chủ: throttle tối thiểu 1 lần / 5 giây (bộ
                // đếm vẫn được bảo vệ nhờ lần quét cuối cùng lúc khởi động và
                // sau job kế tiếp; file vượt ngưỡng chỉ tồn tại thêm vài giây).
                if let Some(settings) = store.settings_snapshot() {
                    const ENFORCE_MIN_INTERVAL_MS: u64 = 5_000;
                    static LAST_ENFORCE_MS: std::sync::atomic::AtomicU64 =
                        std::sync::atomic::AtomicU64::new(0);
                    let now_ms: u64 = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis() as u64)
                        .unwrap_or(0);
                    let last = LAST_ENFORCE_MS.load(std::sync::atomic::Ordering::Relaxed);
                    let due = now_ms.saturating_sub(last) >= ENFORCE_MIN_INTERVAL_MS
                        && LAST_ENFORCE_MS
                            .compare_exchange(
                                last,
                                now_ms,
                                std::sync::atomic::Ordering::Relaxed,
                                std::sync::atomic::Ordering::Relaxed,
                            )
                            .is_ok();
                    if due {
                        let mut protected = store.protected_job_ids().await;
                        if !protected.contains(&job_id.to_string()) {
                            protected.push(job_id.to_string());
                        }
                        let res = crate::storage::enforce_library_limits(settings, protected).await;
                        for w in &res.warnings {
                            tracing::warn!(target: "radio_video_merger::jobs", "Dọn kho: {w}");
                        }
                    }
                }
            }
            Err(PresetError::Cancelled) => {
                store
                    .update_child(job_id, &key, |c| {
                        c.status = JobStatus::Cancelled;
                    })
                    .await;
                if !batch_cancelled {
                    batch_cancelled = true;
                    // Dừng các phần/preset còn lại (cả đang chạy lẫn đang chờ slot).
                    parent_token.cancel();
                }
            }
            Err(PresetError::Fatal(msg)) => {
                // Lỗi dùng chung (đĩa, thư mục): dừng cả job.
                parent_token.cancel();
                return Err(msg);
            }
            Err(PresetError::Preset(msg)) => {
                store
                    .update_child(job_id, &key, |c| {
                        c.status = JobStatus::Error;
                        c.error = Some(msg);
                    })
                    .await;
                // Tiếp tục các phần/preset khác.
            }
        }
        }
    }
    if batch_cancelled {
        return Ok(None);
    }
    Ok(Some(ok_outputs))
}
