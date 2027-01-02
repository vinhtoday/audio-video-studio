//! Trạng thái bền vững của lô (`<out>/.rvm-batch.json`) — để `batch --resume`
//! tiếp tục sau khi tắt máy, mất điện hay Ctrl+C: chỉ render lại phần THIẾU,
//! LỖI hoặc có đầu vào đã đổi; phần đã xuất và còn nguyên vẹn được giữ lại.
//!
//! Ghi NHÂN ĐỨNG (file tạm + rename) sau mỗi output và khi dự án xong, nên
//! tiến trình bị tắt bất kỳ lúc nào thì file cũng đọc được ở trạng thái nhất
//! quán. `fingerprint` của mỗi dự án gồm options (kể cả `--preset` ghi đè) và
//! tên/cỡ/thời gian sửa của MỌI file đầu vào (audio, video, nhạc nền, phụ đề,
//! logo, font, ảnh thẻ) — đổi bất kỳ cái nào là dự án render lại từ đầu.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use uuid::Uuid;

use crate::jobs::{JobStatus, JobStore};

/// Tên file trạng thái trong thư mục `--out` (tên ẩn, không phải media).
pub(super) const STATE_FILE: &str = ".rvm-batch.json";

/// Trạng thái của một đầu việc render (biến thể × preset × phần) trong lô.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct ItemState {
    /// Biến thể ghép (0-based, theo thứ tự `plan.variants`).
    pub variant: usize,
    /// Khoá job con (`<preset>.phan<N>` khi chia phần, không thì preset_id).
    pub key: String,
    /// `done` | `error` | `cancelled` | `pending` (chờ / đang chạy).
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// File đã xuất (đường dẫn tuyệt đối trong `--out`) — chỉ có khi `done`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<PathBuf>,
    /// Số byte của file lúc xuất xong — đối chiếu trước khi bỏ qua render.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    /// Thời lượng ffprobe lúc xuất xong (giây) — đối chiếu trước khi bỏ qua.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
}

impl ItemState {
    /// File đã xuất còn NGUYÊN VỌN không — kiểm trước khi bỏ qua render: tồn
    /// tại, đủ loại stream, thời lượng khớp bản đã ghi (±0,5 s), không bị cắt
    /// cụt (số byte đổi) hay ghi dở (ffprobe không đọc được).
    pub(crate) async fn verify(&self) -> Result<(), String> {
        let Some(file) = &self.file else { return Err("chưa có file".into()) };
        let meta = std::fs::metadata(file).map_err(|_| format!("{} không còn", file.display()))?;
        if !meta.is_file() || meta.len() == 0 {
            return Err(format!("{} rỗng hoặc không phải file", file.display()));
        }
        if let Some(bytes) = self.bytes {
            if meta.len() != bytes {
                return Err(format!("{} đổi cỡ ({} → {} byte)", file.display(), bytes, meta.len()));
            }
        }
        let info = crate::ffmpeg::probe(file).await.map_err(|e| format!("{} không đọc được: {e:#}", file.display()))?;
        if !info.has_audio || info.duration <= 0.0 {
            return Err(format!("{} không có stream audio hợp lệ", file.display()));
        }
        if file.extension().and_then(|e| e.to_str()) == Some("mp4") && !info.has_video {
            return Err(format!("{} thiếu stream video", file.display()));
        }
        if let Some(d) = self.duration {
            if (info.duration - d).abs() > 0.5 {
                return Err(format!("{} đổi thời lượng ({d:.2}s → {:.2}s)", file.display(), info.duration));
            }
        }
        Ok(())
    }
}

/// Tiến độ của một dự án trong lô.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct ProjectState {
    /// Đường dẫn tuyệt đối của `project.json`.
    pub project: PathBuf,
    pub fingerprint: String,
    /// `pending` | `running` | `done` | `failed`.
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(default)]
    pub items: Vec<ItemState>,
}

impl ProjectState {
    fn new(project: PathBuf) -> Self {
        Self { project, fingerprint: String::new(), status: "pending".into(), exit_code: None, items: Vec::new() }
    }

    /// Các đầu việc đã xong (bỏ qua render) — chỉ có ý nghĩa khi dự án đã
    /// chạy ít nhất một lần và mọi phần của nó đều `done`.
    pub(crate) fn done_items(&self) -> impl Iterator<Item = &ItemState> {
        self.items.iter().filter(|i| i.status == "done")
    }

    pub(crate) fn all_done(&self) -> bool {
        self.status == "done" && !self.items.is_empty() && self.items.iter().all(|i| i.status == "done")
    }

    fn status_name(status: JobStatus) -> &'static str {
        match status {
            JobStatus::Done => "done",
            JobStatus::Error => "error",
            JobStatus::Cancelled => "cancelled",
            JobStatus::Queued | JobStatus::Running => "pending",
        }
    }
}

/// Toàn bộ lô: thứ tự dự án đúng như dòng lệnh, kèm đầu việc của từng dự án.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct BatchState {
    pub version: u32,
    /// Thư mục `--out` tuyệt đối — file trạng thái luôn nằm trong này.
    pub out: PathBuf,
    /// Danh sách `--preset` của lô (None = dùng preset từng dự án).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presets: Option<Vec<String>>,
    pub projects: Vec<ProjectState>,
}

