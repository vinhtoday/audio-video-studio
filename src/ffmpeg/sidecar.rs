//! Định vị binary ffmpeg/ffprobe (ưu tiên override → `bin/` → cạnh file exe
//! → PATH → tự tải về) và chạy lệnh ffmpeg qua `tokio::process::Command`.


use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;

use anyhow::{Context, Result};

use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::Command;

use super::parse_progress_line;

// ---------------------------------------------------------------------------
// Định vị binary ffmpeg/ffprobe — dùng crate open-source `ffmpeg-sidecar`
// (https://github.com/nathanbabcock/ffmpeg-sidecar).
//
// Thứ tự resolve (chạy đúng 1 lần):
// 1. Override thủ công: `RVM_FFMPEG_PATH` + `RVM_FFPROBE_PATH`.
// 2. Đã có sẵn trong `bin/` của thư mục chạy hoặc `bin/` cạnh file exe
//    (bản cũ của app đặt ở đây).
// 3. Cạnh file exe (nơi sidecar tải về) hoặc trong PATH (discovery của
//    sidecar, hỗ trợ cả Windows).
// 4. Không có → TỰ TẢI bản build chính thức của ffmpeg về CẠNH FILE EXE
//    (Windows không cần cài ffmpeg thủ công; cần mạng + thư mục ghi được).
// ---------------------------------------------------------------------------

/// Binary đã resolve: (ffmpeg, ffprobe).
static BINS: OnceLock<(PathBuf, PathBuf)> = OnceLock::new();
/// Lý do bước tự tải thất bại (nếu có) — để [`ensure_bins`] in đúng nguyên
/// nhân thay vì chỉ báo "không chạy được ffmpeg".
static RESOLVE_ERROR: OnceLock<Option<String>> = OnceLock::new();

fn bin_name(name: &str) -> String {
    if cfg!(windows) { format!("{name}.exe") } else { name.to_string() }
}

/// Đường dẫn ffmpeg đã resolve — mọi spawn đều dùng hàm này.
pub fn ffmpeg_bin() -> &'static PathBuf {
    &bins().0
}

/// Đường dẫn ffprobe đã resolve.
pub fn ffprobe_bin() -> &'static PathBuf {
    &bins().1
}

fn bins() -> &'static (PathBuf, PathBuf) {
    BINS.get_or_init(|| match resolve_bins() {
        Ok(pair) => {
            let _ = RESOLVE_ERROR.set(None);
            pair
        }
        Err(e) => {
            tracing::warn!(target: "radio_video_merger::ffmpeg", "Không resolve được ffmpeg tự động ({e}) — thử `ffmpeg` trong PATH");
            let _ = RESOLVE_ERROR.set(Some(e));
            (PathBuf::from("ffmpeg"), PathBuf::from("ffprobe"))
        }
    })
}

/// Hệ điều hành đang chạy — chọn hướng dẫn cài ffmpeg đúng (C5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostOs {
    Windows,
    Macos,
    Linux,
}

impl HostOs {
    /// Hệ điều hành của binary này (quyết định lúc compile bằng `cfg!`).
    pub fn current() -> Self {
        if cfg!(windows) {
            HostOs::Windows
        } else if cfg!(target_os = "macos") {
            HostOs::Macos
        } else {
            HostOs::Linux
        }
    }
}

