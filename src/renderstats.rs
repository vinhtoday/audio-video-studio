//! K3: tốc độ render đã đo + ước tính lần xuất kế tiếp.
//!
//! - `RenderStats` lưu trong `<data>/render_stats.json` (trung bình trượt
//!   theo từng job): byte output / giây audio và giây render / giây audio.
//!   Hộp ước tính trước khi xuất (UI) dùng số này; chưa có (job đầu tiên) thì
//!   hộp báo "chưa đo tốc độ" và ước tính thời gian không hiện.
//! - `estimate_export` tính số phần + tổng dung lượng + thời gian ước tính,
//!   và quyết định TỪ CHỐI khi đĩa trống < 1.3 × ước tính dung lượng output
//!   (theo đề bài). Toàn bộ là hàm thuần để unit test từng biên.

use std::path::Path;

/// Trần an toàn khi so đĩa trống với ước tính output (K3) khi kho phải COPY
/// output (ổ không có hard link): file render trong workspace + bản copy vào
/// kho (`library_save`) + bản trong `outputs.zip` = **3 bản cùng lúc**. Hệ số
/// 1,3 cũ chỉ đủ cho một bản → job lớn có thể đầy đĩa ở phút cuối (khi đang
/// nén zip) dù đã qua bước kiểm tra.
pub const DISK_SAFETY_FACTOR: f64 = 3.0;
/// Kho lưu output bằng hard link (cùng inode với file trong workspace, cùng
/// thư mục dữ liệu) → chỉ còn **2 bản**: kho + `outputs.zip`.
pub const DISK_SAFETY_FACTOR_HARDLINK: f64 = 2.0;

/// Hệ số an toàn đang áp dụng trên máy này (xem hai hằng số trên) — đo một
/// lần lúc dùng đầu tiên theo khả năng hard link của thư mục dữ liệu.
pub fn disk_safety_factor() -> f64 {
    if crate::storage::hard_links_supported() { DISK_SAFETY_FACTOR_HARDLINK } else { DISK_SAFETY_FACTOR }
}
/// Cảnh báo khi nhiều phần hơn mức này (đề bài: > 20 phần).
pub const WARN_PARTS: u64 = 20;
/// Cảnh báo khi ước tính thời gian render vượt mức này (đề bài: > 2 giờ).
pub const WARN_RENDER_SECS: f64 = 2.0 * 3600.0;

/// Tốc độ render đã đo từ các job trước — trung bình trượt.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RenderStats {
    /// Byte output trung bình cho mỗi giây audio.
    pub bytes_per_sec: f64,
    /// Giây render trung bình cho mỗi giây audio.
    pub sec_per_sec: f64,
    /// Số job đã góp vào trung bình.
    pub samples: u32,
    /// Số luồng output (preset) trung bình của các job đã đo — để ước tính
    /// đúng khi lần xuất có nhiều preset hơn job đã đo.
    pub streams: f64,
    /// Thời điểm ghi gần nhất (epoch giây) — chỉ để hiển thị.
    pub updated_at: u64,
}

impl RenderStats {
    /// Đọc `<data>/render_stats.json`; thiếu / JSON hỏng / giá trị vô nghĩa → None.
    pub fn load() -> Option<Self> {
        Self::load_from(&stats_path())
    }

    /// Ghi file — bọc Mutex tĩnh để hai job cùng lúc không ghi đè nhau.
    pub fn save(&self) {
        let _g = Self::stats_lock();
        self.save_to(&stats_path());
    }

    /// Khoá toàn cục của render_stats.json — `record_job` giữ khoá qua CẢ
    /// load + record + save để hai job chạy song song (RVM_MAX_JOBS > 1)
    /// không đọc cùng một bản cũ rồi ghi đè mất mẫu của nhau.
    fn stats_lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Ghi nhận một job vừa xong một cách NGUYÊN TỬ: load bản mới nhất từ
    /// đĩa + record + save trong cùng một khoá (dùng cho mọi caller).
    pub fn record_job(bytes_per_sec: f64, sec_per_sec: f64, streams: u32) {
        let _g = Self::stats_lock();
        let mut s = Self::load().unwrap_or_default();
        s.record(bytes_per_sec, sec_per_sec, streams);
        s.save_to(&stats_path());
    }

