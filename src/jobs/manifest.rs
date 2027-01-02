//! K3: manifest `parts.json` trong workspace của job chia phần — trạng thái
//! từng phần + vân tay input, để "Tiếp tục các phần chưa xong" sau khi huỷ /
//! tắt app / lỗi: chỉ render lại phần dở dang hoặc thiếu, bỏ qua phần đã
//! hoàn tất và còn hợp lệ (route kiểm bằng ffprobe trước khi bỏ qua).

use std::path::PathBuf;

use uuid::Uuid;

use super::job_dir_abs;

/// Một phần trong manifest.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ManifestPart {
    /// Khoá job con (`<preset>.phan<N>` khi chia phần, hoặc preset_id).
    pub key: String,
    /// `true` khi phần đã render xong (file nằm trong kho).
    pub done: bool,
    /// Tên file hiển thị trong kho (None khi chưa xong).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    /// M2: pha video nền của phần (giây trong chu kỳ lặp U) khi bật "video
    /// nền nối tiếp" — phần k đọc chuỗi/lặp từ vị trí này rồi lặp tiếp.
    /// Manifest cũ không có → 0 (hành vi cũ: nền từ đầu).
    #[serde(default)]
    pub video_phase: f64,
    /// M2: pha nhạc nền tại điểm bắt đầu của phần (s_k mod độ dài nhạc nền).
    #[serde(default)]
    pub bgm_phase: f64,
}

/// Manifest của một job — nằm tại `<workspace job>/parts.json`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PartsManifest {
    pub version: u32,
    pub job_id: String,
    /// Vân tay input (video + audio + options) — đổi là không cho tiếp tục.
    pub input_fingerprint: String,
    pub parts: Vec<ManifestPart>,
    /// M2: cờ "video nền nối tiếp giữa các phần" của lần chạy — đổi cờ là
    /// đổi options → vân tay khác → route từ chối tiếp tục (an toàn).
    #[serde(default)]
    pub continuous_background: bool,
}

impl PartsManifest {
    pub fn path(job_id: &Uuid) -> PathBuf {
        job_dir_abs(job_id).join("parts.json")
    }

    /// Vân tay input: hash của options (JSON) + (tên, kích thước, mtime) của
    /// từng file input. Nhẹ (không đọc nội dung file — audio vài giờ đọc
    /// chục giây) và đủ phát hiện "input đã đổi": người dùng sửa/đổi file
    /// hoặc đổi tuỳ chọn đều ra vân tay khác.
    pub fn fingerprint(options_json: &str, files: &[PathBuf]) -> String {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        options_json.hash(&mut h);
        type FileMeta = (String, Option<(u64, Option<std::time::SystemTime>)>);
        let mut meta: Vec<FileMeta> = files
            .iter()
            .map(|p| {
                (
                    p.to_string_lossy().into_owned(),
                    std::fs::metadata(p).map(|m| (m.len(), m.modified().ok())).ok(),
                )
            })
            .collect();
        meta.sort();
        for (name, m) in meta {
            name.hash(&mut h);
            m.hash(&mut h);
        }
        format!("{:016x}", h.finish())
    }

    /// Vân tay của MỘT request: options + MỌI file đầu vào (video, audio, nhạc
    /// nền, phụ đề, logo, font, ảnh thẻ) — đổi file nào là đổi vân tay, kể cả
    /// nhạc nền hay logo mà `fingerprint` thuần (audio/video chính) bỏ sót.
    pub fn fingerprint_request(
        options_json: &str,
        video_paths: &[PathBuf],
        audio_paths: &[PathBuf],
        uploads: &super::Uploads,
    ) -> String {
        let mut files: Vec<PathBuf> = video_paths.to_vec();
        files.extend(audio_paths.iter().cloned());
        files.extend(
            uploads.subtitle.iter().chain(uploads.logo.iter()).chain(uploads.bgm.iter()).chain(uploads.part_title_image.iter())
                .chain(uploads.part_images.values()).chain(uploads.fonts.values()).cloned(),
        );
        Self::fingerprint(options_json, &files)
    }

    pub fn new(job_id: &Uuid, input_fingerprint: String, keys: Vec<String>) -> Self {
        Self {
            version: 1,
            job_id: job_id.to_string(),
            input_fingerprint,
            parts: keys
                .into_iter()
                .map(|key| {
                    ManifestPart { key, done: false, filename: None, video_phase: 0.0, bgm_phase: 0.0 }
                })
                .collect(),
            continuous_background: false,
        }
    }

    /// M2: ghi pha video nền + pha nhạc nền của một phần (đối chiếu khi
    /// "Tiếp tục").
    pub fn set_part_phases(&mut self, key: &str, video_phase: f64, bgm_phase: f64) {
        if let Some(p) = self.parts.iter_mut().find(|p| p.key == key) {
            p.video_phase = video_phase.max(0.0);
            p.bgm_phase = bgm_phase.max(0.0);
        }
    }

    /// M2: cờ "video nền nối tiếp" của lần chạy.
    pub fn set_continuous_background(&mut self, on: bool) {
        self.continuous_background = on;
    }