/// Hướng dẫn cài ffmpeg + ffprobe theo hệ điều hành — in khi thiếu công cụ
/// (`--check` và lúc khởi động). Thuần để test; hệ đang chạy lấy từ
/// [`HostOs::current`].
pub fn ffmpeg_install_hint(os: HostOs) -> String {
    match os {
        // 0.9.0: nêu cả CÁCH THÊM VÀO PATH — trước đây chỉ nói "thêm thư mục
        // `bin` vào PATH", người dùng Windows không biết làm ở đâu.
        HostOs::Windows => {
            "Windows (chọn 1 cách; sau khi cài, MỞ LẠI cửa sổ terminal để PATH cập nhật):\n\
             \x20   winget install --id Gyan.FFmpeg -e\n\
             \x20   choco install ffmpeg\n\
             \x20   hoặc tải https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip,\n\
             \x20   giải nén (vd vào C:\\ffmpeg) rồi thêm thư mục C:\\ffmpeg\\bin vào PATH:\n\
             \x20     - Win+R → gõ sysdm.cpl → Advanced → Environment Variables → chọn Path\n\
             \x20       → Edit → New → dán thư mục → OK\n\
             \x20     - hoặc PowerShell (cho user hiện tại): [Environment]::SetEnvironmentVariable(\n\
             \x20       \"Path\", [Environment]::GetEnvironmentVariable(\"Path\", \"User\") + \";C:\\ffmpeg\\bin\",\n\
             \x20       \"User\")"
        }
        HostOs::Macos => {
            "macOS:\n\
             \x20   brew install ffmpeg\n\
             \x20   (MacPorts: sudo port install ffmpeg)"
        }
        HostOs::Linux => {
            "Linux:\n\
             \x20   Debian/Ubuntu/Mint:   sudo apt install ffmpeg\n\
             \x20   Fedora/RHEL:          sudo dnf install ffmpeg\n\
             \x20   Arch:                 sudo pacman -S ffmpeg"
        }
    }
    .to_string()
}

/// Thông báo lỗi khi thiếu ffmpeg/ffprobe (thuần để test). `resolve_error` =
/// lý do bước tự tải thất bại (None nếu không có lỗi).
pub fn missing_ffmpeg_message(name: &str, bin: &Path, os: HostOs, resolve_error: Option<&str>) -> String {
    let mut s = format!(
        "\n==================== THIẾU CÔNG CỤ: {name} ====================\n\
         Ứng dụng cần ffmpeg VÀ ffprobe để xử lý media (chạy `{}` thất bại).\n\n",
        bin.display()
    );
    if let Some(e) = resolve_error {
        s.push_str(&format!("Đã thử tự tải ffmpeg nhưng không thành công: {e}\n\n"));
    }
    s.push_str(&format!(
        "Cài theo hệ điều hành của bạn:\n{}\n\n\
         Hoặc đặt ffmpeg + ffprobe vào cùng thư mục với file chạy (hoặc thư mục `bin/` cạnh đó), \
         hoặc chỉ đường dẫn bằng biến môi trường:\n\
         \x20   RVM_FFMPEG_PATH=/đường/dẫn/ffmpeg  RVM_FFPROBE_PATH=/đường/dẫn/ffprobe\n\n\
         Sau khi cài, mở cửa sổ terminal mới rồi chạy lại. \
         Kiểm tra bằng: {} --check\n\
         ===============================================================",
        ffmpeg_install_hint(os),
        exe_display_name()
    ));
    s
}

/// Tên file chạy để in trong gợi ý (vd `radio-video-merger.exe`) — không
/// đọc được `current_exe` thì dùng tên gói.
fn exe_display_name() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
        .unwrap_or_else(|| format!("{}{}", env!("CARGO_PKG_NAME"), if cfg!(windows) { ".exe" } else { "" }))
}

/// Resolve ffmpeg/ffprobe và kiểm tra chạy được NGAY lúc khởi động. Trước đây
/// `main` kiểm tra `which` rồi thoát trước khi kịp tới bước tự tải của sidecar
/// — máy không có ffmpeg không bao giờ được tải về. Giờ lần resolve (tự tải
/// nếu cần mạng) diễn ra ở đây và lỗi trả kèm hướng dẫn cài theo hệ điều hành.
/// Thông báo "thiếu công cụ" cho binary `bin` (`name` = "ffmpeg"/"ffprobe") của
/// máy này: kèm hướng dẫn cài theo hệ điều hành đang chạy và lý do bước tự tải
/// thất bại (nếu có). Dùng chung cho lúc khởi động và cho `--check`.
pub fn tool_missing_message(name: &str, bin: &Path) -> String {
    let resolve_error = RESOLVE_ERROR.get().and_then(|o| o.as_deref());
    missing_ffmpeg_message(name, bin, HostOs::current(), resolve_error)
}

