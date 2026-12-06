//! F3: nhận dạng giọng nói chạy LOCAL bằng whisper.cpp (`whisper-cli`) —
//! engine mặc định, không gửi audio ra ngoài. Engine online (`z-ai asr`) vẫn
//! giữ làm lựa chọn phụ (xem `jobs.rs::generate_srt_auto`).
//!
//! Cơ chế tìm `whisper-cli` giống sidecar ffmpeg: biến môi trường
//! `RVM_WHISPER_CLI_PATH` → thư mục dữ liệu → PATH. Không tự tải binary
//! không rõ nguồn — chỉ hướng dẫn cài theo hệ điều hành. Model thì tự tải
//! (bảng checksum trong code, tải tiếp tục được, huỷ được).
//!
//! Cờ thật của bản `whisper-cli` đã cài được dò bằng `--help` lúc khởi động
//! (cache bằng `OnceLock`) — không hard-code cờ có thể không tồn tại.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use tokio_util::sync::CancellationToken;

use crate::cues::{AsrSegment, WordTiming};

// ---------------------------------------------------------------------------
// Bảng model — SHA-256 và số byte lấy đúng từ manifest chính thức của
// ggerganov/whisper.cpp trên Hugging Face (các file LFS ghi oid = SHA-256).
// ---------------------------------------------------------------------------

/// Một model whisper multilingual hỗ trợ chính thức.
pub struct AsrModel {
    pub id: &'static str,
    /// Tên file trong thư mục `models/` của thư mục dữ liệu.
    pub file: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
    /// Ghi chú độ chính xác / tốc độ / dung lượng (UI hiển thị).
    pub note: &'static str,
}

pub const MODELS: [AsrModel; 4] = [
    AsrModel {
        id: "tiny",
        file: "ggml-tiny.bin",
        bytes: 77_691_713,
        sha256: "be07e048e1e599ad46341c8d2a135645097a538221678b7acdd1b1919c6e1b21",
        note: "Nhanh nhất, chính xác thấp — chỉ nên thử nhanh (~74 MiB)",
    },
    AsrModel {
        id: "base",
        file: "ggml-base.bin",
        bytes: 147_951_465,
        sha256: "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe",
        note: "Cân bằng nhẹ, chậm hơn tiny một chút (~141 MiB)",
    },
    AsrModel {
        id: "small",
        file: "ggml-small.bin",
        bytes: 487_601_967,
        sha256: "1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b",
        note: "Mặc định cho tiếng Việt: chính xác tốt, chậm hơn (~465 MiB)",
    },
    AsrModel {
        id: "medium",
        file: "ggml-medium.bin",
        bytes: 1_533_763_059,
        sha256: "6c14d5adee5f86394037b4e4e8b59f1673b6cee10e3cf0b11bbdbee79c156208",
        note: "Chính xác cao nhất nhưng chậm và nặng (~1.4 GiB)",
    },
];

/// Model mặc định cho tiếng Việt.
pub const DEFAULT_MODEL_ID: &str = "small";
/// Ngôn ngữ mặc định.
pub const DEFAULT_LANGUAGE: &str = "vi";
/// Biến môi trường chỉnh số luồng CPU của whisper.
pub const THREADS_ENV: &str = "RVM_ASR_THREADS";

pub fn model_by_id(id: &str) -> Option<&'static AsrModel> {
    MODELS.iter().find(|m| m.id == id)
}

/// Thư mục `models/` trong thư mục dữ liệu (file model sống ở đây).
pub fn models_dir() -> PathBuf {
    crate::datadir::data_dir().join("models")
}

pub fn model_path(m: &AsrModel) -> PathBuf {
    models_dir().join(m.file)
}

fn model_url(m: &AsrModel) -> String {
    format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/{}", m.file)
}

/// Số luồng CPU cho whisper: `RVM_ASR_THREADS` (1..=32), mặc định = số lõi.
pub fn threads_from_env() -> usize {
    std::env::var(THREADS_ENV)
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|n| (1..=32).contains(n))
        .unwrap_or_else(|| std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2))
}

// ---------------------------------------------------------------------------
// Tìm whisper-cli
// ---------------------------------------------------------------------------

static WHISPER_BIN: OnceLock<Option<PathBuf>> = OnceLock::new();
static FLAGS: OnceLock<WhisperFlags> = OnceLock::new();