    fn load_from(path: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(path).ok()?;
        let v: serde_json::Value = serde_json::from_str(&text).ok()?;
        let s = Self {
            bytes_per_sec: v.get("bytes_per_sec")?.as_f64()?,
            sec_per_sec: v.get("sec_per_sec")?.as_f64()?,
            samples: v.get("samples")?.as_u64()? as u32,
            // File cũ (trước khi có streams) không có trường này → coi như 1
            // luồng; sai số chỉ còn tới khi có job mới ghi đè.
            streams: v.get("streams").and_then(|x| x.as_f64()).filter(|n| *n > 0.0).unwrap_or(1.0),
            updated_at: v.get("updated_at").and_then(|x| x.as_u64()).unwrap_or(0),
        };
        (s.samples > 0 && s.bytes_per_sec > 0.0 && s.sec_per_sec > 0.0).then_some(s)
    }

    fn save_to(&self, path: &Path) {
        let v = serde_json::json!({
            "bytes_per_sec": self.bytes_per_sec,
            "sec_per_sec": self.sec_per_sec,
            "samples": self.samples,
            "streams": self.streams,
            "updated_at": self.updated_at,
        });
        if let Err(e) = std::fs::write(path, format!("{v}\n")) {
            tracing::warn!(target: "radio_video_merger::renderstats", "Không ghi {}: {e}", path.display());
        }
    }

    /// Ghi nhận một job vừa xong (trung bình trượt theo số mẫu; giá trị vô
    /// nghĩa — job rỗng — bị bỏ qua). `streams` = số output (preset) của job;
    /// tốc độ được chuẩn hoá về **mỗi luồng** để lần xuất có nhiều preset hơn
    /// không bị ước tính thấp hơn thực tế.
    pub fn record(&mut self, bytes_per_sec: f64, sec_per_sec: f64, streams: u32) {
        if ![bytes_per_sec, sec_per_sec].iter().all(|&v| v > 0.0) || streams == 0 {
            return;
        }
        let n = self.samples as f64;
        let s = streams as f64;
        self.bytes_per_sec = (self.bytes_per_sec * n + bytes_per_sec / s) / (n + 1.0);
        self.sec_per_sec = (self.sec_per_sec * n + sec_per_sec / s) / (n + 1.0);
        self.streams = (self.streams * n + s) / (n + 1.0);
        self.samples += 1;
        self.updated_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
    }

    /// Đã đo đủ để ước tính (ít nhất 1 job).
    pub fn ready(&self) -> bool {
        self.samples > 0 && self.bytes_per_sec > 0.0 && self.sec_per_sec > 0.0
    }

    /// Ước tính tổng byte output cho `audio_sec` giây audio của `streams`
    /// luồng (0 = chưa đo).
    pub fn estimate_bytes(&self, audio_sec: f64, streams: u32) -> u64 {
        if !self.ready() || audio_sec <= 0.0 || streams == 0 {
            0
        } else {
            (self.bytes_per_sec * audio_sec * streams as f64) as u64
        }
    }

    /// Ước tính số giây render cho `audio_sec` giây audio của `streams` luồng
    /// (0 = chưa đo). Đây là TỔNG thời gian CPU; chạy song song sẽ nhanh hơn.
    pub fn estimate_secs(&self, audio_sec: f64, streams: u32) -> f64 {
        if !self.ready() || audio_sec <= 0.0 || streams == 0 {
            0.0
        } else {
            self.sec_per_sec * audio_sec * streams as f64
        }
    }
}

fn stats_path() -> std::path::PathBuf {
    crate::datadir::data_dir().join("render_stats.json")
}

// ---------------------------------------------------------------------------
// K3: phép đo nhanh 3 giây (job đầu tiên chưa có số đo)
// ---------------------------------------------------------------------------

/// Độ dài mẫu của phép đo nhanh — 3 giây như đề bài.
pub const PROBE_SECONDS: f64 = 3.0;
/// Trần thời gian cho phép đo nhanh (giây) — máy quá chậm/lỗi ffmpeg thì bỏ.
const PROBE_TIMEOUT_SECS: u64 = 30;