pub fn ensure_bins() -> Result<(), String> {
    for (bin, name) in [(ffmpeg_bin(), "ffmpeg"), (ffprobe_bin(), "ffprobe")] {
        if !bin_runs(bin) {
            return Err(tool_missing_message(name, bin));
        }
    }
    Ok(())
}

/// Chạy `<bin> -version` và trả về true nếu exit code = 0 (stdout/stderr bỏ).
fn bin_runs(bin: &Path) -> bool {
    std::process::Command::new(bin)
        .arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Dòng đầu của `<bin> -version` (vd `ffmpeg version 7.1.5-0+deb13u1 …`) —
/// cho `--check`. None nếu không chạy được. ffmpeg in ra stdout, một số bản
/// build in ra stderr nên đọc cả hai.
pub fn tool_version(bin: &Path) -> Option<String> {
    let out = std::process::Command::new(bin)
        .arg("-version")
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let pick = if out.stdout.is_empty() { out.stderr } else { out.stdout };
    let first = String::from_utf8_lossy(&pick).lines().next()?.trim().to_string();
    (!first.is_empty()).then_some(first)
}

/// Đường dẫn hiển thị của binary trong `--check`: nếu `bin` chỉ là tên trần
/// (resolve qua PATH) thì tra PATH lấy đường dẫn đầy đủ; có thư mục rồi →
/// giữ nguyên nếu file tồn tại, không thì trả None để caller in nguyên giá trị.
pub fn which_in_path(bin: &Path) -> Option<PathBuf> {
    if bin.components().count() > 1 {
        return bin.is_file().then(|| bin.to_path_buf());
    }
    let name = bin.file_name()?;
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths)
        .flat_map(|dir| candidate_names(name).into_iter().map(move |n| dir.join(n)))
        .find(|p| p.is_file())
}

/// Tên file có thể có trong một thư mục PATH cho `name` trần: chính nó; trên
/// Windows thêm `<name>.exe` (CreateProcess tìm theo PATHEXT, ta chỉ cần exe).
fn candidate_names(name: &std::ffi::OsStr) -> Vec<std::ffi::OsString> {
    let mut names = vec![name.to_os_string()];
    if cfg!(windows) && Path::new(name).extension().is_none() {
        names.push(format!("{}.exe", name.to_string_lossy()).into());
    }
    names
}

/// Thư mục có thể chứa ffmpeg do app tự quản (thuần để test): `bin/` trong
/// thư mục chạy trước (nơi bản cũ đặt), rồi `bin/` cạnh file exe — để chép
/// cả thư mục sang chỗ khác vẫn dùng được, không trùng khi 2 đường dẫn là một.
pub fn bin_search_dirs(cwd: &Path, exe_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs = vec![cwd.join("bin")];
    if let Some(exe) = exe_dir {
        let d = exe.join("bin");
        if !dirs.contains(&d) {
            dirs.push(d);
        }
    }
    dirs
}

