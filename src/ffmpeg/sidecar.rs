//! Định vị binary ffmpeg/ffprobe (ưu tiên override → `bin/` → cạnh file exe
//! → PATH → tự tải về) và chạy lệnh ffmpeg qua `tokio::process::Command`.


use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;

use anyhow::{Context, Result};

use tokio::io::{AsyncBufReadExt, BufReader};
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
    // 4. Không có — tự tải bản build chính thức (URL tự duy trì, xem
    //    `tai_ffmpeg_url`) về CẠNH FILE EXE (sidecar_dir()); lần sau bước 3
    //    bắt được, không phụ thuộc thư mục chạy.
    tracing::info!(target: "radio_video_merger::ffmpeg", "Không thấy ffmpeg — tự tải bản build chính thức…");
    let url = tai_ffmpeg_url()?;
    let dir = ffmpeg_sidecar::paths::sidecar_dir().map_err(|e| format!("sidecar_dir: {e}"))?;
    let archive = ffmpeg_sidecar::download::download_ffmpeg_package(url, &dir)
        .map_err(|e| format!("Tự tải ffmpeg thất bại: {e}"))?;
    ffmpeg_sidecar::download::unpack_ffmpeg(&archive, &dir)
        .map_err(|e| format!("Giải nén ffmpeg thất bại: {e}"))?;
    // Gói nén ~100 MB — xoá sau khi giải nén cho gọn.
    let _ = std::fs::remove_file(&archive);
    let src_f = ffmpeg_sidecar::paths::ffmpeg_path();
    let src_p = ffmpeg_sidecar::ffprobe::ffprobe_path();
    if !src_f.exists() || !src_p.exists() {
        return Err("sidecar tải xong nhưng không tìm thấy binary".to_string());
    }
    tracing::info!(target: "radio_video_merger::ffmpeg", "ffmpeg (sidecar → {}): dùng ngay", src_f.display());
    Ok((src_f, src_p))
}

/// URL tải build ffmpeg chính thức theo nền tảng — TỰ DUY TRÌ tại đây.
/// ffmpeg-sidecar 2.7.x pin URL dễ chết: bản Linux pin
/// BtbN/FFmpeg-Builds (tổ chức đã đổi tên thành FFmpeg-Builds) với asset
/// n9.0 đã bị xoá (404) — job "Đóng gói" của release.yml bắt được khi
/// chạy `--check` trên runner không có ffmpeg. Nên app giữ bảng URL này
/// thay vì gọi `auto_download()` của sidecar (vẫn dùng các hàm tải/giải
/// nén public của sidecar). Đã kiểm tra cả 5 URL còn trả HTTP 200
/// (02/12/2026).
pub(super) fn tai_ffmpeg_url() -> Result<&'static str, String> {
    if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        // Bản "essentials" của gyan.dev — link ổn định (đổi theo bản mới).
        Ok("https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip")
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Ok("https://www.osxexperts.net/ffmpeg91arm.zip")
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        Ok("https://ffmpeg.martin-riedl.de/download/macos/amd64/1789931006_9.0.2/ffmpeg.zip")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Ok("https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/latest/ffmpeg-n9.1-latest-linux64-gpl-9.1.tar.xz")
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        Ok("https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/latest/ffmpeg-n9.1-latest-linuxarm64-gpl-9.1.tar.xz")
    } else {
        Err("nền tảng này chưa có URL tự tải ffmpeg (cài thủ công hoặc đặt RVM_FFMPEG_PATH)".to_string())
    }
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

/// C2: như [`run_ffmpeg`] nhưng trả lại TOÀN BỘ stderr (không chỉ 20 dòng
/// cuối) — dùng cho lượt đo loudnorm, kết quả đo in ở stderr ở mức INFO.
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
    keep_all_stderr: bool,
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
        while let Ok(Some(line)) = reader.next_line().await {
            if let Some(secs) = parse_progress_line(&line) {
                on_progress(secs);
            }
        }
    });

    // Task giữ tối đa 20 dòng stderr cuối (bỏ dòng rỗng); `keep_all_stderr`
    // (C2: lượt đo loudnorm) giữ lại mọi dòng để đọc JSON đo.
    let stderr_task = tokio::spawn(async move {
        let mut lines: Vec<String> = Vec::new();
        let mut all = String::new();
        let mut reader = BufReader::new(stderr).lines();
        while let Ok(Some(line)) = reader.next_line().await {
            all.push_str(&line);
            all.push('\n');
            if line.trim().is_empty() {
                continue;
            }
            if !keep_all_stderr && lines.len() >= 20 {
                lines.remove(0);
            }
            lines.push(line);
        }
        (lines, all)
    });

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