/// Args ffmpeg của phép đo nhanh (hàm thuần để unit test): 3 giây video
/// 1080×1920 30fps + sine, encode đúng profile phổ biến của app
/// (libx264 veryfast crf 23 — "balanced", aac 192k) — đúng bước tốn thời
/// nhất của một job thật. Màu nền tĩnh + sine cho phép đo rẻ và lặp lại được.
pub fn probe_args(out: &Path) -> Vec<String> {
    let t = format!("{PROBE_SECONDS:.0}");
    [
        "-y",
        "-f", "lavfi", "-i", "color=c=0x1c1c22:s=1080x1920:r=30",
        "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=44100",
        "-map", "0:v:0", "-map", "1:a:0",
        "-t", t.as_str(),
        "-c:v", "libx264", "-preset", "veryfast", "-crf", "23", "-pix_fmt", "yuv420p",
        "-c:a", "aac", "-b:a", "192k",
        "-shortest",
    ]
    .iter()
    .map(|s| s.to_string())
    .chain([out.display().to_string()])
    .collect()
}

/// Chạy phép đo nhanh rồi ghi tốc độ vào RenderStats (dùng khi chưa có job
/// nào: hộp ước tính hiển thị "chưa đo tốc độ" + nút "Đo nhanh 3s"). File
/// mẫu ghi vào thư mục dữ liệu và bị xoá ngay sau khi đo. Trả stats đã cập
/// nhật để route trả về cho UI.
pub async fn quick_probe() -> Result<RenderStats, String> {
    // Hai request đo nhanh cùng lúc sẽ ghi chung một file mẫu và đo lẫn số
    // của nhau → khoá toàn cục, request sau chờ request trước xong rồi đo
    // lại (hoặc dùng luôn kết quả vừa ghi).
    static PROBE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _guard = PROBE_LOCK.lock().await;
    let out = crate::datadir::data_dir().join("render_probe.mp4");
    let _ = std::fs::remove_file(&out);
    let started = std::time::Instant::now();
    let cancel = tokio_util::sync::CancellationToken::new(); // không bao giờ bị huỷ
    let outcome = tokio::time::timeout(
        std::time::Duration::from_secs(PROBE_TIMEOUT_SECS),
        crate::ffmpeg::run_ffmpeg(&probe_args(&out), cancel, |_| {}),
    )
    .await
    .map_err(|_| "Phép đo nhanh quá 30 giây không xong — máy đang bận, thử lại sau.".to_string())?
    .map_err(|e| format!("Không chạy được ffmpeg để đo nhanh: {e}"))?;
    if !outcome.success {
        let tail = outcome.stderr_tail.last().cloned().unwrap_or_default();
        let _ = std::fs::remove_file(&out);
        return Err(format!("Phép đo nhanh lỗi ffmpeg: {tail}"));
    }
    let bytes = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
    let elapsed = started.elapsed().as_secs_f64();
    let _ = std::fs::remove_file(&out);
    if bytes == 0 {
        return Err("Phép đo nhanh lỗi: file mẫu rỗng.".to_string());
    }
    let mut s = RenderStats::load().unwrap_or_default();
    s.record(bytes as f64 / PROBE_SECONDS, elapsed / PROBE_SECONDS, 1);
    s.save();
    Ok(s)
}

/// Ước tính một lần xuất (K3).
#[derive(Debug, Clone, PartialEq)]
pub struct ExportEstimate {
    pub parts: u64,
    /// Tổng dung lượng output ước tính (byte; 0 = chưa đo được).
    pub bytes: u64,
    /// Thời gian render ước tính (giây; 0 = chưa đo được).
    pub secs: f64,
    /// `true` khi có số đo thật của các job trước.
    pub measured: bool,
}

/// Số phần của một preset theo giới hạn lập kế hoạch — cùng công thức với
/// `split::plan_splits` và `splitParts` bên UI: ceil((d − 0.5s)/limit), vừa
/// giới hạn (kể dung sai) thì 1 phần.
pub fn parts_of(audio_sec: f64, limit_sec: f64) -> u64 {
    if ![audio_sec, limit_sec].iter().all(|&v| v > 0.0) {
        return 1;
    }
    if audio_sec <= limit_sec + crate::split::SPLIT_TOLERANCE_SEC {
        return 1;
    }
    (((audio_sec - crate::split::SPLIT_TOLERANCE_SEC) / limit_sec) - 1e-9)
        .ceil()
        .max(1.0) as u64
}

/// Ước tính cả lần xuất (hàm thuần): tổng số phần + dung lượng + thời gian
/// theo tốc độ đã đo. `streams` = số preset/luồng output của lần xuất.
pub fn estimate_export(
    parts_total: u64,
    audio_sec: f64,
    streams: u32,
    stats: &RenderStats,
) -> ExportEstimate {
    ExportEstimate {
        parts: parts_total,
        bytes: stats.estimate_bytes(audio_sec, streams),
        secs: stats.estimate_secs(audio_sec, streams),
        measured: stats.ready(),
    }
}