    /// Dựng manifest cho lần chạy mới, nhưng **tái dùng** manifest cũ khi nó
    /// còn hợp lệ: cùng job, cùng vân tay input và cùng danh sách khoá. Đây là
    /// điều kiện để "Tiếp tục" nhiều lần nối tiếp nhau (huỷ → tiếp tục → huỷ
    /// → tiếp tục): nếu dựng mới mỗi lần, cờ `done` của các phần đã xong từ
    /// lần trước bị xoá mất và chúng bị render lại.
    pub fn reuse_or_new(
        job_id: &Uuid,
        old: Option<Self>,
        input_fingerprint: String,
        keys: &[String],
    ) -> Self {
        if let Some(m) = old {
            let same_job = m.job_id == job_id.to_string();
            let same_fp = m.input_fingerprint == input_fingerprint;
            let same_keys = m.parts.len() == keys.len()
                && m.parts.iter().zip(keys).all(|(p, k)| &p.key == k);
            if same_job && same_fp && same_keys {
                return m; // giữ nguyên done/filename của các phần đã xong
            }
        }
        Self::new(job_id, input_fingerprint, keys.to_vec())
    }

    /// Đọc manifest của job; thiếu file / JSON hỏng / version lạ → None.
    pub fn load(job_id: &Uuid) -> Option<Self> {
        let text = std::fs::read_to_string(Self::path(job_id)).ok()?;
        let m: Self = serde_json::from_str(&text).ok()?;
        (m.version == 1).then_some(m)
    }