fn resolve_bins() -> Result<(PathBuf, PathBuf), String> {
    // 1. Override thủ công qua biến môi trường.
    if let (Ok(f), Ok(p)) = (
        std::env::var("RVM_FFMPEG_PATH"),
        std::env::var("RVM_FFPROBE_PATH"),
    ) {
        let (f, p) = (PathBuf::from(f), PathBuf::from(p));
        if f.exists() && p.exists() {
            tracing::info!(target: "radio_video_merger::ffmpeg", "ffmpeg (env override): {}", f.display());
            return Ok((f, p));
        }
    }
    // 2. `bin/` do app quản từ lần chạy trước (thư mục chạy hoặc cạnh exe).
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    for dir in bin_search_dirs(&cwd, exe_dir.as_deref()) {
        let (f, p) = (dir.join(bin_name("ffmpeg")), dir.join(bin_name("ffprobe")));
        if f.exists() && p.exists() {
            tracing::info!(target: "radio_video_merger::ffmpeg", "ffmpeg ({}): {}", dir.display(), f.display());
            return Ok((f, p));
        }
    }
    // 3. Cạnh file exe (sidecar tải về đây) hoặc trong PATH (discovery của
    //    sidecar, đa nền tảng).
    if ffmpeg_sidecar::command::ffmpeg_is_installed()
        && ffmpeg_sidecar::ffprobe::ffprobe_is_installed()
    {
        let f = ffmpeg_sidecar::paths::ffmpeg_path();
        let p = ffmpeg_sidecar::ffprobe::ffprobe_path();
        tracing::info!(target: "radio_video_merger::ffmpeg", "ffmpeg (hệ thống/sidecar): {}", f.display());
        return Ok((f, p));
    }
    // 4. Không có — tự tải bản build chính thức theo bảng nguồn (tự duy
    //    trì, xem `cac_nguon_tai_ffmpeg`) về CẠNH FILE EXE (sidecar_dir());
    //    lần sau bước 3 bắt được, không phụ thuộc thư mục chạy.
    tracing::info!(target: "radio_video_merger::ffmpeg", "Không thấy ffmpeg — tự tải bản build chính thức…");
    let nguon = cac_nguon_tai_ffmpeg(std::env::consts::OS, std::env::consts::ARCH);
    if nguon.is_empty() {
        return Err("nền tảng này chưa có nguồn tự tải ffmpeg (cài thủ công hoặc đặt RVM_FFMPEG_PATH)".to_string());
    }
    let dir = ffmpeg_sidecar::paths::sidecar_dir().map_err(|e| format!("sidecar_dir: {e}"))?;
    tai_theo_nguon(nguon, &dir)?;
    let src_f = ffmpeg_sidecar::paths::ffmpeg_path();
    let src_p = ffmpeg_sidecar::ffprobe::ffprobe_path();
    if !src_f.exists() || !src_p.exists() {
        return Err("sidecar tải xong nhưng không tìm thấy binary".to_string());
    }
    tracing::info!(target: "radio_video_merger::ffmpeg", "ffmpeg (sidecar → {}): dùng ngay", src_f.display());
    Ok((src_f, src_p))
}