/// Đường dẫn `whisper-cli` (env → thư mục dữ liệu → PATH); None khi chưa cài.
pub fn whisper_cli_path() -> Option<PathBuf> {
    WHISPER_BIN
        .get_or_init(|| {
            if let Some(p) = std::env::var_os("RVM_WHISPER_CLI_PATH") {
                if !p.is_empty() {
                    return Some(PathBuf::from(p));
                }
            }
            for name in exe_names() {
                let p = crate::datadir::data_dir().join(name);
                if p.is_file() {
                    return Some(p);
                }
            }
            for name in exe_names() {
                if let Some(p) = crate::ffmpeg::which_in_path(Path::new(name)) {
                    return Some(p);
                }
            }
            None
        })
        .clone()
}

fn exe_names() -> [&'static str; 2] {
    if cfg!(windows) {
        ["whisper-cli.exe", "whisper-cli"]
    } else {
        ["whisper-cli", "whisper-cli.exe"]
    }
}

/// Hướng dẫn cài whisper-cli theo hệ điều hành — KHÔNG tự tải binary.
pub fn whisper_install_guide() -> String {
    let dir = crate::datadir::data_dir();
    match crate::ffmpeg::HostOs::current() {
        crate::ffmpeg::HostOs::Windows => format!(
            "Chưa tìm thấy whisper-cli (whisper.cpp).\n\
             Cài trên Windows:\n\
             1. Tải bản phát hành chính thức tại https://github.com/ggerganov/whisper.cpp/releases\n\
             2. Giải nén, rồi ĐẶT whisper-cli.exe vào:\n   {}\n\
                hoặc thêm thư mục chứa nó vào biến PATH.\n\
             Sau đó mở lại app — model sẽ được tự tải ở lần dùng đầu tiên.",
            dir.display()
        ),
        crate::ffmpeg::HostOs::Macos => format!(
            "Chưa tìm thấy whisper-cli (whisper.cpp).\n\
             Cài trên macOS:\n\
             \x20   brew install whisper-cpp\n\
             hoặc build từ mã nguồn theo https://github.com/ggerganov/whisper.cpp\n\
             rồi đặt whisper-cli vào PATH hoặc vào:\n   {}",
            dir.display()
        ),
        crate::ffmpeg::HostOs::Linux => format!(
            "Chưa tìm thấy whisper-cli (whisper.cpp).\n\
             Cài trên Linux (build từ mã nguồn chính thức):\n\
             \x20   git clone https://github.com/ggerganov/whisper.cpp && cd whisper.cpp\n\
             \x20   cmake -B build && cmake --build build -j --config Release\n\
             rồi đặt build/bin/whisper-cli vào PATH hoặc vào:\n   {}",
            dir.display()
        ),
    }
}

// ---------------------------------------------------------------------------
// Dò cờ thật của bản whisper-cli đã cài (từ `--help`, cache)
// ---------------------------------------------------------------------------

/// Cờ của bản whisper-cli đang cài — chỉ dùng cờ THẬT có trong --help.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WhisperFlags {
    /// `-oj`: JSON có segment + mốc thời gian.
    pub json: bool,
    /// `-ojf`: JSON đầy đủ — thêm TOKEN, từ đó suy ra mốc từng từ.
    pub json_full: bool,
    /// `-l`: chọn ngôn ngữ ('auto' = tự phát hiện).
    pub language: bool,
    /// `-t`: số luồng CPU.
    pub threads: bool,
    /// `-m`: đường dẫn model.
    pub model: bool,
    /// `-of`: đường dẫn output (không có đuôi).
    pub output_file: bool,
    /// `-pp`: in tiến độ phần trăm ra stderr.
    pub print_progress: bool,
}

/// Đổi cờ từ chuỗi `--help` (pure — unit test dùng chuỗi help thật làm fixture).
pub fn flags_from_help(help: &str) -> WhisperFlags {
    let has = |long: &str, short: &str| {
        help.split_whitespace().map(|t| t.trim_matches(',')).any(|t| t == long || t == short)
    };
    WhisperFlags {
        json: has("--output-json", "-oj"),
        json_full: has("--output-json-full", "-ojf"),
        language: has("--language", "-l"),
        threads: has("--threads", "-t"),
        model: has("--model", "-m"),
        output_file: has("--output-file", "-of"),
        print_progress: has("--print-progress", "-pp"),
    }
}