    pub fn save(&self, job_id: &Uuid) -> Result<(), String> {
        let p = Self::path(job_id);
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&p, text + "\n").map_err(|e| format!("Không ghi {}: {e}", p.display()))
    }

    /// M2: cập nhật manifest của job dưới MỘT khoá toàn cục — các task render
    /// song song (preset giữ nguyên gốc, nhiều preset) cùng ghi pha vào
    /// parts.json nên đọc → sửa → ghi phải được serialise, không thì bản ghi
    /// sau đè mất cập nhật của bản trước. Job không có manifest (không chia
    /// phần) → không làm gì.
    pub fn update(job_id: &Uuid, f: impl FnOnce(&mut PartsManifest)) {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(mut m) = Self::load(job_id) {
            f(&mut m);
            let _ = m.save(job_id);
        }
    }

    /// Đánh dấu một phần đã xong (kèm tên file hiển thị trong kho).
    pub fn mark_done(&mut self, key: &str, filename: &str) {
        if let Some(p) = self.parts.iter_mut().find(|p| p.key == key) {
            p.done = true;
            p.filename = Some(filename.to_string());
        }
    }

    /// Các phần đã xong: (khoá, tên file hiển thị).
    pub fn done_keys(&self) -> Vec<(String, String)> {
        self.parts
            .iter()
            .filter(|p| p.done)
            .filter_map(|p| p.filename.clone().map(|f| (p.key.clone(), f)))
            .collect()
    }

    /// Các phần chưa xong.
    #[allow(dead_code)]
    pub fn pending_keys(&self) -> Vec<String> {
        self.parts.iter().filter(|p| !p.done).map(|p| p.key.clone()).collect()
    }

    /// Đường dẫn file trong kho của một phần: `library/<job>/<preset>__<tên>`
    /// (cùng quy tắc lưu kho của pipeline — xem `post::library_save`).
    pub fn library_file(&self, job_id: &Uuid, key: &str, filename: &str) -> PathBuf {
        let preset = key.split_once(".phan").map(|(b, _)| b).unwrap_or(key);
        super::library_dir()
            .join(job_id.to_string())
            .join(format!("{preset}__{filename}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_on_dinh_va_do_khi_doi() {
        let dir = std::env::temp_dir().join(format!("rvm_manifest_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.wav");
        std::fs::write(&a, b"noi dung").unwrap();
        let files = vec![a.clone()];
        let f1 = PartsManifest::fingerprint("opts", &files);
        assert_eq!(f1, PartsManifest::fingerprint("opts", &files), "ổn định");
        assert_ne!(f1, PartsManifest::fingerprint("opts khac", &files), "đổi options");
        std::fs::write(&a, b"noi dung DA DOI").unwrap();
        assert_ne!(f1, PartsManifest::fingerprint("opts", &files), "đổi nội dung file");
        // File thiếu (đã bị xoá) → vân tay khác.
        let f2 = PartsManifest::fingerprint("opts", &[dir.join("khong-co.bin")]);
        assert_ne!(f1, f2);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn mark_done_va_pending() {
        let mut m = PartsManifest::new(
            &Uuid::new_v4(),
            "abc".into(),
            vec!["fb.phan1".into(), "fb.phan2".into(), "tiktok".into()],
        );
        assert_eq!(m.pending_keys().len(), 3);
        m.mark_done("fb.phan2", "ten_phan02.mp4");
        assert_eq!(m.pending_keys(), vec!["fb.phan1", "tiktok"]);
        assert_eq!(m.done_keys(), vec![("fb.phan2".to_string(), "ten_phan02.mp4".to_string())]);
        m.mark_done("khong-co", "x"); // khoá lạ bị bỏ qua
        assert_eq!(m.done_keys().len(), 1);
    }

    #[test]
    fn reuse_giu_dung_khi_fingerprint_va_keys_khop() {
        let id = Uuid::new_v4();
        let keys = vec!["a.phan1".to_string(), "a.phan2".to_string()];
        let mut old = PartsManifest::new(&id, "fp".into(), keys.clone());
        old.mark_done("a.phan1", "phan01.mp4");

        // Cùng job + fingerprint + keys → GIỮ manifest cũ (done không mất).
        let reused = PartsManifest::reuse_or_new(&id, Some(old.clone()), "fp".into(), &keys);
        assert_eq!(reused.done_keys(), old.done_keys());
        assert_eq!(reused.pending_keys(), vec!["a.phan2".to_string()]);

        // Khác fingerprint (input đổi) / khác keys (kế hoạch đổi) / None → mới.
        let moi = PartsManifest::reuse_or_new(&id, Some(old.clone()), "khac".into(), &keys);
        assert!(moi.done_keys().is_empty());
        let keys2 = vec!["a.phan1".to_string(), "a.phan2".to_string(), "a.phan3".to_string()];
        let moi2 = PartsManifest::reuse_or_new(&id, Some(old), "fp".into(), &keys2);
        assert!(moi2.done_keys().is_empty());
        assert_eq!(moi2.parts.len(), 3);
        let moi3 = PartsManifest::reuse_or_new(&id, None, "fp".into(), &keys);
        assert!(moi3.done_keys().is_empty());
    }

    #[test]
    fn serde_roundtrip_va_version() {
        let id = Uuid::new_v4();
        let mut m = PartsManifest::new(&id, "fp".into(), vec!["p.phan1".into()]);
        m.mark_done("p.phan1", "a.mp4");
        let text = serde_json::to_string(&m).unwrap();
        let back: PartsManifest = serde_json::from_str(&text).unwrap();
        assert_eq!(back, m);
        assert!(text.contains("\"done\":true"));
        // Version lạ → load từ chối.
        let bad = text.replace("\"version\":1", "\"version\":9");
        let bad_m: Result<PartsManifest, _> = serde_json::from_str(&bad);
        assert!(bad_m.is_ok(), "serde vẫn đọc được; chặn version ở load() từ file");
    }

    #[test]
    fn duong_dan_file_trong_kho() {
        let id = Uuid::new_v4();
        let m = PartsManifest::new(&id, "fp".into(), Vec::new());
        let p = m.library_file(&id, "fb.phan2", "ten_phan02.mp4");
        let s = p.to_string_lossy();
        assert!(s.contains(&id.to_string()), "{s}");
        assert!(s.ends_with("fb__ten_phan02.mp4"), "{s}");
        // Phần không chia: khoá chính là preset id.
        let p2 = m.library_file(&id, "tiktok", "x.mp4");
        assert!(p2.to_string_lossy().ends_with("tiktok__x.mp4"));
    }
#[test]
fn m2_pha_va_co_noi_tiep_nen() {
    let id = Uuid::new_v4();
    let mut m = PartsManifest::new(&id, "fp".into(), vec!["fb.phan1".into(), "fb.phan2".into()]);
    // Mặc định: nền nối tiếp tắt, pha 0 (manifest cũ đọc ra đúng như thế).
    assert!(!m.continuous_background);
    assert!(m.parts.iter().all(|p| p.video_phase == 0.0 && p.bgm_phase == 0.0));
    m.set_continuous_background(true);
    m.set_part_phases("fb.phan2", 47.42, 5.0);
    m.set_part_phases("khong-co", 1.0, 1.0); // khoá lạ bị bỏ qua
    assert!(m.continuous_background);
    let p2 = &m.parts[1];
    assert_eq!(p2.video_phase, 47.42);
    assert_eq!(p2.bgm_phase, 5.0);
    assert_eq!(m.parts[0].video_phase, 0.0, "khoá khác không bị đụng");

    // Round-trip giữ đủ trường mới.
    let text = serde_json::to_string(&m).unwrap();
    let back: PartsManifest = serde_json::from_str(&text).unwrap();
    assert_eq!(back, m);
    assert!(text.contains("\"continuous_background\":true"));

    // Manifest CŨ (0.9.1, chưa có trường mới) đọc được: mặc định 0 / false.
    let cu = format!(
        "{{\"version\":1,\"job_id\":\"{}\",\"input_fingerprint\":\"fp\",\"parts\":[{{\"key\":\"fb.phan1\",\"done\":false}}]}}",
        id
    );
    let old: PartsManifest = serde_json::from_str(&cu).unwrap();
    assert_eq!(old.parts[0].key, "fb.phan1");
    assert_eq!(old.parts[0].video_phase, 0.0);
    assert_eq!(old.parts[0].bgm_phase, 0.0);
    assert!(!old.continuous_background, "manifest cũ = hành vi cũ (nền từ đầu)");
}
}