/// Bảng nguồn tải ffmpeg theo (hệ điều hành, kiến trúc) — TỰ DUY TRÌ tại đây.
///
/// Một NGUỒN là danh sách archive tải theo thứ tự:
/// - archive ĐẦU chứa `ffmpeg` (thường cả ffprobe) đúng layout nền tảng —
///   giải bằng `unpack_ffmpeg` của sidecar (Windows/Linux: `<thư mục>/bin/…`;
///   macOS: binary nằm ngay gốc archive);
/// - archive SAU (nếu có) là zip "từng binary" (martin-riedl gói riêng từng
///   file: ffmpeg.zip, ffprobe.zip) — `unpack_ffmpeg` không dùng được vì nó
///   luôn di chuyển ffmpeg trước; app tự bung đúng entry (`bung_zip_entry`).
///
/// Thử nguồn theo thứ tự; nguồn chết (404/503/DNS) thì nguồn sau thế chân.
/// Bài học đã lặp lại 2 lần:
/// - sidecar 2.7.x pin URL Linux BtbN (tổ chức đổi tên + asset n9.0 bị xoá)
///   → 404, job "Đóng gói" của release.yml bắt được khi `--check`;
/// - 11/12/2026 gyan.dev trả 503 cả ngày làm job CI "Build + Test (windows)"
///   đỏ vì Windows khi đó chỉ có đúng 1 nguồn.
///
/// Kiểm nguồn còn sống: `curl -sIL -o /dev/null -w "%{http_code}\n" <url>`.
/// Tình trạng 11/12/2026: mọi URL bảng này trả 200 — riêng gyan.dev từng
/// 503 trong ngày (giữ làm dự phòng vì hay hồi) và osxexperts.net từng chết
/// DNS lúc kiểm (giữ vì từng là nguồn chính; nguồn 2 thế chân được).
pub(super) fn cac_nguon_tai_ffmpeg(os: &str, arch: &str) -> &'static [&'static [&'static str]] {
    match (os, arch) {
        ("windows", "x86_64") => &[
            // GitHub Releases: CDN ổn định nhất, cùng nguồn bên Linux.
            &["https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/latest/ffmpeg-n9.1-latest-win64-gpl-9.1.zip"],
            // Bản "essentials" gọn hơn nhưng gyan.dev hay quá tải (503).
            &["https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip"],
        ],
        ("macos", "aarch64") => &[
            &["https://www.osxexperts.net/ffmpeg91arm.zip"],
            &[
                "https://ffmpeg.martin-riedl.de/download/macos/arm64/1796396154_N-129481-gfd77d02270/ffmpeg.zip",
                "https://ffmpeg.martin-riedl.de/download/macos/arm64/1796396154_N-129481-gfd77d02270/ffprobe.zip",
            ],
        ],
        ("macos", "x86_64") => &[&[
            // martin-riedl gói TỪNG binary riêng: cần đủ cả 2 archive
            // (URL cũ chỉ có ffmpeg.zip → thiếu ffprobe, hỏng từ trước).
            "https://ffmpeg.martin-riedl.de/download/macos/amd64/1789931006_9.0.2/ffmpeg.zip",
            "https://ffmpeg.martin-riedl.de/download/macos/amd64/1789931006_9.0.2/ffprobe.zip",
        ]],
        ("linux", "x86_64") => &[&[
            "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/latest/ffmpeg-n9.1-latest-linux64-gpl-9.1.tar.xz",
        ]],
        ("linux", "aarch64") => &[&[
            "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/latest/ffmpeg-n9.1-latest-linuxarm64-gpl-9.1.tar.xz",
        ]],
        _ => &[],
    }
}

/// Thử từng nguồn theo thứ tự tới khi một nguồn tải và giải nén xong; mọi
/// nguồn đều chết thì gộp lỗi từng nguồn vào một thông báo. Trước mỗi lần
/// thử dọn rác từ lần thử hỏng (`don_dep_hong`) — để lại sẽ làm lần sau hỏng
/// oan (rename đè file cũ bị Windows từ chối; thư mục tạm của sidecar giữ
/// rác khiến nó lấy nhầm thư mục con đầu tiên).
pub(super) fn tai_theo_nguon(nguon: &[&[&str]], dir: &Path) -> Result<(), String> {
    let mut loi = Vec::with_capacity(nguon.len());
    for (i, archives) in nguon.iter().enumerate() {
        let stt = i + 1;
        don_dep_hong(dir);
        match tai_mot_nguon(archives, dir) {
            Ok(()) => {
                tracing::info!(target: "radio_video_merger::ffmpeg", "Đã tải ffmpeg (nguồn #{stt}, {} archive)", archives.len());
                return Ok(());
            }
            Err(e) => {
                tracing::warn!(target: "radio_video_merger::ffmpeg", "Nguồn tải #{stt} ({} archive) thất bại: {e} — thử nguồn kế tiếp", archives.len());
                loi.push(format!("nguồn #{stt}: {e}"));
            }
        }
    }
    Err(format!("Tự tải ffmpeg thất bại sau {} nguồn: {}", nguon.len(), loi.join("; ")))
}

/// Tải và giải nén đủ archive của 1 nguồn: archive đầu (chứa ffmpeg) qua
/// `unpack_ffmpeg` của sidecar; archive sau (zip từng binary) qua
/// `bung_zip_entry`. `unpack_ffmpeg` tự xoá archive sau khi giải; xoá lại
/// cho chắc ở cả hai nhánh.
fn tai_mot_nguon(archives: &[&str], dir: &Path) -> Result<(), String> {
    for (i, url) in archives.iter().enumerate() {
        let archive = ffmpeg_sidecar::download::download_ffmpeg_package(url, dir)
            .map_err(|e| format!("tải {url}: {e}"))?;
        let giai_nen = if i == 0 {
            ffmpeg_sidecar::download::unpack_ffmpeg(&archive, dir).map_err(|e| format!("giải nén {url}: {e}"))
        } else {
            bung_zip_entry(&archive, dir).map_err(|e| format!("bung {url}: {e}"))
        };
        let _ = std::fs::remove_file(&archive);
        giai_nen?;
    }
    Ok(())
}