impl BatchState {
    pub(crate) fn path(out: &Path) -> PathBuf {
        out.join(STATE_FILE)
    }

    /// Lô mới cho `out` + danh sách dự án; giữ lại đầu việc + vân tay của các
    /// dự án có trong `old` (để `--resume` bỏ qua phần đã xong). Dự án không
    /// có trong `old` (hoặc `old` None) → pending, chưa có gì.
    pub(crate) fn new(out: &Path, presets: Option<Vec<String>>, projects: &[PathBuf], old: Option<Self>) -> Self {
        let projects = projects
            .iter()
            .map(|p| {
                old.as_ref()
                    .and_then(|o| o.projects.iter().find(|s| &s.project == p))
                    .filter(|s| s.fingerprint.len() == 16 && !s.items.is_empty())
                    // Dự án dở dang lần trước → chạy lại, phần đã xong giữ nguyên.
                    .cloned()
                    .unwrap_or_else(|| ProjectState::new(p.clone()))
            })
            .collect();
        Self { version: 1, out: out.to_path_buf(), presets, projects }
    }

    /// Đọc file trạng thái; thiếu / JSON hỏng / phiên bản lạ → None (lô mới).
    pub(crate) fn load(path: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(path).ok()?;
        let s: Self = serde_json::from_str(&text).ok()?;
        (s.version == 1).then_some(s)
    }

    pub(crate) fn get(&self, project: &Path) -> Option<&ProjectState> {
        self.projects.iter().find(|s| s.project == project)
    }

    /// Ghi nguyên vẹn (file tạm rồi đổi tên) — tắt máy giữa chừng cũng không
    /// để lại file nửa vời.
    pub(crate) fn save(&self, path: &Path) -> Result<(), String> {
        use std::io::Write;
        let tmp = path.with_extension("json.tmp");
        let result = (|| -> std::io::Result<()> {
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(serde_json::to_string_pretty(self).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?.as_bytes())?;
            f.write_all(b"\n")?;
            f.sync_all()?;
            Ok(())
        })();
        if let Err(e) = result {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("Không ghi được {}: {e}", path.display()));
        }
        std::fs::rename(&tmp, path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("Không ghi được {}: {e}", path.display())
        })
    }
}

/// Ghi tiến độ của MỘT dự án đang chạy vào file trạng thái của lô (K5): sau
/// mỗi output và khi dự án xong, chụp trạng thái mọi job con rồi lưu NGAY —
/// tắt máy bất kỳ lúc nào thì phần đã xuất đều có trong file, `--resume` bỏ qua.
pub(crate) struct BatchTracker<'a> {
    pub state: &'a mut BatchState,
    pub path: PathBuf,
    /// Thư mục `--out` tuyệt đối (file output nằm trong này).
    pub out: PathBuf,
    /// Vị trí dự án trong `state.projects`.
    pub index: usize,
    /// (biến thể, khoá) đã đo cỡ / thời lượng trong lần chạy này — ffprobe
    /// mỗi file đúng một lần dù chụp trạng thái hàng trăm lần.
    measured: std::collections::HashSet<(usize, String)>,
}

impl<'a> BatchTracker<'a> {
    pub(crate) fn new(state: &'a mut BatchState, path: PathBuf, out: PathBuf, index: usize) -> Self {
        Self { state, path, out, index, measured: std::collections::HashSet::new() }
    }

    /// Dự án bắt đầu chạy thật (đã qua kiểm tra đĩa): ghi vân tay + "running".
    pub(crate) fn begin(&mut self, fingerprint: &str) {
        let p = &mut self.state.projects[self.index];
        p.fingerprint = fingerprint.to_string();
        p.status = "running".into();
        p.exit_code = None;
        self.save();
    }

    fn save(&self) {
        if let Err(e) = self.state.save(&self.path) {
            tracing::warn!(target: "radio_video_merger::cli", "{e}");
        }
    }

    /// Chụp trạng thái mọi job con của các biến thể `ids` (theo thứ tự biến
    /// thể) rồi lưu. Phần đã xong ghi kèm cỡ + thời lượng để lần `--resume` sau
    /// đối chiếu trước khi bỏ qua render.
    pub(crate) async fn snapshot(&mut self, store: &JobStore, ids: &[Uuid]) {
        let index = self.index;
        let mut items: Vec<ItemState> = Vec::new();
        for (variant, id) in ids.iter().enumerate() {
            let Some(status) = store.get_status(id).await else { continue };
            for c in status.children {
                let done = c.status == JobStatus::Done;
                let file = c.filename.as_ref().map(|f| self.out.join(f));
                let (bytes, duration) = if done {
                    let fresh = self.measured.insert((variant, c.key.clone()));
                    let known = if fresh {
                        None
                    } else {
                        self.state.projects[index]
                            .items
                            .iter()
                            .find(|i| i.variant == variant && i.key == c.key)
                            .map(|i| (i.bytes, i.duration))
                    };
                    match known {
                        Some(bd) => bd,
                        None => {
                            let bytes = file.as_ref().and_then(|p| std::fs::metadata(p).ok()).map(|m| m.len());
                            let duration = match file.as_ref() {
                                Some(p) => crate::ffmpeg::probe(p).await.ok().map(|i| i.duration),
                                None => None,
                            };
                            (bytes, duration)
                        }
                    }
                } else {
                    (None, None)
                };
                items.push(ItemState {
                    variant,
                    key: c.key.clone(),
                    status: ProjectState::status_name(c.status).into(),
                    error: c.error.clone(),
                    file: if done { file } else { None },
                    bytes,
                    duration,
                });
            }
        }
        self.state.projects[index].items = items;
        self.state.projects[index].status = "running".into();
        self.save();
    }