/// Cảnh báo trước khi xuất (đề bài: > 20 phần hoặc ước tính > 2 giờ) —
/// chỉ NHẮC, không chặn. Trả chuỗi rỗng khi không cần cảnh báo.
pub fn warn_message(est: &ExportEstimate) -> String {
    let mut warns: Vec<String> = Vec::new();
    if est.parts > WARN_PARTS {
        warns.push(format!("{} phần", est.parts));
    }
    if est.measured && est.secs > WARN_RENDER_SECS {
        warns.push(format!("ước tính {:.0} phút render", est.secs / 60.0));
    }
    match warns.len() {
        0 => String::new(),
        _ => format!("Lần xuất này khá lớn: {} — nên cân nhắc preset nhỏ hơn hoặc để máy chạy rảnh.", warns.join(" · ")),
    }
}

/// TỪ CHỐI khi đĩa trống < hệ số an toàn × ước tính dung lượng output (K3).
/// Chưa đo được tốc độ (job đầu) thì không chặn theo ước tính — check_disk_space
/// (input × 3) vẫn bảo vệ như trước. Trả Some(thông báo rõ) khi từ chối.
pub fn disk_refusal(free_bytes: u64, est: &ExportEstimate) -> Option<String> {
    if !est.measured || est.bytes == 0 {
        return None;
    }
    let factor = disk_safety_factor();
    let need = (est.bytes as f64 * factor) as u64;
    if free_bytes < need {
        return Some(format!(
            "Ổ đĩa chỉ còn khoảng {:.1} GB trống nhưng lần xuất này ước tính cần khoảng {:.1} GB output — tức {:.1} GB khi tính cả bản kho và file zip (hệ số an toàn {factor:.0}). Hãy dọn bớt Kho video, chọn preset nhỏ hơn hoặc bớt preset rồi xuất lại.",
            free_bytes as f64 / 1e9,
            est.bytes as f64 / 1e9,
            need as f64 / 1e9
        ));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stats(bytes: f64, secs: f64, samples: u32) -> RenderStats {
        RenderStats { bytes_per_sec: bytes, sec_per_sec: secs, samples, streams: 1.0, updated_at: 0 }
    }

    #[test]
    fn parts_of_cung_cong_thuc_chia_phan() {
        // Cùng biên với split::plan_splits: 1800/180 → 10; 1800.6 → 11.
        assert_eq!(parts_of(0.0, 180.0), 1);
        assert_eq!(parts_of(100.0, 0.0), 1, "không giới hạn → 1");
        assert_eq!(parts_of(180.0, 180.0), 1);
        assert_eq!(parts_of(180.4, 180.0), 1, "trong dung sai");
        assert_eq!(parts_of(180.6, 180.0), 2);
        assert_eq!(parts_of(1800.0, 180.0), 10);
        assert_eq!(parts_of(1800.046, 180.0), 10);
        assert_eq!(parts_of(1800.6, 180.0), 11);
        assert_eq!(parts_of(95.0, 30.0), 4);
        assert_eq!(parts_of(95.0, 60.0), 2);
        // Không chia (strategy none) caller không gọi hàm này; 0 = 1 phần.
    }

    #[test]
    fn record_trung_binh_truot() {
        let mut s = RenderStats::default();
        s.record(100.0, 0.5, 1);
        assert_eq!((s.bytes_per_sec, s.sec_per_sec, s.samples), (100.0, 0.5, 1));
        assert!(s.updated_at > 0);
        s.record(300.0, 1.5, 1);
        assert_eq!((s.bytes_per_sec, s.sec_per_sec, s.samples), (200.0, 1.0, 2));
        // Job 2 preset: tốc độ tổng 600/2 = 300 mỗi luồng.
        s.record(600.0, 3.0, 2);
        assert_eq!(s.samples, 3);
        assert!((s.bytes_per_sec - 233.3333).abs() < 0.01, "{}", s.bytes_per_sec);
        // Giá trị vô nghĩa bị bỏ (kể cả streams = 0).
        let mut bad = RenderStats::default();
        bad.record(0.0, 0.0, 1);
        bad.record(-1.0, 1.0, 1);
        bad.record(1.0, 1.0, 0);
        assert_eq!(bad.samples, 0);
    }

    #[test]
    fn uoc_tin_theo_so_do() {
        let s = stats(1_000_000.0, 0.25, 3); // 1 MB/s audio, render = 1/4 realtime
        let est = estimate_export(10, 1800.0, 1, &s);
        assert_eq!((est.parts, est.bytes, est.secs as u64, est.measured), (10, 1_800_000_000, 450, true));
        // 3 preset → gấp 3 dung lượng và tổng thời gian CPU.
        let est = estimate_export(30, 1800.0, 3, &s);
        assert_eq!((est.bytes, est.secs as u64), (5_400_000_000, 1350));
        // Chưa đo → 0, measured = false.
        let est = estimate_export(10, 1800.0, 3, &RenderStats::default());
        assert_eq!((est.bytes, est.secs, est.measured), (0, 0.0, false));
    }

    #[test]
    fn tu_choi_khi_dia_trong_thap_hon_he_so_an_toan() {
        let est = ExportEstimate { parts: 10, bytes: 1_000_000_000, secs: 100.0, measured: true };
        // Đủ: output × hệ số an toàn của máy (kho hard link → 2, copy → 3).
        let factor = disk_safety_factor();
        assert!(factor == DISK_SAFETY_FACTOR_HARDLINK || factor == DISK_SAFETY_FACTOR, "{factor}");
        let need = (1_000_000_000.0 * factor) as u64;
        assert!(disk_refusal(need, &est).is_none());
        // Thiếu 1 byte → từ chối với thông báo GB.
        let msg = disk_refusal(need - 1, &est).unwrap();
        assert!(msg.contains(&format!("{:.1} GB", need as f64 / 1e9)), "{msg}");
        // Chưa đo → không chặn.
        let est = ExportEstimate { parts: 10, bytes: 0, secs: 0.0, measured: false };
        assert!(disk_refusal(0, &est).is_none());
    }

    #[test]
    fn canh_bao_nhieu_phan_hoac_lau() {
        let est = |parts: u64, secs: f64| ExportEstimate { parts, bytes: 1, secs, measured: true };
        assert_eq!(warn_message(&est(20, 60.0)), "", "đúng 20 phần không cảnh báo");
        assert!(warn_message(&est(21, 60.0)).contains("21 phần"));
        assert!(warn_message(&est(5, 2.0 * 3600.0 + 1.0)).contains("phút render"));
        assert_eq!(warn_message(&est(5, 7200.0)), "", "đúng 2 giờ không cảnh báo");
        // Chưa đo thời gian → chỉ phần mới cảnh báo được.
        let est = ExportEstimate { parts: 5, bytes: 0, secs: 0.0, measured: false };
        assert_eq!(warn_message(&est), "");
    }

    #[test]
    fn ghi_doc_file_roundtrip() {
        let dir = std::env::temp_dir().join(format!("rvm_stats_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.json");
        let mut s = RenderStats::default();
        s.record(123.0, 0.5, 1);
        s.save_to(&path);
        let back = RenderStats::load_from(&path).unwrap();
        assert_eq!(back, s);
        // Giá trị vô nghĩa trong file → None (không tin số rác).
        std::fs::write(&path, "{\"bytes_per_sec\":0,\"sec_per_sec\":0,\"samples\":1}").unwrap();
        assert!(RenderStats::load_from(&path).is_none());
        assert!(RenderStats::load_from(&dir.join("khong-co.json")).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn probe_args_dung_thong_so_encode() {
        let out = std::path::Path::new("/tmp/x/probe.mp4");
        let a = probe_args(out);
        let s = a.join(" ");
        // Đúng 3 giây — đề bài.
        assert!(a.windows(2).any(|w| w[0] == "-t" && w[1] == "3"), "thiếu -t 3: {s}");
        // Đúng thông số phổ biến của app: 1080×1920, libx264 veryfast crf 23, aac 192k.
        assert!(s.contains("s=1080x1920"), "thiếu kích thước dọc: {s}");
        assert!(s.contains("-c:v libx264 -preset veryfast -crf 23 -pix_fmt yuv420p"), "{s}");
        assert!(s.contains("-c:a aac -b:a 192k"), "{s}");
        // File cuối cùng là đích ghi; hai nguồn đều là lavfi (không đụng
        // file input của người dùng).
        assert_eq!(a.last().map(|s| s.as_str()), Some("/tmp/x/probe.mp4"));
        assert_eq!(a.iter().filter(|x| *x == "lavfi").count(), 2);
    }
}