/// Bung 1 entry khỏi zip "từng binary": tên entry = tên file zip bỏ đuôi
/// (ffprobe.zip → `ffprobe`), ghi thẳng vào `dir`, gán bit chạy trên unix.
/// Dùng cho martin-riedl (gói từng binary riêng) — `unpack_ffmpeg` không dùng
/// được vì nó di chuyển `ffmpeg` trước, entry này không có.
pub(super) fn bung_zip_entry(zip_path: &Path, dir: &Path) -> Result<()> {
    use std::io::Read;

    let file = std::fs::File::open(zip_path)?;
    let mut zip = zip::ZipArchive::new(file)?;
    let Some(ten) = zip_path.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".zip"))
    else {
        anyhow::bail!("archive phụ phải là zip từng binary (.zip): {}", zip_path.display());
    };
    let mut entry = zip
        .by_name(ten)
        .with_context(|| format!("không thấy entry '{ten}' trong {}", zip_path.display()))?;
    let mut bytes = Vec::with_capacity(entry.size() as usize);
    entry.read_to_end(&mut bytes)?;
    let dest = dir.join(ten);
    std::fs::write(&dest, &bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

/// Dọn binary lẻ + thư mục tạm sidecar sót lại từ lần tải dở: tới bước tự
/// tải chắc chắn chưa có CẢ CẶP ffmpeg+ffprobe dùng được (bước 2–3 đã tìm
/// hết), các file lẻ chỉ có thể là rác của lần thử nguồn trước.
pub(super) fn don_dep_hong(dir: &Path) {
    for ten in ["ffmpeg", "ffprobe", "ffplay"] {
        let mut p = dir.join(ten);
        if cfg!(windows) {
            p.set_extension("exe");
        }
        let _ = std::fs::remove_file(p);
    }
    let _ = std::fs::remove_dir_all(dir.join(ffmpeg_sidecar::download::UNPACK_DIRNAME));
}

// ---------------------------------------------------------------------------
// Chạy ffmpeg + parse progress (giữ nguyên từ giai đoạn 1)
// ---------------------------------------------------------------------------

/// Kết thúc của 1 lần chạy ffmpeg.
pub struct FfmpegOutcome {
    pub success: bool,
    pub cancelled: bool,
    /// ~20 dòng stderr cuối (để hiển thị khi lỗi).
    pub stderr_tail: Vec<String>,
}

/// Chạy ffmpeg đến cùng, parse tiến độ từ `-progress pipe:1`.
///
/// - `on_progress(out_time_seconds)`: gọi mỗi khi ffmpeg báo out_time mới.
/// - `cancel`: `CancellationToken` — khi cancel() được gọi, ffmpeg bị kill.
pub async fn run_ffmpeg(
    args: &[String],
    cancel: tokio_util::sync::CancellationToken,
    on_progress: impl Fn(f64) + Send + Sync + 'static,
) -> anyhow::Result<FfmpegOutcome> {
    run_ffmpeg_inner(args, cancel, on_progress, false).await.map(|(o, _)| o)
}

/// C2: trả thêm phần cuối stderr chứa JSON của lượt đo loudnorm.
pub async fn run_ffmpeg_capture_stderr(
    args: &[String],
    cancel: tokio_util::sync::CancellationToken,
) -> anyhow::Result<(FfmpegOutcome, String)> {
    run_ffmpeg_inner(args, cancel, |_| {}, true).await
}

async fn run_ffmpeg_inner(
    args: &[String],
    cancel: tokio_util::sync::CancellationToken,
    on_progress: impl Fn(f64) + Send + Sync + 'static,
    capture_measurement: bool,
) -> anyhow::Result<(FfmpegOutcome, String)> {
    let mut cmd = Command::new(ffmpeg_bin().clone());
    crate::fontconfig::apply_env_tokio(&mut cmd);
    cmd.arg("-progress")
        .arg("pipe:1")
        .arg("-nostats")
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null())
        .kill_on_drop(true);

    let mut child = cmd.spawn().context("Không chạy được ffmpeg")?;

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| anyhow::anyhow!("ffmpeg không mở được stdout"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| anyhow::anyhow!("ffmpeg không mở được stderr"))?;

    // Task đọc progress từ stdout: các cặp key=value mỗi dòng, dùng
    // out_time_us (ffmpeg 7+), out_time_ms (legacy, thực chất là us) hoặc
    // out_time=HH:MM:SS.ffffff.
    let progress_task = tokio::spawn(async move {
        let mut reader = BufReader::new(stdout).lines();
        let mut last = None;
        while let Ok(Some(line)) = reader.next_line().await {
            // Một báo cáo có thể chứa cả 3 dạng out_time của cùng một mốc.
            if let Some(secs) = parse_progress_line(&line).filter(|t| t.is_finite() && last != Some(*t)) {
                last = Some(secs);
                on_progress(secs);
            }
        }
    });

    let stderr_task = tokio::spawn(read_stderr_tail(stderr, capture_measurement));

    // Chờ ffmpeg xong hoặc bị cancel.
    let wait = tokio::select! {
        status = child.wait() => Some(status),
        _ = cancel.cancelled() => {
            let _ = child.start_kill();
            Some(child.wait().await)
        }
    };

    let _ = progress_task.await;
    let (stderr_tail, stderr_all) = stderr_task.await.unwrap_or_default();

    let (success, cancelled) = match wait {
        Some(Ok(status)) => (status.success(), cancel.is_cancelled()),
        Some(Err(e)) => {
            return Err(anyhow::anyhow!("Không chờ được ffmpeg: {e}"));
        }
        None => (false, cancel.is_cancelled()),
    };

    Ok((
        FfmpegOutcome {
            success,
            cancelled,
            stderr_tail,
        },
        stderr_all,
    ))
}