/// Chạy `whisper-cli --help` (một lần, cache) — thiếu binary → cờ rỗng.
pub async fn detect_flags() -> WhisperFlags {
    if let Some(f) = FLAGS.get() {
        return *f;
    }
    let f = tokio::task::spawn_blocking(|| {
        let Some(bin) = whisper_cli_path() else {
            return WhisperFlags::default();
        };
        match std::process::Command::new(bin).arg("--help").output() {
            Ok(out) => {
                let text = format!(
                    "{}\n{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
                flags_from_help(&text)
            }
            Err(_) => WhisperFlags::default(),
        }
    })
    .await
    .unwrap_or_default();
    let _ = FLAGS.set(f);
    f
}


// ---------------------------------------------------------------------------
// SHA-256 (tự viết, streaming — không thêm dependency; vector chuẩn có test)
// ---------------------------------------------------------------------------

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// SHA-256 streaming (FIPS 180-4) — dùng kiểm tra model tải về.
#[derive(Clone)]
pub struct Sha256 {
    state: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total: u64,
}

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256 {
    pub fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            buf: [0u8; 64],
            buf_len: 0,
            total: 0,
        }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.total = self.total.wrapping_add(data.len() as u64);
        if self.buf_len > 0 {
            let need = 64 - self.buf_len;
            let take = need.min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                self.block(&block);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            self.block(&block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    pub fn finalize(mut self) -> [u8; 32] {
        let bit_len = self.total.wrapping_mul(8);
        self.update(&[0x80]);
        while self.buf_len != 56 {
            self.update(&[0]);
        }
        // update đã cộng length của padding vào total nhưng bit_len tính trước.
        let mut block = self.buf;
        block[56..64].copy_from_slice(&bit_len.to_be_bytes());
        self.block(&block);
        let mut out = [0u8; 32];
        for (i, w) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&w.to_be_bytes());
        }
        out
    }

    fn block(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for (i, chunk) in block.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for (i, k) in SHA256_K.iter().enumerate() {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(*k)
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }
}

/// Vector chuẩn nằm trong unit test; chạy thật hash file bằng [`sha256_file`].
#[cfg_attr(not(test), allow(dead_code))]
pub fn sha256_hex(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    hex(&h.finalize())
}

/// Hash file theo từng khối (model 1.4 GiB không được đọc trọn vào RAM).
pub fn sha256_file(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).map_err(|e| format!("không mở được file: {e}"))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = f.read(&mut buf).map_err(|e| format!("đọc lỗi: {e}"))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

// ---------------------------------------------------------------------------
// Tải model (chỉ model — KHÔNG tải binary whisper-cli)
// ---------------------------------------------------------------------------

/// Đảm bảo model có mặt trong `models/`: đã có thì dùng ngay; thiếu thì tải
/// bằng curl/wget (tiếp tục từ file .part cũ), báo tiến độ 0–100 qua
/// `on_progress`, huỷ được, tải xong kiểm số byte + SHA-256.
pub async fn ensure_model(
    m: &AsrModel,
    cancel: &CancellationToken,
    on_progress: &(dyn Fn(f64) + Send + Sync),
) -> Result<PathBuf, String> {
    let dir = models_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Không tạo được thư mục model: {e}"))?;
    let final_path = model_path(m);
    if let Ok(md) = std::fs::metadata(&final_path) {
        if md.len() == m.bytes {
            on_progress(100.0);
            return Ok(final_path);
        }
        // Sai cỡ → xoá tải lại (file hỏng/đứt giữa chừng).
        let _ = std::fs::remove_file(&final_path);
    }
    let part = dir.join(format!("{}.part", m.file));
    let url = model_url(m);

    if !which_download_tool("curl") {
        return Err("Không tìm thấy curl — cần curl để tải model (kiểm tra cài đặt).".to_string());
    }
    // -C - : tiếp tục từ số byte đã có trong .part (tải tiếp sau khi huỷ).
    let mut child = tokio::process::Command::new("curl")
        .args(["-L", "--fail", "-sS", "-C", "-"])
        .arg("-o")
        .arg(&part)
        .arg(&url)
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("Không chạy được curl để tải model: {e}"))?;

    loop {
        if let Some(st) = child
            .try_wait()
            .map_err(|e| format!("kiểm tra curl lỗi: {e}"))?
        {
            if !st.success() {
                // curl: 6/7 không kết nối được, 28 hết thời gian chờ.
                let hint = matches!(st.code(), Some(6) | Some(7) | Some(28))
                    .then_some(" — kiểm tra kết nối mạng")
                    .unwrap_or("");
                return Err(format!("Tải model {} không thành công{hint}.", m.id));
            }
            break;
        }
        if cancel.is_cancelled() {
            let _ = child.kill().await;
            return Err("Đã huỷ tải model.".to_string());
        }
        if let Ok(md) = std::fs::metadata(&part) {
            on_progress((md.len() as f64 / m.bytes as f64 * 100.0).min(99.0));
        }
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    }
    let size = std::fs::metadata(&part).map_err(|e| format!("Model tải về không đọc được: {e}"))?.len();
    if size != m.bytes {
        return Err(format!(
            "Model tải về không đủ ({size}/{} byte) — chạy lại để tải tiếp.",
            m.bytes
        ));
    }
    on_progress(99.0);
    let hash = sha256_file(&part)?;
    if !hash.eq_ignore_ascii_case(m.sha256) {
        let _ = std::fs::remove_file(&part);
        return Err(format!(
            "SHA-256 của model {} không khớp bảng checksum — file đã bị xoá, thử tải lại.",
            m.id
        ));
    }
    std::fs::rename(&part, &final_path).map_err(|e| format!("Không lưu được model: {e}"))?;
    on_progress(100.0);
    tracing::info!(model = m.id, bytes = m.bytes, "Đã tải và kiểm tra model ASR");
    Ok(final_path)
}