    /// Dự án kết thúc với mã thoát `code`: mọi đầu việc xong → `done`, ngược
    /// lại `failed` (phần đã xong vẫn ghi `done` để lần sau giữ lại).
    pub(crate) fn finish(&mut self, code: i32) {
        let p = &mut self.state.projects[self.index];
        p.status = if code == 0 { "done" } else { "failed" }.into();
        p.exit_code = Some(code);
        self.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(variant: usize, key: &str, file: Option<PathBuf>) -> ItemState {
        ItemState { variant, key: key.into(), status: "done".into(), error: None, file, bytes: Some(3), duration: Some(1.5) }
    }

    #[test]
    fn state_roundtrip_va_giu_dau_viec_cua_du_an_co_trong_old() {
        let dir = std::env::temp_dir().join(format!("rvm-bstate-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.json");
        let b = dir.join("b.json");
        let mut old = BatchState::new(&dir, Some(vec!["fb".into()]), std::slice::from_ref(&a), None);
        assert_eq!(old.projects.len(), 2 - 1);
        old.projects[0].fingerprint = "0123456789abcdef".into();
        old.projects[0].status = "done".into();
        old.projects[0].items = vec![item(0, "fb.phan1", Some(dir.join("fb.mp4"))), item(0, "fb.phan2", Some(dir.join("g.mp4")))];
        let path = BatchState::path(&dir);
        assert_eq!(path, dir.join(".rvm-batch.json"));
        old.save(&path).unwrap();
        let loaded = BatchState::load(&path).unwrap();
        assert_eq!(loaded, old);
        assert!(!dir.join(".rvm-batch.json.tmp").exists(), "file tạm đã đổi tên");

        // Lô mới có dự án cũ (đúng vân tay 16 ký tự + có đầu việc) → giữ đầu
        // việc, kể cả khi `done`; dự án mới → pending; dự án cũ chưa chạy → pending.
        let c = dir.join("c.json");
        let fresh = BatchState::new(&dir, None, &[a.clone(), c.clone(), b.clone()], Some(loaded));
        assert_eq!(fresh.projects.iter().map(|p| p.status.as_str()).collect::<Vec<_>>(), ["done", "pending", "pending"]);
        assert!(fresh.get(&a).unwrap().all_done());
        assert_eq!(fresh.get(&c).unwrap().items.len(), 0);
        assert!(fresh.get(&a).unwrap().done_items().count() == 2);
        // File hỏng / phiên bản lạ → None (coi như lô mới).
        std::fs::write(&path, "not json").unwrap();
        assert!(BatchState::load(&path).is_none());
        let mut bad = serde_json::to_value(&old).unwrap();
        bad["version"] = 9.into();
        std::fs::write(&path, bad.to_string()).unwrap();
        assert!(BatchState::load(&path).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn verify_tu_choi_file_thieu_hoac_doi_co() {
        let dir = std::env::temp_dir().join(format!("rvm-verify-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("x.mp4");
        // Chưa có file → lỗi, không panic.
        assert!(item(0, "fb", Some(f.clone())).verify().await.is_err());
        std::fs::write(&f, b"abc").unwrap();
        let mut it = item(0, "fb", Some(f.clone()));
        // File thay đổi cỡ (ghi dở / cắt cụt) → từ chối vì lệch số byte, không cần ffprobe.
        std::fs::write(&f, b"abcd").unwrap();
        let err = it.verify().await.unwrap_err();
        assert!(err.contains("đổi cỡ"), "{err}");
        std::fs::write(&f, b"abc").unwrap();
        it.bytes = None;
        let err = it.verify().await.unwrap_err();
        assert!(err.contains("không đọc được") || err.contains("stream"), "{err}");
        // File 0 byte → rỗng.
        std::fs::write(&f, b"").unwrap();
        it.bytes = Some(0);
        assert!(it.verify().await.unwrap_err().contains("rỗng"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn ten_trang_thai_theo_job_status() {
        assert_eq!(ProjectState::status_name(JobStatus::Done), "done");
        assert_eq!(ProjectState::status_name(JobStatus::Error), "error");
        assert_eq!(ProjectState::status_name(JobStatus::Cancelled), "cancelled");
        assert_eq!(ProjectState::status_name(JobStatus::Queued), "pending");
        assert_eq!(ProjectState::status_name(JobStatus::Running), "pending");
    }
}