/// Luôn rút hết pipe, kể cả khi metadata có byte không phải UTF-8 hoặc
/// một dòng rất dài. Giữ tối đa 64 KiB cuối, đủ cho JSON đo ở cuối lượt 1.
async fn read_stderr_tail(
    mut stderr: impl tokio::io::AsyncRead + Unpin,
    capture_measurement: bool,
) -> (Vec<String>, String) {
    const LIMIT: usize = 64 * 1024;
    let mut tail = std::collections::VecDeque::with_capacity(LIMIT);
    let mut chunk = [0u8; 8192];
    while let Ok(n) = stderr.read(&mut chunk).await {
        if n == 0 {
            break;
        }
        tail.drain(..(tail.len() + n).saturating_sub(LIMIT));
        tail.extend(&chunk[..n]);
    }
    let text = String::from_utf8_lossy(tail.make_contiguous());
    let mut lines: Vec<_> = text.lines().rev().filter(|s| !s.trim().is_empty())
        .take(20).map(String::from).collect();
    lines.reverse();
    (lines, if capture_measurement { text.into_owned() } else { String::new() })
}

#[cfg(test)]
#[tokio::test]
async fn stderr_gioi_han_bo_nho_van_giu_ket_qua_cuoi() {
    let mut log = vec![b'x'; 100_000];
    for i in 0..35 {
        log.extend(format!("\nline {i}").as_bytes());
    }
    log.extend(b"\n\xff\n{\n\"input_i\": \"-16.0\"\n}\n");
    for capture in [false, true] {
        let (lines, measurement) = read_stderr_tail(log.as_slice(), capture).await;
        assert_eq!(lines.len(), 20);
        assert_eq!(lines[19], "}");
        assert_eq!(measurement.ends_with("}\n"), capture);
        assert!(measurement.len() < 70_000);
    }
}