fn which_download_tool(tool: &str) -> bool {
    crate::ffmpeg::which_in_path(Path::new(tool)).is_some()
}

// ---------------------------------------------------------------------------
// Chạy whisper-cli
// ---------------------------------------------------------------------------

/// Tuỳ chọn một lần nhận dạng local.
pub struct LocalAsrOpts<'a> {
    pub model_path: &'a Path,
    /// "vi", "en"… hoặc "auto" (tự phát hiện).
    pub language: &'a str,
    pub threads: usize,
    /// Thư mục ghi file trung gian (JSON output của whisper).
    pub work_dir: PathBuf,
    /// Cờ thật của bản đã cài (từ `--help`).
    pub flags: WhisperFlags,
}

/// Kết quả một lần chạy whisper: segment có mốc + (tuỳ chọn) mốc từng từ.
#[derive(Debug, Default)]
pub struct LocalAsrRun {
    pub segments: Vec<AsrSegment>,
    /// -ojf có sẵn thì whisper trả TOKEN → đã gom thành từ.
    pub has_words: bool,
}

/// Nhận dạng MỘT file (đã là wav 16 kHz mono sau trim). `outbase` là tiền tố
/// output (whisper ghi `<outbase>.json` khi có cờ JSON).
pub async fn transcribe_local(
    wav: &Path,
    outbase: &Path,
    opts: &LocalAsrOpts<'_>,
    cancel: &CancellationToken,
    on_progress: &(dyn Fn(f64) + Send + Sync),
) -> Result<LocalAsrRun, String> {
    let bin = whisper_cli_path().ok_or_else(|| format!(
        "whisper-cli chưa cài — không chạy được ASR local.\n{}",
        whisper_install_guide()
    ))?;
    let flags = opts.flags;
    let mut cmd = tokio::process::Command::new(bin);
    cmd.arg("-m").arg(opts.model_path)
        .arg("-f").arg(wav)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    if flags.output_file {
        cmd.arg("-of").arg(outbase);
    }
    if flags.json_full {
        cmd.arg("-ojf");
    } else if flags.json {
        cmd.arg("-oj");
    }
    if flags.language && !opts.language.is_empty() {
        cmd.arg("-l").arg(opts.language);
    }
    if flags.threads {
        cmd.arg("-t").arg(opts.threads.to_string());
    }
    if flags.print_progress {
        cmd.arg("-pp");
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Không chạy được whisper-cli: {e}"))?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    // Đọc song song: stdout (fallback segment) + stderr (tiến độ % gửi qua
    // kênh — task đọc không giữ tham chiếu ngoài on_progress).
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<f64>();
    let out_task = tokio::spawn(async move {
        match stdout {
            Some(s) => {
                use tokio::io::AsyncReadExt;
                let mut buf = String::new();
                let mut r = s;
                let _ = r.read_to_string(&mut buf).await;
                buf
            }
            None => String::new(),
        }
    });
    let err_task = tokio::spawn(async move {
        if let Some(s) = stderr {
            use tokio::io::{AsyncBufReadExt, BufReader};
            let mut lines = BufReader::new(s).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if let Some(p) = parse_progress(&line) {
                    let _ = tx.send(p);
                }
            }
        }
    });

    loop {
        if let Some(st) = child.try_wait().map_err(|e| format!("kiểm tra whisper lỗi: {e}"))? {
            let stdout_text = out_task.await.unwrap_or_default();
            let _ = err_task.await;
            if cancel.is_cancelled() {
                return Err("Đã huỷ nhận dạng.".to_string());
            }
            if !st.success() {
                return Err(format!(
                    "whisper-cli thoát với mã {}: {}",
                    st.code().unwrap_or(-1),
                    stdout_text.chars().take(300).collect::<String>()
                ));
            }
            return finish_run(outbase, &stdout_text, flags);
        }
        if cancel.is_cancelled() {
            let _ = child.kill().await;
            return Err("Đã huỷ nhận dạng.".to_string());
        }
        while let Ok(p) = rx.try_recv() {
            on_progress(p);
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
}

/// Chọn nguồn kết quả theo cờ: JSON đầy đủ → JSON segment → stdout.
fn finish_run(outbase: &Path, stdout_text: &str, flags: WhisperFlags) -> Result<LocalAsrRun, String> {
    let json_path = outbase.with_extension("json");
    if (flags.json_full || flags.json) && json_path.is_file() {
        let text = std::fs::read_to_string(&json_path)
            .map_err(|e| format!("Không đọc được JSON whisper: {e}"))?;
        let segments = parse_whisper_json(&text)?;
        let has_words = flags.json_full && segments.iter().any(|s| !s.words.is_empty());
        return Ok(LocalAsrRun { segments, has_words });
    }
    Ok(LocalAsrRun { segments: parse_whisper_stdout(stdout_text), has_words: false })
}

/// Nhận dạng NHIỀU file rồi cộng dồn mốc thời gian đúng theo trục thời gian
/// đầu ra (giống render: các file nối tiếp nhau sau khi trim).
pub async fn transcribe_timeline(
    files: &[PathBuf],
    opts: &LocalAsrOpts<'_>,
    cancel: &CancellationToken,
    on_progress: &(dyn Fn(f64) + Send + Sync),
) -> Result<Vec<AsrSegment>, String> {
    let mut out: Vec<AsrSegment> = Vec::new();
    let mut offset = 0.0f64;
    let total = files.len().max(1);
    for (i, wav) in files.iter().enumerate() {
        let outbase = opts.work_dir.join(format!("whisper_{i:03}"));
        let run = transcribe_local(wav, &outbase, opts, cancel, &|p| {
            on_progress(((i as f64) + p / 100.0) / total as f64 * 100.0);
        })
        .await?;
        let dur = wav16k_duration(wav)?;
        for mut seg in run.segments {
            seg.start += offset;
            seg.end += offset;
            for w in &mut seg.words {
                w.start += offset;
                w.end += offset;
            }
            out.push(seg);
        }
        offset += dur;
    }
    Ok(out)
}

/// Độ dài một file WAV PCM 16 kHz mono (kích thước / 32000 byte mỗi giây).
pub fn wav16k_duration(path: &Path) -> Result<f64, String> {
    if let Ok(md) = std::fs::metadata(path) {
        // Header chuẩn 44 byte; sai lệch vài chục byte không đáng kể với mốc.
        let data = md.len().saturating_sub(44);
        return Ok(data as f64 / 32000.0);
    }
    Err("Không đọc được file wav 16k".to_string())
}

/// "whisper_print_progress_callback: progress = 42" → 42.0.
pub fn parse_progress(line: &str) -> Option<f64> {
    let idx = line.rfind("progress")?;
    let rest = line[idx + "progress".len()..].trim_start_matches(['=', ' ']);
    let num: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    let p: f64 = num.parse().ok()?;
    (0.0..=100.0).contains(&p).then_some(p)
}

// ---------------------------------------------------------------------------
// Phân tích kết quả (hàm thuần, có unit test)
// ---------------------------------------------------------------------------

/// Đổi JSON của `-oj`/`-ojf` thành segment (kèm từ khi có TOKEN).
pub fn parse_whisper_json(text: &str) -> Result<Vec<AsrSegment>, String> {
    let v: serde_json::Value =
        serde_json::from_str(text).map_err(|e| format!("JSON whisper không hợp lệ: {e}"))?;
    let arr = v
        .get("transcription")
        .and_then(|t| t.as_array())
        .ok_or("JSON whisper thiếu mảng \"transcription\"")?;
    let mut out = Vec::new();
    for seg in arr {
        let ms = |key: &str| -> f64 {
            seg.get("offsets")
                .and_then(|o| o.get(key))
                .and_then(|x| x.as_f64())
                .unwrap_or(0.0)
                / 1000.0
        };
        let text = seg.get("text").and_then(|t| t.as_str()).unwrap_or_default().trim().to_string();
        if text.is_empty() {
            continue;
        }
        let words = seg
            .get("tokens")
            .and_then(|t| t.as_array())
            .map(|t| words_from_tokens(t))
            .unwrap_or_default();
        out.push(AsrSegment { start: ms("from"), end: ms("to"), text, words });
    }
    Ok(out)
}

/// Gom TOKEN của whisper thành mốc từng từ: token bắt đầu bằng "▁"/" " mở từ
/// mới, dấu câu dính vào từ hiện tại, token đặc biệt `[_BEG_]`/`[_TT_506]` bị
/// bỏ. (pure — unit test)
pub fn words_from_tokens(tokens: &[serde_json::Value]) -> Vec<WordTiming> {
    let mut words: Vec<WordTiming> = Vec::new();
    let mut text = String::new();
    let mut start: Option<f64> = None;
    let mut end = 0.0f64;
    let ms = |t: &serde_json::Value, key: &str| -> f64 {
        t.get("offsets")
            .and_then(|o| o.get(key))
            .and_then(|x| x.as_f64())
            .unwrap_or(0.0)
            / 1000.0
    };
    let flush = |text: &mut String, start: &mut Option<f64>, end: &mut f64, words: &mut Vec<WordTiming>| {
        let clean = text.trim().to_string();
        if !clean.is_empty() {
            if let Some(s) = *start {
                words.push(WordTiming { start: s, end: end.max(s), text: clean });
            }
        }
        text.clear();
        *start = None;
        *end = 0.0;
    };
    for t in tokens {
        let raw = t.get("text").and_then(|x| x.as_str()).unwrap_or_default();
        if raw.is_empty() {
            continue;
        }
        if raw.starts_with('[') && raw.ends_with(']') {
            continue; // token đặc biệt của whisper
        }
        let from = ms(t, "from");
        let to = ms(t, "to");
        let starts_word = raw.starts_with('▁') || raw.starts_with(' ');
        if starts_word && !text.is_empty() {
            flush(&mut text, &mut start, &mut end, &mut words);
        }
        let piece = raw.trim_start_matches(['▁', ' ']);
        if piece.chars().all(char::is_whitespace) {
            continue;
        }
        // Dấu câu mồ côi đứng trước từ đầu tiên → bỏ, không tạo "từ" toàn dấu.
        if text.is_empty()
            && piece.chars().all(|c| {
                matches!(c, '.' | ',' | '!' | '?' | ';' | ':' | '…' | '。' | '，' | '！' | '？')
            })
        {
            continue;
        }
        start.get_or_insert(from);
        text.push_str(piece);
        end = end.max(to);
    }
    flush(&mut text, &mut start, &mut end, &mut words);
    words
}

/// Fallback: đọc segment từ dòng stdout `[00:00:00.000 --> 00:00:05.000] chữ`.
pub fn parse_whisper_stdout(text: &str) -> Vec<AsrSegment> {
    let mut out = Vec::new();
    for line in text.lines() {
        let Some(rest) = line.trim().strip_prefix('[') else { continue };
        let Some((stamp, tail)) = rest.split_once(']') else { continue };
        let Some((a, b)) = stamp.split_once("-->") else { continue };
        let (Some(s), Some(e)) =
            (crate::subtitle::parse_stamp(a.trim()), crate::subtitle::parse_stamp(b.trim()))
        else {
            continue;
        };
        let t = tail.trim().to_string();
        if !t.is_empty() && e > s {
            out.push(AsrSegment { start: s, end: e, text: t, words: Vec::new() });
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;

    /// Trích đoạn help THẬT của whisper-cli (v5, examples/cli/README.md) làm
    /// fixture — chỉ giữ các dòng liên quan cho ngắn gọn.
    const HELP_MAU: &str = "\
usage: ./build/bin/whisper-cli [options] file0 file1 ...
options:
  -h,        --help              [default] show this help message and exit
  -t N,      --threads N         [4      ] number of threads to use during computation
  -ml N,     --max-len N         [0      ] maximum segment length in characters
  -oj,       --output-json       [false  ] output result in a JSON file
  -ojf,      --output-json-full  [false  ] include more information in the JSON file
  -of FNAME, --output-file FNAME [       ] output file path (without file extension)
  -pp,       --print-progress    [false  ] print progress
  -nt,       --no-timestamps     [false  ] do not print timestamps
  -l LANG,   --language LANG     [en     ] spoken language ('auto' for auto-detect)
  -m FNAME,  --model FNAME       [models/ggml-base.en.bin] model path
  -f FNAME,  --file FNAME        [       ] input audio file path";

    /// Help bản CŨ (trước v5): không có -ojf/-pp nhưng vẫn có -oj/-l/-t/-m.
    const HELP_CU: &str = "\
usage: ./main [options] file0.wav
  -t N,      --threads N
  -oj,       --output-json
  -l LANG,   --language LANG
  -m FNAME,  --model FNAME
  -f FNAME,  --file FNAME";

    #[test]
    fn do_co_tu_help_that_va_ban_cu() {
        let f = flags_from_help(HELP_MAU);
        assert!(f.json && f.json_full && f.language && f.threads && f.model && f.output_file && f.print_progress);
        // Bản cũ: thiếu -ojf và -pp nhưng các cờ kia vẫn nhận đúng.
        let old = flags_from_help(HELP_CU);
        assert!(old.json && old.language && old.threads && old.model);
        assert!(!old.json_full && !old.output_file && !old.print_progress);
        // --output-json không bị nhầm thành --output-json-full (token tách bạch).
        assert!(!flags_from_help(HELP_CU).json_full);
    }

    #[test]
    fn bang_model_checksum_va_phep_anhxa() {
        assert_eq!(MODELS.len(), 4);
        let ids: Vec<&str> = MODELS.iter().map(|m| m.id).collect();
        assert_eq!(ids, ["tiny", "base", "small", "medium"]);
        let mut seen = std::collections::HashSet::new();
        for m in MODELS.iter() {
            assert_eq!(m.sha256.len(), 64, "SHA-256 phải đủ 64 ký tự hex: {}", m.id);
            assert!(m.sha256.chars().all(|c| c.is_ascii_hexdigit()));
            assert!(m.bytes > 0 && !m.note.is_empty());
            assert_eq!(m.file, format!("ggml-{}.bin", m.id));
            assert_eq!(model_path(m), models_dir().join(m.file));
            seen.insert(m.sha256);
        }
        assert_eq!(seen.len(), 4, "checksum 4 model phải khác nhau");
        assert_eq!(DEFAULT_MODEL_ID, "small");
        assert_eq!(model_by_id("small").unwrap().file, "ggml-small.bin");
        assert!(model_by_id("large").is_none());
        assert_eq!(model_url(&MODELS[0]), "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny.bin");
    }

    #[test]
    fn sha256_vector_chuan() {
        // Vector FIPS 180-4 + vector đa khối — không tự chế số.
        assert_eq!(sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        assert_eq!(
            sha256_hex(b"The quick brown fox jumps over the lazy dog"),
            "d7a8fbb307d7809469ca9abcb0082e4f8d5651e46d3cdb762d02d0bf37c9e592"
        );
        let long = vec![b'a'; 1000];
        assert_eq!(sha256_hex(&long), "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3");
        // Cập nhật theo từng mảnh nhỏ phải ra cùng kết quả một lần.
        let mut h = Sha256::new();
        h.update(b"ab");
        h.update(b"cd");
        assert_eq!(hex(&h.finalize()), sha256_hex(b"abcd"));
    }

    #[test]
    fn sha256_file_doc_theo_khoi() {
        let dir = std::env::temp_dir().join("rvm_sha_test");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("noidung.bin");
        std::fs::write(&p, vec![7u8; 100_000]).unwrap();
        assert_eq!(sha256_file(&p).unwrap(), sha256_hex(&vec![7u8; 100_000]));
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn words_tu_token_cua_whisper() {
        let tok = |text: &str, from: u64, to: u64| {
            serde_json::json!({ "text": text, "offsets": { "from": from, "to": to } })
        };
        let tokens = [
            tok("[_BEG_]", 0, 0),
            tok("▁Buổi", 0, 400),
            tok("▁sáng", 400, 700),
            tok(",", 700, 720),
            tok("▁thứ", 720, 1000),
            tok("▁hai", 1000, 1300),
            tok(".", 1300, 1320),
            tok("[_EOT_]", 1320, 1320),
        ];
        let w = words_from_tokens(&tokens);
        let texts: Vec<&str> = w.iter().map(|x| x.text.as_str()).collect();
        assert_eq!(texts, ["Buổi", "sáng,", "thứ", "hai."]);
        assert_eq!((w[0].start, w[0].end), (0.0, 0.4));
        assert_eq!((w[1].start, w[1].end), (0.4, 0.72));
        assert_eq!((w[3].start, w[3].end), (1.0, 1.32));
        // Dấu câu đứng trước từ đầu → bỏ, không tạo từ rỗng.
        let only_punct = [tok(".", 0, 10), tok("▁Xin", 10, 400)];
        let w2 = words_from_tokens(&only_punct);
        assert_eq!(w2.len(), 1);
        assert_eq!(w2[0].text, "Xin");
        // Token kiểu " từ" (dấu cách thay vì ▁) cũng nhận ra ranh giới từ.
        let space = [tok(" Một", 0, 300), tok(" hai", 300, 600)];
        let w3 = words_from_tokens(&space);
        assert_eq!(w3.len(), 2);
        assert_eq!(w3[0].text, "Một");
    }

    #[test]
    fn parse_whisper_json_day_du() {
        let full = r#"{
            "result": "success",
            "transcription": [
              { "offsets": {"from": 0, "to": 5000}, "text": " Buổi sáng thứ hai",
                "tokens": [
                  {"text": "[_BEG_]", "offsets": {"from": 0, "to": 0}},
                  {"text": " Buổi", "offsets": {"from": 0, "to": 1500}},
                  {"text": " sáng", "offsets": {"from": 1600, "to": 3000}}
                ] },
              { "offsets": {"from": 5200, "to": 8000}, "text": " thời tiết đẹp" }
            ] }"#;
        let segs = parse_whisper_json(full).unwrap();
        assert_eq!(segs.len(), 2);
        assert_eq!((segs[0].start, segs[0].end, segs[0].text.as_str()), (0.0, 5.0, "Buổi sáng thứ hai"));
        assert_eq!(segs[0].words.len(), 2);
        assert_eq!(segs[0].words[1].text, "sáng");
        assert_eq!(segs[1].words.len(), 0);
        // Không có mảng transcription → lỗi rõ ràng.
        assert!(parse_whisper_json("{}").is_err());
    }

    #[test]
    fn parse_stdout_fallback() {
        let out = "whisper_init_from_file_with_params_no_state: loading model\n\
                   system_info: n_threads = 4\n\
                   [00:00:00.000 --> 00:00:05.000]  Buổi sáng thứ hai\n\
                   [00:00:05.500 --> 00:00:09.000]  Thời tiết đẹp\n\
                   ] dòng lạ [00:00:01.000 --> 00:00:02.000] không tính";
        let segs = parse_whisper_stdout(out);
        assert_eq!(segs.len(), 2);
        assert_eq!((segs[0].start, segs[0].end, segs[0].text.as_str()), (0.0, 5.0, "Buổi sáng thứ hai"));
        assert_eq!((segs[1].start, segs[1].end, segs[1].text.as_str()), (5.5, 9.0, "Thời tiết đẹp"));
        assert!(segs.iter().all(|s| s.words.is_empty()));
    }

    #[test]
    fn doc_tien_do_stderr() {
        assert_eq!(parse_progress("whisper_print_progress_callback: progress = 42"), Some(42.0));
        assert_eq!(parse_progress("whisper_print_progress_callback: progress = 100"), Some(100.0));
        assert_eq!(parse_progress("whisper_print_progress_callback: progress = 0"), Some(0.0));
        assert_eq!(parse_progress("system_info: n_threads = 4"), None);
        assert_eq!(parse_progress("progress = 120"), None);
    }

    #[test]
    fn do_luong_wav16k_tinh_tu_kich_thuoc() {
        let d = std::env::temp_dir().join("rvm_wav16k_test");
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("a.wav");
        // 44 byte header + 10 giây × 32000 byte/giây.
        std::fs::write(&p, vec![0u8; 44 + 10 * 32000]).unwrap();
        assert_eq!(wav16k_duration(&p).unwrap(), 10.0);
        let _ = std::fs::remove_file(&p);
    }
}
