//! Xây dựng lệnh ffmpeg và chạy ffprobe/ffmpeg qua `tokio::process::Command`.
//!
//! Giai đoạn 2 — pipeline 3 bước:
//! 1. **Chuẩn hoá** từng clip về cùng kích thước/fps/pix_fmt (`build_normalize_args`)
//!    để concat được với nhau (concat demuxer yêu cầu các đoạn đồng nhất).
//! 2. **Ghép** các clip đã chuẩn hoá thành 1 chuỗi: concat demuxer (`build_concat_args`)
//!    hoặc chuỗi `xfade` khi có chuyển cảnh (`build_xfade_args`).
//! 3. **Hoàn thiện** (`build_final_args`): lặp chuỗi cho hết audio, map audio
//!    radio (bỏ tiếng gốc), volume/fade, cắt `-t <audio_duration>`.
//!
//! Lọc hình ảnh của bước 1 được tạo bởi [`build_filter_complex`] — hàm thuần,
//! có unit test cho từng preset × từng chế độ khớp khung.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

use crate::jobs::{AudioOptions, AudioTrim};

/// B2: fade-in ở đầu mỗi phần chia (trừ phần đầu) — không bị "bụp".
const CUT_FADE_IN: f64 = crate::split::CUT_FADE_IN_SEC;
/// B2: fade-out ở điểm cắt (phần không cuối) — không bị "bụp".
const CUT_FADE_OUT: f64 = crate::split::CUT_FADE_OUT_SEC;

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
            tracing::warn!("Không resolve được ffmpeg tự động ({e}) — thử `ffmpeg` trong PATH");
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
        HostOs::Windows => {
            "Windows (chọn 1 cách, rồi MỞ LẠI cửa sổ terminal để PATH cập nhật):\n\
             \x20   winget install --id Gyan.FFmpeg -e\n\
             \x20   choco install ffmpeg\n\
             \x20   hoặc tải https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip,\n\
             \x20   giải nén rồi thêm thư mục `bin` của nó vào PATH."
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
pub fn ensure_bins() -> Result<(), String> {
    let os = HostOs::current();
    for (bin, name) in [(ffmpeg_bin(), "ffmpeg"), (ffprobe_bin(), "ffprobe")] {
        if !bin_runs(bin) {
            let resolve_error = RESOLVE_ERROR.get().and_then(|o| o.as_deref());
            return Err(missing_ffmpeg_message(name, bin, os, resolve_error));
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
            tracing::info!("ffmpeg (env override): {}", f.display());
            return Ok((f, p));
        }
    }
    // 2. `bin/` do app quản từ lần chạy trước (thư mục chạy hoặc cạnh exe).
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    for dir in bin_search_dirs(&cwd, exe_dir.as_deref()) {
        let (f, p) = (dir.join(bin_name("ffmpeg")), dir.join(bin_name("ffprobe")));
        if f.exists() && p.exists() {
            tracing::info!("ffmpeg ({}): {}", dir.display(), f.display());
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
        tracing::info!("ffmpeg (hệ thống/sidecar): {}", f.display());
        return Ok((f, p));
    }
    // 4. Không có — tự tải bản build chính thức (URL tự duy trì, xem
    //    `tai_ffmpeg_url`) về CẠNH FILE EXE (sidecar_dir()); lần sau bước 3
    //    bắt được, không phụ thuộc thư mục chạy.
    tracing::info!("Không thấy ffmpeg — tự tải bản build chính thức…");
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
    tracing::info!("ffmpeg (sidecar → {}): dùng ngay", src_f.display());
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
fn tai_ffmpeg_url() -> Result<&'static str, String> {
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
// FitMode
// ---------------------------------------------------------------------------

/// Cách đưa video nguồn vào khung đích.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FitMode {
    /// Crop lấp đầy: scale cho cạnh nhỏ chạm khung rồi cắt phần tràn.
    Cover,
    /// Giữ nguyên + viền đen: scale vừa trong khung, pad phần thiếu.
    Pad,
    /// Giữ nguyên + nền mờ: scale-to-fill + boxblur làm nền, overlay ảnh
    /// rõ nét cỡ vừa ở giữa (nguồn được nhân đôi bằng `split`).
    Blur,
}

// ---------------------------------------------------------------------------
// MediaInfo + probe
// ---------------------------------------------------------------------------

/// Kết quả probe 1 file media bằng ffprobe.
#[derive(Debug, Clone, Default)]
pub struct MediaInfo {
    pub has_video: bool,
    pub has_audio: bool,
    /// Thời lượng tính bằng giây (0 nếu ffprobe không đọc được).
    pub duration: f64,
    /// Độ phân giải video (None nếu không có stream video).
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Góc xoay hiển thị (side-data rotation, độ) — 90/180/270 của video
    /// quay bằng điện thoại. 0 = không xoay.
    pub rotation: i32,
}

#[derive(Debug, Deserialize)]
struct FfprobeOutput {
    #[serde(default)]
    streams: Vec<FfprobeStream>,
    #[serde(default)]
    format: Option<FfprobeFormat>,
}

#[derive(Debug, Deserialize)]
struct FfprobeStream {
    codec_type: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    #[serde(default)]
    side_data_list: Vec<FfprobeSideData>,
}

#[derive(Debug, Deserialize)]
struct FfprobeSideData {
    /// "Display Matrix" — chứa góc xoay hiển thị.
    side_data_type: Option<String>,
    rotation: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct FfprobeFormat {
    duration: Option<String>,
}

/// Chạy `ffprobe -v error -show_entries stream=codec_type,width,height:format=duration -of json`.
pub async fn probe(path: &Path) -> Result<MediaInfo> {
    let mut probe_cmd = Command::new(ffprobe_bin().clone());
    crate::fontconfig::apply_env_tokio(&mut probe_cmd);
    let output = probe_cmd
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type,width,height,side_data:format=duration",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .await
        .context("Không chạy được ffprobe")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("ffprobe không đọc được file: {}", stderr.trim());
    }

    let parsed: FfprobeOutput =
        serde_json::from_slice(&output.stdout).context("ffprobe trả về JSON không hợp lệ")?;

    let video = parsed
        .streams
        .iter()
        .find(|s| s.codec_type.as_deref() == Some("video"));
    let has_audio = parsed
        .streams
        .iter()
        .any(|s| s.codec_type.as_deref() == Some("audio"));

    let duration = parsed
        .format
        .as_ref()
        .and_then(|f| f.duration.as_deref())
        .and_then(|d| d.parse::<f64>().ok())
        .unwrap_or(0.0);

    // Rotation hiển thị: side-data "Display Matrix" của stream video.
    // ffprobe in góc đã chuẩn hoá về [-180,180] — chuẩn về dương.
    let rotation = video
        .and_then(|v| {
            v.side_data_list
                .iter()
                .find(|sd| sd.side_data_type.as_deref() == Some("Display Matrix"))
                .and_then(|sd| sd.rotation)
        })
        .map(|r| (r.round() as i32).rem_euclid(360))
        .unwrap_or(0);

    Ok(MediaInfo {
        has_video: video.is_some(),
        has_audio,
        duration,
        width: video.and_then(|s| s.width),
        height: video.and_then(|s| s.height),
        rotation,
    })
}

// ---------------------------------------------------------------------------
// build_filter_complex — hàm thuần, trung tâm của việc khớp khung
// ---------------------------------------------------------------------------

/// Xây chuỗi lọc hình ảnh đưa luồng `input` (vd `[0:v]`) về khung `WxH`, ghi
/// kết quả vào nhãn `out` (vd `[v]`).
///
/// - `cover`: scale theo `force_original_aspect_ratio=increase` (lấp đầy) rồi
///   `crop` giữa đúng WxH.
/// - `pad`: scale theo `decrease` (vừa khung, không tràn) rồi `pad` đen quanh.
/// - `blur`: `split` nguồn làm 2 — nhánh A cover + `boxblur` + hạ sáng làm
///   nền, nhánh B scale vừa khung làm ảnh chính, `overlay` giữa nền.
///
/// Mọi kích thước trung gian được `force_divisible_by=2` làm chẵn (yuv420p).
pub fn build_filter_complex(input: &str, out: &str, width: u32, height: u32, fit: FitMode) -> String {
    // Chuẩn hoá nhãn: caller truyền "0:v" hoặc "[0:v]" đều được.
    let input = if input.starts_with('[') {
        input.to_string()
    } else {
        format!("[{input}]")
    };
    let out = if out.starts_with('[') {
        out.to_string()
    } else {
        format!("[{out}]")
    };
    // Nhãn trung gian cho blur: phái sinh từ out để chạy nhiều lần không đụng nhau.
    let base = out.trim_matches(|c| c == '[' || c == ']').to_string();
    match fit {
        FitMode::Cover => format!(
            "{input}scale=w='max({w},iw*{h}/ih)':h='max({h},ih*{w}/iw)':\
             force_original_aspect_ratio=increase:force_divisible_by=2,crop={w}:{h}{out}",
            w = width,
            h = height
        ),
        FitMode::Pad => format!(
            "{input}scale=w='min({w},iw*{h}/ih)':h='min({h},ih*{w}/iw)':\
             force_original_aspect_ratio=decrease:force_divisible_by=2,\
             pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=black{out}",
            w = width,
            h = height
        ),
        FitMode::Blur => format!(
            "{input}split[{base}a][{base}b];\
             [{base}a]scale=w='max({w},iw*{h}/ih)':h='max({h},ih*{w}/iw)':\
             force_original_aspect_ratio=increase:force_divisible_by=2,crop={w}:{h},\
             boxblur=luma_radius=32:luma_power=2:chroma_radius=16:chroma_power=2,\
             eq=brightness=-0.15[{base}bg];\
             [{base}b]scale=w='min({w},iw*{h}/ih)':h='min({h},ih*{w}/iw)':\
             force_original_aspect_ratio=decrease:force_divisible_by=2[{base}fg];\
             [{base}bg][{base}fg]overlay=(W-w)/2:(H-h)/2{out}",
            w = width,
            h = height
        ),
    }
}

/// Filter khớp khung `(width, height)` **không label input/output** — dùng để
/// chèn ĐẦU chuỗi filter_complex của pass cuối (chain chung 1 lần cho nhiều
/// preset: scale/crop/blur từ chuỗi ghép khung chung sang khung đích).
/// `base` đặt tên label trung gian riêng để chạy nhiều lần không đụng nhau.
pub fn build_fit_filter(width: u32, height: u32, fit: FitMode, base: &str) -> String {
    match fit {
        FitMode::Cover => format!(
            "scale=w='max({w},iw*{h}/ih)':h='max({h},ih*{w}/iw)':\
             force_original_aspect_ratio=increase:force_divisible_by=2,crop={w}:{h}",
            w = width,
            h = height
        ),
        FitMode::Pad => format!(
            "scale=w='min({w},iw*{h}/ih)':h='min({h},ih*{w}/iw)':\
             force_original_aspect_ratio=decrease:force_divisible_by=2,\
             pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=black",
            w = width,
            h = height
        ),
        FitMode::Blur => format!(
            "split[{b}a][{b}b];\
             [{b}a]scale=w='max({w},iw*{h}/ih)':h='max({h},ih*{w}/iw)':\
             force_original_aspect_ratio=increase:force_divisible_by=2,crop={w}:{h},\
             boxblur=luma_radius=32:luma_power=2:chroma_radius=16:chroma_power=2,\
             eq=brightness=-0.15[{b}bg];\
             [{b}b]scale=w='min({w},iw*{h}/ih)':h='min({h},ih*{w}/iw)':\
             force_original_aspect_ratio=decrease:force_divisible_by=2[{b}fg];\
             [{b}bg][{b}fg]overlay=(W-w)/2:(H-h)/2",
            w = width,
            h = height,
            b = base
        ),
    }
}

/// Args chuẩn hoá 1 clip video về `(width, height, fps)`: bỏ audio, bỏ metadata,
/// đúng pix_fmt, timescale đồng nhất — để concat demuxer ghép được.
///
/// `width/height = None` (preset "giữ nguyên gốc"): chỉ đặt fps + pix_fmt,
/// giữ nguyên kích thước từng clip. Nếu các clip khác kích thước, concat sẽ
/// lỗi và job hiển thị lỗi ffmpeg rõ ràng (caller đã cảnh báo trên UI).
pub fn build_normalize_args(
    input: &Path,
    output: &Path,
    width: Option<u32>,
    height: Option<u32>,
    fps: u32,
    fit: FitMode,
    rotation: i32,
) -> Vec<String> {
    let mut args: Vec<String> = vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-i".into(),
        input.to_string_lossy().into_owned(),
        "-an".into(),
    ];

    // B1: -filter_complex TẮT autorotate của ffmpeg → tự áp transpose theo
    // rotation metadata (video quay điện thoại) TRƯỚC khi scale/crop.
    let rotate_filter = match rotation.rem_euclid(360) {
        90 => Some("transpose=1"),
        180 => Some("transpose=1,transpose=1"),
        270 => Some("transpose=2"),
        _ => None,
    };

    if let (Some(w), Some(h)) = (width, height) {
        let mut filter = build_filter_complex("0:v", "[v]", w, h, fit);
        if let Some(rf) = rotate_filter {
            // Chèn ngay sau input label: [0:v]transpose=1,scale=...
            filter = filter.replacen("[0:v]", &format!("[0:v]{rf},"), 1);
        }
        args.push("-filter_complex".into());
        args.push(filter);
        args.push("-map".into());
        args.push("[v]".into());
    } else {
        // Giữ nguyên gốc nhưng VẪN xoay đúng chiều hiển thị (người dùng
        // thấy video dọc thì output phải dọc), chốt size chẵn cho yuv420p.
        if let Some(rf) = rotate_filter {
            args.push("-vf".into());
            args.push(format!("{rf},scale=trunc(iw/2)*2:trunc(ih/2)*2"));
        }
        args.push("-map".into());
        args.push("0:v:0".into());
    }

    args.push("-r".into());
    args.push(fps.to_string());
    args.push("-c:v".into());
    args.push("libx264".into());
    args.push("-preset".into());
    args.push("veryfast".into());
    args.push("-crf".into());
    args.push("23".into());
    args.push("-pix_fmt".into());
    args.push("yuv420p".into());
    args.push("-video_track_timescale".into());
    args.push("15360".into());
    args.push("-y".into());
    args.push(output.to_string_lossy().into_owned());
    args
}

// ---------------------------------------------------------------------------
// Bước 2: concat / xfade
// ---------------------------------------------------------------------------

/// Kiểm tra chuyển cảnh hợp lệ trước khi chạy ffmpeg (fail nhanh).
/// `dur <= 0` = tắt (dùng concat thường).
/// Các transition xfade an toàn — có mặt ổn định ở mọi bản ffmpeg 5.x/6.x/7.x.
pub const XFADE_TRANSITIONS: &[&str] = &[
    "fade", "dissolve", "smoothleft", "smoothright", "smoothup", "smoothdown",
    "circleopen", "circleclose", "rectcrop", "distance", "fadeblack", "fadewhite",
    "radial", "pixelize", "slideleft", "slideright", "slideup", "slidedown",
];

/// Kiểm tra tên transition do client gửi; "none"/rỗng = không chuyển cảnh.
pub fn validate_xfade_transition(name: &str) -> Result<(), String> {
    let n = name.trim();
    if n.is_empty() || n.eq_ignore_ascii_case("none") {
        return Ok(());
    }
    if XFADE_TRANSITIONS.contains(&n.to_ascii_lowercase().as_str()) {
        Ok(())
    } else {
        Err(format!(
            "Hiệu ứng chuyển cảnh \"{n}\" không hỗ trợ. Chọn một trong: {}.",
            XFADE_TRANSITIONS.join(", ")
        ))
    }
}

pub fn validate_xfade(dur: f64, clips: usize, clip_durations: &[f64]) -> Result<(), String> {
    if dur <= 0.0 || clips < 2 {
        return Ok(());
    }
    if !(0.0..=1.0).contains(&dur) {
        return Err(format!("Thời lượng chuyển cảnh phải từ 0 đến 1 giây (đang {dur}s)."));
    }
    // xfade cần mỗi clip (trừ cái cuối) dài hơn transition; kiểm đơn giản theo
    // clip ngắn nhất cho an toàn.
    if let Some(shortest) = clip_durations.iter().cloned().fold(None::<f64>, |acc, d| {
        Some(match acc { None => d, Some(m) => m.min(d) })
    }) {
        if shortest <= dur {
            return Err(format!(
                "Có clip ngắn hơn thời lượng chuyển cảnh ({shortest:.2}s ≤ {dur:.2}s) — \
                 giảm chuyển cảnh hoặc bỏ clip ngắn."
            ));
        }
    }
    Ok(())
}

/// Args ghép các clip ĐÃ CHUẨN HOÁ bằng concat demuxer (không xfade, `-c copy`).
/// Caller viết file list.txt bằng [`concat_list_content`] trước.
pub fn build_concat_args(list_txt: &Path, output: &Path) -> Vec<String> {
    vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-f".into(),
        "concat".into(),
        "-safe".into(),
        "0".into(),
        "-i".into(),
        list_txt.to_string_lossy().into_owned(),
        "-c".into(),
        "copy".into(),
        "-y".into(),
        output.to_string_lossy().into_owned(),
    ]
}

/// Args ghép các clip ĐÃ CHUẨN HOÁ bằng chuỗi `xfade` giữa từng cặp clip kề
/// nhau (re-encode x264). `clip_durations` là độ dài TƯƠNG ĐỐI của từng clip
/// sau chuẩn hoá — caller lấy bằng ffprobe.
///
/// Offset của xfade thứ i là thời điểm kết thúc trừ transition, cộng dồn theo
/// timeline đã ghép: `offset_i = Σ(dur_j) - (i+1) * dur`.
pub fn build_xfade_args(
    inputs: &[PathBuf],
    output: &Path,
    transition: &str,
    dur: f64,
    clip_durations: &[f64],
) -> Vec<String> {
    let mut args: Vec<String> = vec!["-hide_banner".into(), "-loglevel".into(), "error".into()];
    for p in inputs {
        args.push("-i".into());
        args.push(p.to_string_lossy().into_owned());
    }

    let filter = if inputs.len() <= 1 {
        "[0:v]null[vout]".to_string()
    } else {
        let mut f = String::new();
        let mut last_label = "0:v".to_string();
        let mut cumulative = 0.0; // tổng độ dài thô của các clip đã vào chuỗi
        for (i, d) in clip_durations.iter().enumerate().take(inputs.len() - 1) {
            cumulative += d;
            // Mỗi transition "ăn" mất `dur` giây: offset_i = Σdur - (i+1)*dur.
            let offset = cumulative - dur * (i as f64 + 1.0);
            let out = if i + 2 == inputs.len() { "vout" } else { &format!("v{i}") };
            f.push_str(&format!(
                "[{last_label}][{}:v]xfade=transition={transition}:duration={dur:.3}:offset={offset:.3}[{out}];",
                i + 1
            ));
            last_label = out.to_string();
        }
        f.trim_end_matches(';').to_string()
    };

    args.push("-filter_complex".into());
    args.push(filter);
    args.push("-map".into());
    args.push("[vout]".into());
    args.push("-c:v".into());
    args.push("libx264".into());
    args.push("-preset".into());
    args.push("veryfast".into());
    args.push("-crf".into());
    args.push("23".into());
    args.push("-pix_fmt".into());
    args.push("yuv420p".into());
    args.push("-y".into());
    args.push(output.to_string_lossy().into_owned());
    args
}

/// Nội dung file list.txt cho concat demuxer (escape quote theo format concat).
pub fn concat_list_content(paths: &[PathBuf]) -> String {
    let mut s = String::new();
    for p in paths {
        // Concat demuxer đọc path kiểu shell: `\` là escape sequence trên mọi
        // nền tảng → luôn chuẩn hoá sang `/` (Windows API chấp nhận `/`),
        // nháy đơn trong tên file escape kiểu shell `'…'\''…'`.
        let clean = p.to_string_lossy().replace('\\', "/");
        s.push_str(&format!("file '{}'\n", clean.replace('\'', "'\\''")));
    }
    s
}

// ---------------------------------------------------------------------------
// B4: loop mượt — "đơn vị lặp" có crossfade tại điểm nối
// ---------------------------------------------------------------------------

/// Chuỗi video ngắn hơn mức này thì tắt crossfade điểm nối (không đủ chỗ
/// cho một chuyển cảnh có nghĩa) — báo lên UI.
pub const LOOP_CROSSFADE_MIN_CHAIN_SEC: f64 = 1.0;
/// Dự phòng khi tính crossfade tối đa theo điều kiện `D >= 2f + 0.5`.
const LOOP_CROSSFADE_MARGIN: f64 = 0.5;
/// Crossfade ngắn hơn mức này coi như tắt (không thấy hiệu ứng).
const LOOP_CROSSFADE_MIN_SEC: f64 = 0.1;

/// B4: crossfade điểm nối thực sự áp dụng (giây) hay tắt.
///
/// `d` = độ dài chuỗi video đã ghép, `requested` = tuỳ chọn `loop_crossfade_sec`
/// (0 = tắt). `d < 1s` → tắt; điều kiện `d >= 2f + 0.5` không đủ → tự giảm
/// `f = (d - 0.5) / 2`; giảm còn dưới 0.1s → tắt.
pub fn loop_crossfade_sec(d: f64, requested: f64) -> Option<f64> {
    if !requested.is_finite() || !d.is_finite() || requested <= 0.0 {
        return None;
    }
    if d < LOOP_CROSSFADE_MIN_CHAIN_SEC {
        return None;
    }
    let f = requested.min((d - LOOP_CROSSFADE_MARGIN) / 2.0);
    (f >= LOOP_CROSSFADE_MIN_SEC).then_some(f)
}

/// B4: output dài hơn chuỗi video → chuỗi phải lặp (đây là lúc crossfade
/// điểm nối có tác dụng).
pub fn needs_loop(chain_duration: f64, out_duration: f64) -> bool {
    out_duration > chain_duration + 1e-3
}

/// B4: filter graph dựng "đơn vị lặp" U từ chuỗi C đã ghép (input 0, dài `d`):
/// `U = xfade(C[f:d], C[0:f], transition=fade, duration≈f, offset=d-2f)` → dài
/// `d - f`; khung đầu của U (= C[f]) nối liền với khung cuối của U nên lặp U
/// không thấy điểm nối.
///
/// `split=2` → mỗi nhánh `trim` + `setpts=PTS-STARTPTS` + `fps` (trim làm mất
/// frame rate, xfade đòi frame rate cố định) → `xfade` → `[vout]`.
///
/// Hai hiệu chỉnh để điểm nối THẬT sự liền mạch (đo thực nghiệm trong
/// `scripts/b4_probe_seam.sh`: MAD tại điểm nối 2.31 → 0.80 = chuyển động thường):
/// - `f` làm tròn XUỐNG số khung nguyên (`frames = floor(f·fps)`, tối thiểu 2) và
///   điểm cắt giữa hai nhánh đặt giữa khung `frames-1` và `frames` của C → U dài
///   đúng `d - frames/fps`; hai nhánh giữ đúng số khung dù `f` không tròn.
/// - xfade kết thúc sớm đúng 1 khung (`duration = f - 1/fps`): xfade tính tiến độ
///   theo mốc thời gian từng khung nên với `duration = f` khung cuối của U chỉ hoà
///   trộn tới `1 - 1/(f·fps)` (còn sót phía fade-out, nhảy nhỏ khi lặp). Lùi 1 khung
///   thì khung cuối của U là khung TRỌN của `C[0:f]` — ngay trước khung đầu `C[f]` —
///   nên khung cuối → khung đầu giống hai khung liền nhau của clip gốc. U vẫn dài `d - f`.
pub fn loop_unit_filter(d: f64, f: f64, fps: u32) -> String {
    let fps_f = fps.max(1) as f64;
    let frames = ((f * fps_f).floor() as u32).max(2);
    let f_eff = frames as f64 / fps_f;
    let cut = (frames as f64 - 0.5) / fps_f;
    let fade = f_eff - 1.0 / fps_f;
    let offset = (d - 2.0 * f_eff).max(0.0);
    format!(
        "[0:v]split=2[la][lb];\
         [la]trim=start={cut:.6}:end={d:.3},setpts=PTS-STARTPTS,fps={fps}[la2];\
         [lb]trim=start=0:end={cut:.6},setpts=PTS-STARTPTS,fps={fps}[lb2];\
         [la2][lb2]xfade=transition=fade:duration={fade:.6}:offset={offset:.3}[vout]"
    )
}

/// B4: args dựng file "đơn vị lặp" từ chuỗi đã ghép (`-i chain`, 1 input).
/// Encode chất lượng cao (crf 16) vì là file trung gian — pass cuối encode lại.
/// Pass cuối giữ nguyên `-stream_loop -1` trên file này, overlay vẽ sau lặp.
pub fn build_loop_unit_args(chain: &Path, output: &Path, d: f64, f: f64, fps: u32) -> Vec<String> {
    vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-i".into(),
        chain.to_string_lossy().into_owned(),
        "-filter_complex".into(),
        loop_unit_filter(d, f, fps),
        "-map".into(),
        "[vout]".into(),
        "-an".into(),
        "-c:v".into(),
        "libx264".into(),
        "-preset".into(),
        "veryfast".into(),
        "-crf".into(),
        "16".into(),
        "-pix_fmt".into(),
        "yuv420p".into(),
        "-video_track_timescale".into(),
        "15360".into(),
        "-y".into(),
        output.to_string_lossy().into_owned(),
    ]
}

// ---------------------------------------------------------------------------
// Bước 3: pass cuối — lặp chuỗi + audio radio + cắt theo audio
// ---------------------------------------------------------------------------

/// Thông số encoder theo mức chất lượng người dùng chọn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodeProfile {
    pub preset: &'static str,
    pub crf: String,
    pub audio_rate: String,
}

/// `fast` = file nhỏ, render nhanh; `balanced` = mặc định (đúng thông số cũ);
/// `high` = nét hơn, chậm hơn. Giá trị lạ/rỗng → balanced.
pub fn encode_profile(quality: &str) -> EncodeProfile {
    let (preset, crf, audio_rate) = match quality.trim().to_ascii_lowercase().as_str() {
        "fast" => ("veryfast", "26", "128k"),
        "high" => ("slow", "18", "256k"),
        _ => ("veryfast", "23", "192k"),
    };
    EncodeProfile { preset, crf: crf.into(), audio_rate: audio_rate.into() }
}

/// Độ dài thật của file ra: min(audio, giới hạn nền tảng). Giới hạn `0` nghĩa là
/// KHÔNG giới hạn (như `None`) — đây là quy ước của presets_config.json. Một hàm
/// duy nhất cho mọi pass cuối (video/MP3/chia phần) để không lệch nhau.
pub fn out_duration(audio_duration: f64, max_duration_sec: Option<u64>) -> f64 {
    match max_duration_sec {
        Some(max) if max > 0 && (max as f64) < audio_duration => max as f64,
        _ => audio_duration,
    }
}

/// Args pass cuối (giai đoạn 3 mở rộng):
/// - `-stream_loop -1` trước `-i chain`: chuỗi lặp vô hạn.
/// - Chỉ map video chuỗi + `1:a:0` (audio radio là âm thanh duy nhất).
/// - `-t audio_duration` ép đầu ra đúng độ dài audio.
/// - `overlay`: filter_complex dựng sẵn từ textover (subtitles/drawtext/logo);
///   khi có overlay, `-c:v copy` bị tắt (filter buộc re-encode).
/// - `logo`: input thứ 3 (index 2) cho watermark logo.
#[allow(clippy::too_many_arguments)] // tham số map 1:1 với các đầu vào của pass cuối
pub fn build_final_args(
    chain: &Path,
    audio: &Path,
    output: &Path,
    audio_duration: f64,
    max_duration_sec: Option<u64>,
    options: &AudioOptions,
    overlay: &crate::textover::OverlaySpec,
    logo: Option<&Path>,
) -> Vec<String> {
    build_final_args_with_segment(
        chain,
        audio,
        output,
        audio_duration,
        max_duration_sec,
        options,
        overlay,
        logo,
        None,
    )
}

/// B2 — đoạn audio của một phần khi chia phần (giây, trên audio gốc).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AudioSegment {
    /// Điểm bắt đầu trên audio gốc.
    pub start: f64,
    /// Độ dài phần.
    pub len: f64,
    /// Phần không đầu tiên: fade-in 0.15s để không bị "bụp".
    pub fade_in: bool,
    /// Phần không cuối: fade-out 0.3s ở điểm cắt để không bị "bụp".
    pub fade_out: bool,
}

impl AudioSegment {
    pub fn new(start: f64, end: f64, is_first: bool, is_last: bool) -> Self {
        Self {
            start,
            len: (end - start).max(0.0),
            fade_in: !is_first,
            fade_out: !is_last,
        }
    }
}

/// C3: chỉnh nhỏ của pass cuối cho bản xem thử 10 giây — bản xuất dùng
/// `PassTweaks::default()` nên lệnh ffmpeg của bản xuất không đổi.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PassTweaks {
    /// Thay `-preset` của libx264 (bản xem thử: `ultrafast`); crf giữ nguyên.
    pub x264_preset: Option<&'static str>,
    /// `Some((w, h))` → co khung hình về `w:h` SAU mọi filter (frame/chữ/phụ
    /// đề/watermark/visualizer vẫn dựng đúng theo kích thước preset rồi mới
    /// co lại) và buộc re-encode.
    pub out_size: Option<(u32, u32)>,
}

/// Thêm bước co giãn cuối cùng vào `filter_complex` đã dựng (kết thúc bằng nhãn
/// `[vout]`): giữ nguyên nhãn đó rồi nối thêm chuỗi `;[vout]scale=W:H[vprev]` —
/// nhánh ra mới là `[vprev]` để code gọi map đúng. Không được bỏ nhãn `[vout]`:
/// khi đó ffmpeg gán `[vout]` thẳng vào stream đầu vào, chuỗi overlay bị tách
/// thành stream riêng và kết quả ra không qua `scale` (đã kiểm bằng ffmpeg
/// thật). Thuần.
pub fn with_final_scale(graph: &str, width: u32, height: u32) -> String {
    const OUT: &str = "[vout]";
    let graph = graph.trim_end();
    let body = graph.strip_suffix(OUT).unwrap_or(graph);
    format!("{body}{OUT};{OUT}scale={width}:{height}[vprev]")
}

/// C3 bản xem thử: chặn lệnh ffmpeg chỉ xử lý `max` giây đầu — thêm `-t`
/// ngay trước đường dẫn output (phần tử cuối của args do các hàm build trả về).
pub fn limit_args_duration(mut args: Vec<String>, max: f64) -> Vec<String> {
    let out = args.pop().unwrap_or_default();
    args.push("-t".into());
    args.push(format!("{:.3}", max.max(0.0)));
    args.push(out);
    args
}

/// C3 bản xem thử: đổi `-preset` của libx264 trong args (bỏ qua nếu không có
/// `-preset` hoặc encoder không phải libx264) — dùng cho bước chuẩn hoá clip.
pub fn with_x264_preset(mut args: Vec<String>, preset: &str) -> Vec<String> {
    let is_x264 = args.windows(2).any(|w| w[0] == "-c:v" && w[1] == "libx264");
    if !is_x264 {
        return args;
    }
    if let Some(i) = args.iter().position(|a| a == "-preset") {
        if i + 1 < args.len() {
            args[i + 1] = preset.into();
        }
    }
    args
}

/// Bản đầy đủ của [`build_final_args`]: `segment = Some` khi render một phần
/// của audio dài hơn giới hạn preset.
/// - `-ss <start>` trước `-i audio`: lấy đúng đoạn (ffmpeg seek chính xác khi
///   transcode), `-t` = độ dài phần (tức `-to` tương đối của phần).
/// - Video vẫn `-stream_loop -1` từ đầu chuỗi: mỗi phần lặp video từ đầu.
/// - Fade-in 0.15s ở đầu phần (trừ phần đầu), fade-out 0.3s ở điểm cắt (trừ
///   phần cuối — phần cuối giữ fade-out cuối bài như thường).
#[allow(clippy::too_many_arguments)]
pub fn build_final_args_with_segment(
    chain: &Path,
    audio: &Path,
    output: &Path,
    audio_duration: f64,
    max_duration_sec: Option<u64>,
    options: &AudioOptions,
    overlay: &crate::textover::OverlaySpec,
    logo: Option<&Path>,
    segment: Option<AudioSegment>,
) -> Vec<String> {
    build_final_args_tweaked(
        chain,
        audio,
        output,
        audio_duration,
        max_duration_sec,
        options,
        overlay,
        logo,
        segment,
        PassTweaks::default(),
    )
}

/// C3: bản đầy đủ nhất của lệnh pass cuối (thêm [`PassTweaks`]). Encoder video
/// lấy theo `options.video_encoder()` (libx264 mặc định; GPU khi người dùng
/// chọn và máy dò thấy) — cùng một bảng ánh xạ chất lượng cho mọi đường.
#[allow(clippy::too_many_arguments)]
pub fn build_final_args_tweaked(
    chain: &Path,
    audio: &Path,
    output: &Path,
    audio_duration: f64,
    max_duration_sec: Option<u64>,
    options: &AudioOptions,
    overlay: &crate::textover::OverlaySpec,
    logo: Option<&Path>,
    segment: Option<AudioSegment>,
    tweaks: PassTweaks,
) -> Vec<String> {
    let mut args: Vec<String> = vec!["-hide_banner".into(), "-loglevel".into(), "error".into()];

    args.push("-stream_loop".into());
    args.push("-1".into());
    args.push("-i".into());
    args.push(chain.to_string_lossy().into_owned());

    // B2: đọc audio từ đúng điểm bắt đầu của phần.
    if let Some(seg) = segment {
        args.push("-ss".into());
        args.push(format!("{:.3}", seg.start.max(0.0)));
    }
    args.push("-i".into());
    args.push(audio.to_string_lossy().into_owned());

    // Input logo cho watermark (index 2) — chỉ khi graph logo có mặt.
    if overlay.needs_logo_input() {
        if let Some(logo) = logo {
            args.push("-i".into());
            args.push(logo.to_string_lossy().into_owned());
        }
    }

    let has_video_filters = overlay.has_video_filters();
    let out_size = tweaks.out_size.filter(|(w, h)| *w > 0 && *h > 0);
    // Filter (hoặc bước co khung hình của bản xem thử) buộc re-encode — copy
    // bị vô hiệu.
    let reencode_required = has_video_filters || out_size.is_some();
    if reencode_required {
        // Không có overlay → đưa thẳng video chuỗi vào nhánh [vout] để nối scale.
        let graph = if has_video_filters {
            crate::textover::compose_filter_complex(overlay)
        } else {
            "[0:v:0]null[vout]".to_string()
        };
        // C3 bản xem thử: co khung hình SAU mọi filter → nhánh ra là [vprev].
        let (graph, map_label) = match out_size {
            Some((w, h)) => (with_final_scale(&graph, w, h), "[vprev]"),
            None => (graph, "[vout]"),
        };
        args.push("-filter_complex".into());
        args.push(graph);
        args.push("-map".into());
        args.push(map_label.into());
    } else {
        args.push("-map".into());
        args.push("0:v:0".into());
    }
    args.push("-map".into());
    args.push("1:a:0".into());

    // C3: encoder theo job + bảng ánh xạ 3 mức chất lượng của encoder đó.
    if options.fast_mode && !reencode_required {
        args.push("-c:v".into());
        args.push("copy".into());
    } else {
        args.extend(crate::encoder::encode_args(options.video_encoder(), &options.quality, tweaks.x264_preset));
    }

    args.push("-c:a".into());
    args.push("aac".into());
    args.push("-b:a".into());
    args.push(encode_profile(&options.quality).audio_rate);
    // M8: audio nguồn mono (podcast/ghi âm điện thoại) → output vẫn stereo
    // chuẩn cho mọi nền tảng (aac mono bị vài player phát lệch kênh).
    args.push("-ac".into());
    args.push("2".into());

    // Thời lượng output: phần chia (B2) hoặc min(audio, giới hạn nền tảng) —
    // phải tính TRƯỚC khi dựng `-af`. (Bản 0.3 tính sau rồi tìm lại chuỗi
    // "afade=…" trong args nên không bao giờ khớp khi có `volume=` đứng trước:
    // fade-out rơi ra sau điểm cắt và người xem không nghe thấy.)
    let out_duration = match segment {
        Some(seg) => seg.len,
        None => out_duration(audio_duration, max_duration_sec),
    };
    let mut filters: Vec<String> = Vec::new();
    if let Some(seg) = segment {
        if seg.fade_in {
            filters.push(format!("afade=t=in:st=0:d={:.3}", CUT_FADE_IN.min(out_duration)));
        }
    }
    if options.volume != 100.0 {
        let factor = options.volume / 100.0;
        filters.push(format!("volume={factor:.4}"));
    }
    // Fade-out kết thúc đúng ở điểm cắt thật; fade dài hơn file thì co bằng
    // chính file (để thật sự về im lặng ở giây cuối).
    if options.fade_out > 0.0 {
        let fade = options.fade_out.min(out_duration).max(0.0);
        let start = (out_duration - fade).max(0.0);
        filters.push(format!("afade=t=out:st={start:.3}:d={fade:.3}"));
    }
    // B2: fade-out ngắn ở điểm cắt (phần không cuối) để không bị "bụp".
    if let Some(seg) = segment {
        if seg.fade_out {
            let fade = CUT_FADE_OUT.min(out_duration);
            filters.push(format!("afade=t=out:st={:.3}:d={fade:.3}", (out_duration - fade).max(0.0)));
        }
    }
    if !filters.is_empty() {
        args.push("-af".into());
        args.push(filters.join(","));
    }

    args.push("-t".into());
    args.push(format!("{out_duration:.6}"));
    args.push("-movflags".into());
    args.push("+faststart".into());
    args.push("-y".into());
    args.push(output.to_string_lossy().into_owned());
    args
}

/// A1 — "Tách âm thanh": args ffmpeg xuất MP3 từ audio đã ghép.
///
/// Chỉ map dòng audio (bỏ video), áp dụng cùng bộ lọc volume + fade-out
/// như bản video (đúng `out_duration` = min(audio, max_duration)), encode
/// libmp3lame 320 kbps chuẩn 44,1 kHz stereo. Không dùng `-stream_loop`
/// vì không có dòng video cần lặp.
pub fn build_mp3_args(
    audio: &Path,
    output: &Path,
    audio_duration: f64,
    max_duration_sec: Option<u64>,
    options: &AudioOptions,
) -> Vec<String> {
    let mut args: Vec<String> = vec!["-hide_banner".into(), "-loglevel".into(), "error".into()];

    args.push("-i".into());
    args.push(audio.to_string_lossy().into_owned());

    args.push("-vn".into());
    args.push("-map".into());
    args.push("0:a:0".into());

    let out_duration = out_duration(audio_duration, max_duration_sec);
    let mut filters: Vec<String> = Vec::new();
    if options.volume != 100.0 {
        let factor = options.volume / 100.0;
        filters.push(format!("volume={factor:.4}"));
    }
    if options.fade_out > 0.0 {
        let fade = options.fade_out.min(out_duration).max(0.0);
        let start = (out_duration - fade).max(0.0);
        filters.push(format!("afade=t=out:st={start:.3}:d={fade:.3}"));
    }
    if !filters.is_empty() {
        args.push("-af".into());
        args.push(filters.join(","));
    }

    args.push("-c:a".into());
    args.push("libmp3lame".into());
    args.push("-b:a".into());
    args.push("320k".into());
    args.push("-ar".into());
    args.push("44100".into());
    args.push("-ac".into());
    args.push("2".into());
    args.push("-t".into());
    args.push(format!("{out_duration:.6}"));
    args.push("-y".into());
    args.push(output.to_string_lossy().into_owned());
    args
}

// ---------------------------------------------------------------------------
// B4: trim audio — atrim/asetpts (+ fade tại điểm trim) TRƯỚC khi nối
// ---------------------------------------------------------------------------

/// Fade-in tại điểm trim đầu (không áp khi trim sát đầu file gốc).
pub const TRIM_FADE_IN_SEC: f64 = 0.15;
/// Fade-out tại điểm trim cuối (không áp khi trim sát cuối file gốc).
pub const TRIM_FADE_OUT_SEC: f64 = 0.3;
/// Trim trong khoảng này tính từ mép file gốc coi là "sát mép" → không fade.
const TRIM_EDGE_EPS: f64 = 0.1;
/// Đoạn trim ngắn hơn mức này là không hợp lệ.
pub const TRIM_MIN_SEC: f64 = 1.0;
/// Dung sai khi client gửi start/end lệch nhẹ ngoài file (độ dài đo bởi
/// trình duyệt và ffprobe khác nhau vài chục ms) → tự kẹp về mép.
const TRIM_TOLERANCE: f64 = 0.05;

/// B4: chuỗi filter áp lên MỘT input audio trước khi nối. `None` (không
/// trim) → rỗng; `Some` → `atrim=start=S:end=E,asetpts=PTS-STARTPTS` + fade-in
/// 0.15s khi `start > 0.1s` và fade-out 0.3s khi `end < duration - 0.1s`
/// (không fade khi trim nằm sát đầu/cuối file gốc). `duration` = độ dài file gốc.
pub fn trim_filter_chain(trim: Option<&AudioTrim>, duration: f64) -> String {
    let Some(t) = trim else { return String::new() };
    let len = (t.end - t.start).max(0.0);
    let mut parts = vec![
        format!("atrim=start={:.3}:end={:.3}", t.start.max(0.0), t.end),
        "asetpts=PTS-STARTPTS".to_string(),
    ];
    if t.start > TRIM_EDGE_EPS {
        parts.push(format!("afade=t=in:st=0:d={:.3}", TRIM_FADE_IN_SEC.min(len / 2.0)));
    }
    if t.end < duration - TRIM_EDGE_EPS {
        let d = TRIM_FADE_OUT_SEC.min(len / 2.0);
        parts.push(format!("afade=t=out:st={:.3}:d={d:.3}", (len - d).max(0.0)));
    }
    parts.join(",")
}

/// B4: độ dài SAU trim của file thứ `index` (không có trim → trọn file).
pub fn trimmed_len(trims: &[AudioTrim], index: usize, duration: f64) -> f64 {
    trims
        .iter()
        .find(|t| t.index == index)
        .map_or(duration, |t| (t.end - t.start).max(0.0))
}

/// B4: args nối các file audio (có thể trim từng file) thành MỘT file AAC.
/// Mỗi input: resample 44.1k stereo → trim (+fade) → concat filter (n >= 2)
/// hoặc map thẳng (n = 1, chỉ trim). `durations` = độ dài GỐC từng file (để
/// biết trim có sát mép không); thiếu → coi như không sát mép cuối.
pub fn build_audio_merge_args(
    inputs: &[PathBuf],
    trims: &[AudioTrim],
    durations: &[f64],
    output: &Path,
) -> Vec<String> {
    let mut args: Vec<String> = vec!["-hide_banner".into(), "-loglevel".into(), "error".into()];
    for p in inputs {
        args.push("-i".into());
        args.push(p.to_string_lossy().into_owned());
    }
    let mut filter = String::new();
    for (i, _) in inputs.iter().enumerate() {
        let trim = trims.iter().find(|t| t.index == i);
        let chain = trim_filter_chain(trim, durations.get(i).copied().unwrap_or(f64::INFINITY));
        let chain = if chain.is_empty() { chain } else { format!(",{chain}") };
        filter.push_str(&format!("[{i}:a]aresample=44100,aformat=channel_layouts=stereo{chain}[a{i}];"));
    }
    let map_label = if inputs.len() > 1 {
        for i in 0..inputs.len() {
            filter.push_str(&format!("[a{i}]"));
        }
        filter.push_str(&format!("concat=n={}:v=0:a=1[aout]", inputs.len()));
        "[aout]"
    } else {
        filter.pop(); // bỏ dấu `;` cuối khi không có concat
        "[a0]"
    };
    args.push("-filter_complex".into());
    args.push(filter);
    args.push("-map".into());
    args.push(map_label.into());
    args.push("-c:a".into());
    args.push("aac".into());
    args.push("-b:a".into());
    args.push("192k".into());
    args.push("-y".into());
    args.push(output.to_string_lossy().into_owned());
    args
}

/// B4: kiểm tra `audio_trim` do client gửi; trả về danh sách đã chuẩn hoá
/// (start/end kẹp về trong file). `durations` = độ dài ffprobe từng file theo
/// thứ tự upload. Lỗi là câu tiếng Việt rõ ràng để trả 400.
pub fn validate_audio_trim(trims: &[AudioTrim], durations: &[f64]) -> Result<Vec<AudioTrim>, String> {
    let n = durations.len();
    let mut seen: Vec<usize> = Vec::new();
    let mut out = Vec::with_capacity(trims.len());
    for t in trims {
        let ord = t.index + 1;
        if t.index >= n {
            return Err(format!(
                "audio_trim: không có file audio thứ {ord} (job chỉ có {n} file)."
            ));
        }
        if seen.contains(&t.index) {
            return Err(format!("audio_trim: file audio thứ {ord} bị khai báo trim 2 lần."));
        }
        seen.push(t.index);
        if !t.start.is_finite() || !t.end.is_finite() {
            return Err(format!(
                "audio_trim file thứ {ord}: start/end phải là số giây hợp lệ (đang start={}, end={}).",
                t.start, t.end
            ));
        }
        let dur = durations[t.index];
        if t.start < -TRIM_TOLERANCE || t.end > dur + TRIM_TOLERANCE {
            return Err(format!(
                "audio_trim file thứ {ord}: khoảng [{:.2}s – {:.2}s] nằm ngoài file (file dài {:.2}s).",
                t.start, t.end, dur
            ));
        }
        let (s, e) = (t.start.max(0.0), t.end.min(dur));
        if e <= s {
            return Err(format!(
                "audio_trim file thứ {ord}: start ({:.2}s) phải nhỏ hơn end ({:.2}s).",
                t.start, t.end
            ));
        }
        if e - s < TRIM_MIN_SEC {
            return Err(format!(
                "audio_trim file thứ {ord}: đoạn trim phải dài tối thiểu {TRIM_MIN_SEC:.0} giây (đang {:.2}s).",
                e - s
            ));
        }
        out.push(AudioTrim { index: t.index, start: s, end: e });
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// C2: trộn nhạc nền + ducking + loudnorm — hàm THUẦN dựng lệnh
// ---------------------------------------------------------------------------
//
// Thứ tự chuỗi âm thanh của job (bước [0] đã có từ B4):
//   [0]  ghép + trim (build_audio_merge_args)             → audio_merged.m4a
//   [0b] TRỘN (build_audio_mix_args, MỘT lần cho cả job)  → audio_mix.wav
//        radio volume → nhạc nền (lặp/cắt, fade 1s/2s, ducking) → amix
//        → loudnorm (1 lượt, hoặc 2 lượt "chính xác": đo rồi áp dụng)
//   [4]  pass cuối (build_final_args / build_mp3_args): fade-out cuối + encode.
// Radio luôn là input 0; nhạc nền (nếu có) là input 1, lặp vô hạn bằng
// `-stream_loop -1`; `amix=duration=first` + `-t` cắt nó đúng bằng radio.
// Mọi nguồn (mono/stereo, sample rate bất kỳ) được đưa về stereo 44,1k ngay
// đầu mỗi nhánh nên kết quả trộn luôn stereo.

/// C2: fade-in nhạc nền đầu file (giây).
pub const BGM_FADE_IN_SEC: f64 = 1.0;
/// C2: fade-out nhạc nền tại cuối radio (giây).
pub const BGM_FADE_OUT_SEC: f64 = 2.0;
/// C2: true peak mục tiêu của loudnorm (dBTP) — cố định theo yêu cầu.
pub const LOUDNORM_TP: f64 = -1.5;
/// C2: khoảng động mục tiêu của loudnorm (LU) — cố định theo yêu cầu.
pub const LOUDNORM_LRA: f64 = 11.0;
/// Sample rate chuẩn của bản trộn (trùng bước ghép B4).
const MIX_SAMPLE_RATE: u32 = 44100;

/// C2: tham số ducking (`sidechaincompress`) đã kiểm tra khoảng. Threshold
/// tính bằng dB (âm so với full scale), các giá trị khác theo đúng đơn vị
/// của ffmpeg.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ducking {
    /// Ngưỡng kích hoạt (dB): radio to hơn ngưỡng thì nhạc nền bị hạ.
    pub threshold_db: f64,
    /// Tỷ lệ nén; 1 = không đổi.
    pub ratio: f64,
    /// Thời gian áp nén (ms).
    pub attack_ms: f64,
    /// Thời gian hồi phục (ms).
    pub release_ms: f64,
}

/// C2: kết quả đo của lượt 1 loudnorm (`print_format=json`) — đầu vào của lượt 2.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LoudnormMeasured {
    pub input_i: f64,
    pub input_tp: f64,
    pub input_lra: f64,
    pub input_thresh: f64,
    pub target_offset: f64,
}

/// C2: loudnorm. `measured = Some` → lượt 2 của chế độ "chính xác" (tuyến
/// tính khi ffmpeg chấp nhận); `None` → 1 lượt (động) hoặc lượt 1 đo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Loudnorm {
    /// Độ ồn tích hợp mục tiêu (LUFS).
    pub target_i: f64,
    pub measured: Option<LoudnormMeasured>,
}

/// C2: đặc tả MỘT lượt trộn — hàm thuần chỉ nhận struct này, không làm IO.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AudioMixSpec {
    /// Âm lượng radio, % (0–200; 100 = giữ nguyên). Áp TRƯỚC khi trộn để
    /// ngưỡng ducking và loudnorm thấy đúng mức radio thực tế.
    pub radio_volume_pct: f64,
    /// `Some(% 0–100)` → có nhạc nền; `None` → không.
    pub bgm_volume_pct: Option<f64>,
    /// Chỉ có ý nghĩa khi có nhạc nền.
    pub ducking: Option<Ducking>,
    /// `None` → không chuẩn hoá.
    pub loudnorm: Option<Loudnorm>,
    /// Độ dài radio (giây) = độ dài bản trộn.
    pub duration: f64,
    /// C3 bản xem thử: chỉ trộn một cửa sổ của radio; `None` → cả bài.
    pub window: Option<MixWindow>,
}

/// C3: cửa sổ trộn cho bản xem thử — chỉ trộn đoạn `[start, start+len)` của
/// radio. Nhạc nền dời đến pha `bgm_offset` (giây) để đúng đoạn nhạc của bài.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MixWindow {
    /// Điểm bắt đầu trên radio gốc (giây).
    pub start: f64,
    /// Độ dài đoạn trộn (giây).
    pub len: f64,
    /// Vị trí nhạc nền bắt đầu (giây); `None` → từ đầu bài nhạc.
    pub bgm_offset: Option<f64>,
}

impl AudioMixSpec {
    /// C2: bước trộn có việc phải làm không (có nhạc nền hoặc bật loudnorm).
    pub fn needed(&self) -> bool {
        self.bgm_volume_pct.is_some() || self.loudnorm.is_some()
    }
}

/// dB → biên độ tuyến tính: `sidechaincompress` nhận threshold dạng tuyến
/// tính, còn UI cho người dùng nhập dB.
pub fn db_to_linear(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

/// Chuỗi filter áp lên radio: resample + stereo + volume (100% → bỏ lọc).
pub fn radio_filter_chain(volume_pct: f64) -> String {
    let mut parts = vec![
        format!("aresample={MIX_SAMPLE_RATE}"),
        "aformat=channel_layouts=stereo".to_string(),
    ];
    if (volume_pct - 100.0).abs() > f64::EPSILON {
        parts.push(format!("volume={:.4}", volume_pct / 100.0));
    }
    parts.join(",")
}

/// Nhánh nhạc nền (input 1): resample + stereo + volume + fade-in 1s +
/// fade-out 2s tại cuối radio. Nhạc lặp vô hạn nên fade-out đặt theo thời
/// điểm tuyệt đối trên dòng thời gian; amix/`-t` cắt phần còn lại.
pub fn bgm_filter_chain(volume_pct: f64, duration: f64) -> String {
    format!("[1:a]{}[bgm]", bgm_filters(volume_pct, duration, true))
}

/// Phần filter của nhánh nhạc nền (không có nhãn vào/ra). `fade_in = false`
/// cho cửa sổ bắt đầu giữa bài (C3): bài đã vào rồi thì không fade-in lại;
/// fade-out vẫn tính theo mốc tuyệt đối của bài (`duration` = phần bài còn
/// lại kể từ đầu cửa sổ).
pub fn bgm_filters(volume_pct: f64, duration: f64, fade_in: bool) -> String {
    let d = duration.max(0.0);
    let fin = if fade_in { BGM_FADE_IN_SEC.min(d) } else { 0.0 };
    let fout = BGM_FADE_OUT_SEC.min(d);
    let mut parts = vec![
        format!("aresample={MIX_SAMPLE_RATE}"),
        "aformat=channel_layouts=stereo".to_string(),
        format!("volume={:.4}", volume_pct / 100.0),
    ];
    if fin > 0.0 {
        parts.push(format!("afade=t=in:st=0:d={fin:.3}"));
    }
    if fout > 0.0 {
        parts.push(format!("afade=t=out:st={:.3}:d={fout:.3}", (d - fout).max(0.0)));
    }
    parts.join(",")
}

/// Nhánh nhạc nền của cửa sổ trộn (C3): cắt từ `bgm_offset` của bài (input
/// nhạc nền lặp vô hạn, đã có timestamp liên tục) rồi dời về 0 để khớp mốc
/// radio — dùng `atrim` trong filter thay vì `-ss` trên input để không phụ
/// thuộc cách `-stream_loop` tua lại giữa các vòng lặp.
pub fn bgm_window_chain(volume_pct: f64, offset: f64, remaining: f64, fade_in: bool) -> String {
    format!(
        "[1:a]atrim=start={:.3},asetpts=PTS-STARTPTS,{}[bgm]",
        offset.max(0.0),
        bgm_filters(volume_pct, remaining, fade_in)
    )
}

/// Filter ducking: nhạc nền là luồng chính, radio (đã có volume) là sidechain.
pub fn ducking_filter(d: &Ducking) -> String {
    format!(
        "sidechaincompress=threshold={:.4}:ratio={:.3}:attack={:.1}:release={:.1}",
        db_to_linear(d.threshold_db),
        d.ratio,
        d.attack_ms,
        d.release_ms
    )
}

/// Filter loudnorm. `print_json` → kèm `print_format=json` (lượt 1 đo).
pub fn loudnorm_filter(l: &Loudnorm, print_json: bool) -> String {
    let mut s = format!("loudnorm=I={:.1}:TP={LOUDNORM_TP:.1}:LRA={LOUDNORM_LRA:.1}", l.target_i);
    if let Some(m) = l.measured {
        s.push_str(&format!(
            ":measured_I={:.2}:measured_TP={:.2}:measured_LRA={:.2}:measured_thresh={:.2}:offset={:.2}:linear=true",
            m.input_i, m.input_tp, m.input_lra, m.input_thresh, m.target_offset
        ));
    }
    if print_json {
        s.push_str(":print_format=json");
    }
    s
}

/// `filter_complex` hoàn chỉnh của một lượt trộn. `measure = true` → lượt 1
/// của chế độ chính xác (loudnorm kèm `print_format=json`, kết quả in ở
/// stderr mức INFO — xem [`build_audio_mix_measure_args`]).
pub fn audio_mix_filter_complex(spec: &AudioMixSpec, measure: bool) -> String {
    let has_bgm = spec.bgm_volume_pct.is_some();
    // Nhãn ra của phần trộn: có loudnorm thì vào [mix], không thì thẳng [aout].
    let mix_out = if spec.loudnorm.is_some() { "mix" } else { "aout" };
    let mut stages: Vec<String> = Vec::new();
    if !has_bgm {
        stages.push(format!("[0:a]{}[{mix_out}]", radio_filter_chain(spec.radio_volume_pct)));
    } else {
        stages.push(format!("[0:a]{}[radio]", radio_filter_chain(spec.radio_volume_pct)));
        let vol = spec.bgm_volume_pct.unwrap_or_default();
        let bgm = match spec.window {
            // Cửa sổ giữa bài: fade-in chỉ khi cửa sổ bắt đầu từ đầu bài; fade-
            // out đặt theo phần bài còn lại (có mặt khi cửa sổ chạm cuối bài).
            Some(w) => bgm_window_chain(vol, w.bgm_offset.unwrap_or(0.0), spec.duration - w.start, w.start <= 0.0),
            None => bgm_filter_chain(vol, spec.duration),
        };
        stages.push(bgm);
        let mix_inputs = match spec.ducking {
            // Chia radio thành 2 nhánh: 1 vào amix, 1 làm sidechain (cùng đã
            // qua volume nên ngưỡng so với đúng mức radio nghe được).
            Some(d) => {
                stages.push("[radio]asplit=2[rmix][rkey]".to_string());
                stages.push(format!("[bgm][rkey]{}[music]", ducking_filter(&d)));
                "[rmix][music]"
            }
            None => "[radio][bgm]",
        };
        // normalize=0: cộng thẳng hai nguồn, không tự chia đôi âm lượng.
        stages.push(format!("{mix_inputs}amix=inputs=2:duration=first:normalize=0[{mix_out}]"));
    }
    if let Some(l) = spec.loudnorm {
        // loudnorm xuất 192 kHz → đưa về 44,1k ngay sau nó.
        stages.push(format!(
            "[mix]{},aresample={MIX_SAMPLE_RATE}[aout]",
            loudnorm_filter(&l, measure)
        ));
    }
    stages.join(";")
}

/// Phần đầu lệnh chung cho mọi lượt trộn: radio là input 0; nhạc nền (nếu có)
/// là input 1 với `-stream_loop -1` (lặp vô hạn, mọi container đều hỗ trợ).
fn audio_mix_input_args(radio: &Path, bgm: Option<&Path>, window: Option<MixWindow>) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    // C3 cửa sổ: đọc đúng đoạn của radio (tua nhanh, không giải mã cả bài).
    if let Some(w) = window {
        args.push("-ss".into());
        args.push(format!("{:.3}", w.start.max(0.0)));
        args.push("-t".into());
        args.push(format!("{:.3}", w.len.max(0.0)));
    }
    args.push("-i".into());
    args.push(radio.to_string_lossy().into_owned());
    if let Some(b) = bgm {
        args.push("-stream_loop".into());
        args.push("-1".into());
        args.push("-i".into());
        args.push(b.to_string_lossy().into_owned());
    }
    args
}

/// Độ dài bản trộn: độ dài cửa sổ khi có (C3), không thì cả bài radio.
pub fn mix_duration(spec: &AudioMixSpec) -> f64 {
    spec.window.map(|w| w.len).unwrap_or(spec.duration)
}

fn mix_tail(duration: f64) -> Vec<String> {
    vec!["-map".into(), "[aout]".into(), "-t".into(), format!("{:.6}", duration.max(0.0))]
}

/// C2: args lượt trộn thật sự (lượt 2 nếu `measured = Some`, hoặc 1 lượt).
/// Output WAV 16-bit stereo — file trung gian không thêm thế hệ nén nào; pass
/// cuối đọc WAV này như audio radio duy nhất.
pub fn build_audio_mix_args(
    radio: &Path,
    bgm: Option<&Path>,
    output: &Path,
    spec: &AudioMixSpec,
) -> Vec<String> {
    let mut args: Vec<String> = vec!["-hide_banner".into(), "-loglevel".into(), "error".into()];
    args.extend(audio_mix_input_args(radio, bgm, spec.window));
    args.push("-filter_complex".into());
    args.push(audio_mix_filter_complex(spec, false));
    args.extend(mix_tail(mix_duration(spec)));
    for a in ["-c:a", "pcm_s16le", "-ac", "2", "-y"] {
        args.push(a.into());
    }
    args.push(output.to_string_lossy().into_owned());
    args
}

/// C2: args lượt 1 đo loudnorm (chế độ chính xác): cùng chuỗi filter như lượt
/// áp dụng nhưng kết thúc bằng `loudnorm…:print_format=json` và không xuất
/// file (`-f null -`). `-loglevel info` vì ffmpeg in JSON đo ở mức INFO.
pub fn build_audio_mix_measure_args(radio: &Path, bgm: Option<&Path>, spec: &AudioMixSpec) -> Vec<String> {
    // Lượt đo chưa có số đo: bỏ `measured` nếu spec đã mang (đúng bằng cấu tạo).
    let spec = AudioMixSpec { loudnorm: spec.loudnorm.map(|l| Loudnorm { measured: None, ..l }), ..*spec };
    let mut args: Vec<String> = vec!["-hide_banner".into(), "-loglevel".into(), "info".into()];
    args.extend(audio_mix_input_args(radio, bgm, spec.window));
    args.push("-filter_complex".into());
    args.push(audio_mix_filter_complex(&spec, true));
    args.extend(mix_tail(mix_duration(&spec)));
    for a in ["-f", "null", "-"] {
        args.push(a.into());
    }
    args
}

/// C2: đọc JSON loudnorm in trong stderr của lượt đo. Các giá trị trong JSON
/// là chuỗi; `"-inf"`/`"inf"` (file im lặng hoàn toàn) hoặc thiếu field →
/// `None` để caller rơi về chế độ 1 lượt thay vì chết job.
pub fn parse_loudnorm_measure(stderr: &str) -> Option<LoudnormMeasured> {
    // loudnorm in JSON ở một khối bắt đầu bằng dòng chỉ có "{" (sau dòng tag
    // [Parsed_loudnorm_N]); tìm theo dòng để không khớp "{" lạ trong metadata.
    let start = stderr.find("\n{").map(|i| i + 1).or_else(|| stderr.find('{'))?;
    let mut depth = 0i32;
    let mut in_str = false;
    let mut esc = false;
    let bytes = stderr.as_bytes();
    let mut end = None;
    for (i, &c) in bytes.iter().enumerate().skip(start) {
        if in_str {
            if esc {
                esc = false;
            } else if c == b'\\' {
                esc = true;
            } else if c == b'"' {
                in_str = false;
            }
            continue;
        }
        match c {
            b'"' => in_str = true,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    end = Some(i);
                    break;
                }
            }
            _ => {}
        }
    }
    let json_text = &stderr[start..=end?];
    let v: serde_json::Value = serde_json::from_str(json_text).ok()?;
    let num = |k: &str| v.get(k)?.as_str()?.parse::<f64>().ok().filter(|x| x.is_finite());
    Some(LoudnormMeasured {
        input_i: num("input_i")?,
        input_tp: num("input_tp")?,
        input_lra: num("input_lra")?,
        input_thresh: num("input_thresh")?,
        target_offset: num("target_offset")?,
    })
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

/// Parse 1 dòng `-progress` thành giây.
fn parse_progress_line(line: &str) -> Option<f64> {
    let (key, value) = line.split_once('=')?;
    match key.trim() {
        "out_time_us" => value.trim().parse::<f64>().ok().map(|us| us / 1_000_000.0),
        // Quy ước legacy của ffmpeg: out_time_ms vẫn ghi micro giây.
        "out_time_ms" => value.trim().parse::<f64>().ok().map(|us| us / 1_000_000.0),
        "out_time" => parse_timecode(value.trim()),
        _ => None,
    }
}

/// "HH:MM:SS.ffffff" -> giây.
fn parse_timecode(s: &str) -> Option<f64> {
    let negative = s.starts_with('-');
    let s = s.trim_start_matches('-');
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() > 3 {
        return None;
    }
    let mut total = 0.0;
    for part in parts {
        let v: f64 = part.parse().ok()?;
        total = total * 60.0 + v;
    }
    Some(if negative { -total } else { total })
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    // ----- C5: kiểm ffmpeg lúc khởi động + hướng dẫn theo hệ điều hành -----

    #[test]
    fn url_tai_ffmpeg_con_song() {
        // Bài học CI: sidecar 2.7.x pin URL Linux đã chết (BtbN đổi tên tổ
        // chức + asset n9.0 bị xoá) — bảng URL tự duy trì phải tránh tên cũ.
        let url = tai_ffmpeg_url().expect("nền tảng test phải có URL");
        assert!(url.starts_with("https://"), "{url}");
        assert!(!url.contains("BtbN"), "URL cũ đã chết: {url}");
        if cfg!(target_os = "linux") {
            assert!(url.contains("FFmpeg-Builds"), "{url}");
        }
    }

    #[test]
    fn goi_y_cai_ffmpeg_theo_he_dieu_hanh() {
        let win = ffmpeg_install_hint(HostOs::Windows);
        assert!(win.contains("winget install"), "{win}");
        assert!(win.contains("choco install ffmpeg"), "{win}");
        assert!(win.contains("gyan.dev"), "{win}");
        let mac = ffmpeg_install_hint(HostOs::Macos);
        assert!(mac.contains("brew install ffmpeg"), "{mac}");
        assert!(!mac.contains("apt"), "{mac}");
        let linux = ffmpeg_install_hint(HostOs::Linux);
        assert!(linux.contains("apt install ffmpeg"), "{linux}");
        assert!(linux.contains("dnf install ffmpeg"), "{linux}");
        assert!(linux.contains("pacman -S ffmpeg"), "{linux}");
        // Không đụng nhau: mỗi hệ có gói riêng.
        assert!(!win.contains("brew") && !linux.contains("winget"));
    }

    #[test]
    fn host_os_hien_tai_khop_cfg() {
        let os = HostOs::current();
        if cfg!(windows) {
            assert_eq!(os, HostOs::Windows);
        } else if cfg!(target_os = "macos") {
            assert_eq!(os, HostOs::Macos);
        } else {
            assert_eq!(os, HostOs::Linux);
        }
    }

    #[test]
    fn thong_bao_thieu_ffmpeg_co_duong_dan_huong_dan_va_goi_y() {
        let msg = missing_ffmpeg_message(
            "ffmpeg",
            Path::new("/usr/local/bin/ffmpeg"),
            HostOs::Linux,
            Some("Tự tải ffmpeg thất bại: không có mạng"),
        );
        assert!(msg.contains("THIẾU CÔNG CỤ: ffmpeg"), "{msg}");
        assert!(msg.contains("/usr/local/bin/ffmpeg"), "{msg}");
        assert!(msg.contains("apt install ffmpeg"), "{msg}");
        assert!(msg.contains("RVM_FFMPEG_PATH"), "{msg}");
        assert!(msg.contains("--check"), "{msg}");
        assert!(msg.contains("không có mạng"), "phải nêu lý do tự tải lỗi: {msg}");
        // Không có lỗi tự tải → không in dòng "Đã thử tự tải".
        let msg2 = missing_ffmpeg_message("ffprobe", Path::new("ffprobe"), HostOs::Windows, None);
        assert!(msg2.contains("THIẾU CÔNG CỤ: ffprobe"), "{msg2}");
        assert!(!msg2.contains("Đã thử tự tải"), "{msg2}");
        assert!(msg2.contains("winget install"), "{msg2}");
    }

    #[test]
    fn thu_muc_tim_bin_chay_truoc_roi_canh_exe_khong_trung() {
        let cwd = Path::new("/home/u/app");
        let exe = Path::new("/opt/rvm");
        let dirs = bin_search_dirs(cwd, Some(exe));
        assert_eq!(dirs, vec![PathBuf::from("/home/u/app/bin"), PathBuf::from("/opt/rvm/bin")]);
        // Cùng thư mục → chỉ 1 lần.
        assert_eq!(bin_search_dirs(cwd, Some(cwd)), vec![PathBuf::from("/home/u/app/bin")]);
        // Không biết thư mục exe → vẫn có cwd/bin.
        assert_eq!(bin_search_dirs(cwd, None), vec![PathBuf::from("/home/u/app/bin")]);
    }

    #[test]
    fn which_in_path_tra_ten_tran_va_kiem_duong_dan_day_du() {
        // Máy build/test phải có ffmpeg (CI cài sẵn); không có thì bỏ qua phần PATH.
        // Máy build/test có ffmpeg trong PATH (CI cài sẵn); không có thì bỏ qua.
        let bare = Path::new("ffmpeg");
        if let Some(p) = which_in_path(bare) {
            assert!(p.is_absolute() && p.is_file(), "{}", p.display());
            assert_ne!(p, PathBuf::from("ffmpeg"), "phải là đường dẫn đầy đủ");
            // Đường dẫn đầy đủ → trả nguyên; không tồn tại → None.
            assert_eq!(which_in_path(&p), Some(p));
        }
        assert_eq!(which_in_path(Path::new("/khong-ton-tai/ffmpeg-xyz")), None);
        assert_eq!(which_in_path(Path::new("khong-ton-tai-rvm-xyz")), None);
    }

    #[test]
    fn tool_version_doc_dong_dau_cua_ffmpeg_that() {
        let Some(ffmpeg) = which_in_path(Path::new("ffmpeg")) else { return };
        let v = tool_version(&ffmpeg).expect("ffmpeg -version phải chạy được");
        assert!(v.starts_with("ffmpeg version"), "{v}");
        assert!(tool_version(Path::new("/khong-ton-tai/ffmpeg-xyz")).is_none());
    }

    // Hồi quy: preset `max_duration_sec = 0` (fb_feed_4x5, threads_4x5 trong
    // presets_config.json = không giới hạn) từng bị render thành clip 0 giây.
    #[test]
    fn out_duration_0_la_khong_gioi_han() {
        assert_eq!(out_duration(500.0, Some(0)), 500.0, "0 = không giới hạn");
        assert_eq!(out_duration(30.0, Some(180)), 30.0, "dưới giới hạn: giữ nguyên audio");
        assert_eq!(out_duration(500.0, Some(180)), 180.0, "cắt còn đúng giới hạn");
        assert_eq!(out_duration(500.0, None), 500.0);
    }

    // ==== build_filter_complex: preset × chế độ khớp khung =================

    /// Nguồn cùng tỷ lệ khung: cover scale đúng WxH.
    #[test]
    fn fit_cover_scales_to_exact_target() {
        let f = build_filter_complex("[0:v]", "[v]", 1080, 1920, FitMode::Cover);
        assert!(f.starts_with("[0:v]scale="), "{f}");
        assert!(f.contains("force_original_aspect_ratio=increase"), "{f}");
        assert!(f.contains("crop=1080:1920[v]"), "{f}");
        assert!(f.contains("force_divisible_by=2"), "{f}");
        assert!(!f.contains("pad="), "{f}");
        assert!(!f.contains("boxblur"), "{f}");
    }

    #[test]
    fn fit_pad_pads_with_black_bars() {
        let f = build_filter_complex("[0:v]", "[v]", 1080, 1350, FitMode::Pad);
        assert!(f.contains("force_original_aspect_ratio=decrease"), "{f}");
        assert!(f.contains("pad=1080:1350:(ow-iw)/2:(oh-ih)/2:color=black[v]"), "{f}");
        assert!(!f.contains("crop="), "{f}");
        assert!(!f.contains("boxblur"), "{f}");
    }

    #[test]
    fn fit_blur_splits_background_and_foreground() {
        let f = build_filter_complex("[0:v]", "[v]", 1080, 1080, FitMode::Blur);
        assert!(f.contains("[0:v]split[va][vb]"), "{f}");
        // Nền: cover + blur + hạ sáng.
        assert!(f.contains("[va]scale="), "{f}");
        assert!(f.contains("force_original_aspect_ratio=increase"), "{f}");
        assert!(f.contains("boxblur"), "{f}");
        assert!(f.contains("eq=brightness=-0.15"), "{f}");
        // Ảnh chính: fit trong khung.
        assert!(f.contains("[vb]scale="), "{f}");
        assert!(f.contains("force_original_aspect_ratio=decrease"), "{f}");
        // Ghép lại đúng nhãn out.
        assert!(f.ends_with("[vbg][vfg]overlay=(W-w)/2:(H-h)/2[v]"), "{f}");
    }

    /// Mỗi preset cố định kích thước × mỗi fit: filter luôn chốt đúng W×H.
    #[test]
    fn every_preset_x_fit_mentions_target_size() {
        // (tên, W, H) theo bảng yêu cầu giai đoạn 2.
        let targets = [
            ("tiktok_9x16", 1080u32, 1920u32),
            ("fb_feed_4x5", 1080, 1350),
            ("fb_yt_16x9", 1920, 1080),
            ("ig_feed_1x1", 1080, 1080),
            ("threads_4x5", 1080, 1350),
            ("x_16x9", 1280, 720),
        ];
        for (name, w, h) in targets {
            for fit in [FitMode::Cover, FitMode::Pad, FitMode::Blur] {
                let f = build_filter_complex("[0:v]", "[v]", w, h, fit);
                assert!(
                    f.contains(&format!("crop={w}:{h}")) || f.contains(&format!("pad={w}:{h}")),
                    "{name} x {:?} thiếu đích {w}x{h}: {f}",
                    fit
                );
            }
        }
    }

    /// Kích thước tuỳ chỉnh: W/H vào đã được presets.rs làm chẵn; filter dùng
    /// đúng giá trị nhận vào.
    #[test]
    fn fit_custom_size_uses_given_dimensions() {
        for fit in [FitMode::Cover, FitMode::Pad, FitMode::Blur] {
            let f = build_filter_complex("[0:v]", "[v]", 720, 720, fit);
            assert!(f.contains("720"));
            assert!(!f.contains("1080"));
        }
    }

    /// Nhãn trung gian phái sinh từ out → 2 filter trong cùng graph không đụng nhau.
    #[test]
    fn blur_labels_derived_from_out_label() {
        let f1 = build_filter_complex("[0:v]", "[v1]", 1080, 1080, FitMode::Blur);
        let f2 = build_filter_complex("[1:v]", "[v2]", 1080, 1080, FitMode::Blur);
        assert!(f1.contains("[v1a]") && f1.contains("[v1bg]") && f1.contains("[v1fg]"), "{f1}");
        assert!(f2.contains("[v2a]") && f2.contains("[v2bg]") && f2.contains("[v2fg]"), "{f2}");
    }

    #[test]
    fn fit_mode_serializes_snake_case() {
        assert_eq!(serde_json::to_string(&FitMode::Cover).unwrap(), "\"cover\"");
        assert_eq!(serde_json::to_string(&FitMode::Pad).unwrap(), "\"pad\"");
        assert_eq!(serde_json::to_string(&FitMode::Blur).unwrap(), "\"blur\"");
        assert_eq!(serde_json::from_str::<FitMode>("\"blur\"").unwrap(), FitMode::Blur);
        // Giá trị lạ → lỗi parse rõ ràng (UI chỉ gửi 3 giá trị hợp lệ).
        assert!(serde_json::from_str::<FitMode>("\"xyz\"").is_err());
    }

    // ==== build_normalize_args ==============================================

    #[test]
    fn normalize_drops_audio_and_sets_fps() {
        let args = build_normalize_args(
            Path::new("/tmp/in.mp4"),
            Path::new("/tmp/n.mp4"),
            Some(1080),
            Some(1920),
            30,
            FitMode::Cover,
            0,
        );
        let s = args.join(" ");
        assert!(s.contains("-an"), "phải bỏ audio: {s}");
        assert!(!s.contains("-c:a"), "không encode audio: {s}");
        assert!(s.contains("-r 30"), "thiếu fps: {s}");
        assert!(s.contains("-pix_fmt yuv420p"));
        assert!(s.contains("-video_track_timescale 15360"));
        assert!(s.contains("-filter_complex"));
        assert!(s.contains("crop=1080:1920"));
        assert!(s.contains("-map [v]"));
    }

    #[test]
    fn normalize_original_preset_has_no_scale_filter() {
        let args = build_normalize_args(
            Path::new("/tmp/in.mp4"),
            Path::new("/tmp/n.mp4"),
            None,
            None,
            30,
            FitMode::Cover,
            0,
        );
        let s = args.join(" ");
        assert!(!s.contains("-filter_complex"), "giữ nguyên gốc không scale: {s}");
        assert!(s.contains("-map 0:v:0"));
        assert!(s.contains("-r 30"));
    }

    // ==== Q1: concat list chuẩn hoá \ → / ====================================

    #[test]
    fn concat_list_windows_path_dung_gach_cheo_xuoi() {
        let content = concat_list_content(&[PathBuf::from(r"C:\job\norm_0.mp4")]);
        assert_eq!(content, "file 'C:/job/norm_0.mp4'\n", "{content}");
    }

    #[test]
    fn concat_list_unix_path_giu_nguyen() {
        let content = concat_list_content(&[PathBuf::from("/tmp/job/norm_0.mp4")]);
        assert_eq!(content, "file '/tmp/job/norm_0.mp4'\n");
    }

    #[test]
    fn concat_list_escape_quote() {
        let content = concat_list_content(&[PathBuf::from("/tmp/it's.mp4")]);
        assert_eq!(content, "file '/tmp/it'\\''s.mp4'\n", "{content}");
    }

    // ==== build_fit_filter (chain chung 1 lần cho nhiều preset) ==============

    #[test]
    fn fit_filter_cover_has_no_labels_and_targets_size() {
        let f = build_fit_filter(1080, 1920, FitMode::Cover, "fit_tiktok");
        assert!(!f.starts_with('['), "không label input: {f}");
        assert!(f.contains("crop=1080:1920"));
        assert!(!f.ends_with(']'), "không label output: {f}");
    }

    #[test]
    fn fit_filter_pad_pads_black() {
        let f = build_fit_filter(1080, 1080, FitMode::Pad, "x");
        assert!(f.contains("pad=1080:1080:(ow-iw)/2:(oh-ih)/2:color=black"), "{f}");
    }

    #[test]
    fn fit_filter_blur_uses_unique_labels() {
        let f = build_fit_filter(1280, 720, FitMode::Blur, "fit_x_16x9");
        assert!(f.contains("[fit_x_16x9a]"), "{f}");
        assert!(f.contains("[fit_x_16x9fg]overlay=(W-w)/2:(H-h)/2"), "{f}");
    }

    // ==== compose_filter_complex với pre_scale ===============================

    #[test]
    fn compose_with_pre_scale_and_chain_and_logo() {
        use crate::textover::{compose_filter_complex, OverlaySpec};
        let spec = OverlaySpec {
            pre_scale: Some("scale=1080:1920,crop=1080:1920".into()),
            chain: vec!["drawtext=textfile='x'".into()],
            logo_prep: Some("[2:v]scale=100:-2[wm]".into()),
            logo_xy: Some(("10".into(), "20".into())),
            ..Default::default()
        };
        assert!(spec.needs_logo_input());
        let s = compose_filter_complex(&spec);
        assert!(s.starts_with("[0:v]scale=1080:1920,crop=1080:1920,drawtext="), "{s}");
        assert!(s.contains("[v0];[2:v]scale=100:-2[wm];"), "{s}");
        assert!(s.ends_with("[v0][wm]overlay=x='10':y='20'[vout]"), "{s}");
    }

    #[test]
    fn compose_with_pre_scale_only() {
        use crate::textover::{compose_filter_complex, OverlaySpec};
        let spec = OverlaySpec { pre_scale: Some("crop=1080:1080".into()), ..Default::default() };
        let s = compose_filter_complex(&spec);
        assert_eq!(s, "[0:v]crop=1080:1080[vout]");
    }

    #[test]
    fn final_args_reencodes_with_pre_scale_even_without_chain() {
        use crate::textover::OverlaySpec;
        let overlay = OverlaySpec { pre_scale: Some("crop=1080:1080".into()), ..Default::default() };
        let args = build_final_args(
            Path::new("/tmp/chain.mp4"),
            Path::new("/tmp/a.mp3"),
            Path::new("/tmp/out.mp4"),
            8.0,
            None,
            &AudioOptions::default(),
            &overlay,
            None,
        );
        let s = args.join(" ");
        assert!(s.contains("-c:v libx264"), "pre_scale buộc re-encode: {s}");
        assert!(s.contains("crop=1080:1080"));
    }

    #[test]
    fn normalize_pad_mode_pads() {
        let args = build_normalize_args(
            Path::new("/tmp/in.mp4"),
            Path::new("/tmp/n.mp4"),
            Some(1280),
            Some(720),
            30,
            FitMode::Pad,
            0,
        );
        let s = args.join(" ");
        assert!(s.contains("pad=1280:720"), "{s}");
    }

    #[test]
    fn normalize_blur_mode_has_split_and_overlay() {
        let args = build_normalize_args(
            Path::new("/tmp/in.mp4"),
            Path::new("/tmp/n.mp4"),
            Some(1080),
            Some(1080),
            30,
            FitMode::Blur,
            0,
        );
        let s = args.join(" ");
        assert!(s.contains("split"), "{s}");
        assert!(s.contains("boxblur"), "{s}");
        assert!(s.contains("overlay=(W-w)/2:(H-h)/2"), "{s}");
        assert!(s.contains("-map [v]"), "{s}");
    }

    // ==== concat list + args ================================================

    #[test]
    fn concat_list_escapes_and_lists_all() {
        let content = concat_list_content(&[
            PathBuf::from("/tmp/a.mp4"),
            PathBuf::from("/tmp/b's c.mp4"),
        ]);
        assert!(content.starts_with("file '/tmp/a.mp4'\n"));
        assert!(content.contains("file '/tmp/b'\\''s c.mp4'\n"));
    }

    #[test]
    fn concat_args_uses_copy_and_list_input() {
        let args = build_concat_args(Path::new("/tmp/list.txt"), Path::new("/tmp/chain.mp4"));
        let s = args.join(" ");
        assert!(s.contains("-f concat"));
        assert!(s.contains("-safe 0"));
        assert!(s.contains("-i /tmp/list.txt"));
        assert!(s.contains("-c copy"));
    }

    // ==== xfade =============================================================

    #[test]
    fn xfade_validates_range() {
        assert!(validate_xfade(0.0, 3, &[5.0, 5.0, 5.0]).is_ok());
        assert!(validate_xfade(0.5, 3, &[5.0, 5.0, 5.0]).is_ok());
        assert!(validate_xfade(1.0, 2, &[5.0, 5.0]).is_ok());
        assert!(validate_xfade(1.5, 2, &[5.0, 5.0]).is_err(), "> 1s phải lỗi");
        assert!(validate_xfade(-0.1, 2, &[5.0, 5.0]).is_ok(), "âm = tắt");
        assert!(validate_xfade(0.5, 1, &[5.0]).is_ok(), "1 clip không cần xfade");
    }

    #[test]
    fn xfade_rejects_clip_shorter_than_transition() {
        assert!(validate_xfade(0.8, 2, &[5.0, 0.5]).is_err());
        assert!(validate_xfade(0.4, 2, &[5.0, 0.5]).is_ok());
    }

    #[test]
    fn xfade_single_clip_is_passthrough() {
        let args = build_xfade_args(
            &[PathBuf::from("/tmp/only.mp4")],
            Path::new("/tmp/chain.mp4"),
            "fade",
            0.5,
            &[5.0],
        );
        let s = args.join(" ");
        assert!(s.contains("[0:v]null[vout]"), "{s}");
        assert!(!s.contains("xfade="), "1 clip không xfade: {s}");
    }

    #[test]
    fn xfade_offsets_accumulate() {
        // 3 clip 5s, transition 0.5s:
        //   offset1 = 5 - 0.5 = 4.5
        //   offset2 = (5 - 0.5) + (5 - 0.5) = 9
        let args = build_xfade_args(
            &[
                PathBuf::from("/tmp/a.mp4"),
                PathBuf::from("/tmp/b.mp4"),
                PathBuf::from("/tmp/c.mp4"),
            ],
            Path::new("/tmp/chain.mp4"),
            "fade",
            0.5,
            &[5.0, 5.0, 5.0],
        );
        let s = args.join(" ");
        assert!(s.contains("[0:v][1:v]xfade=transition=fade:duration=0.500:offset=4.500"), "{s}");
        assert!(s.contains("[v0][2:v]xfade=transition=fade:duration=0.500:offset=9.000[vout]"), "{s}");
    }

    #[test]
    fn xfade_transition_name_in_filter() {
        let args = build_xfade_args(
            &[PathBuf::from("/tmp/a.mp4"), PathBuf::from("/tmp/b.mp4")],
            Path::new("/tmp/chain.mp4"),
            "wipeleft",
            1.0,
            &[10.0, 10.0],
        );
        let s = args.join(" ");
        assert!(s.contains("transition=wipeleft"), "{s}");
        assert!(s.contains("duration=1.000"), "{s}");
        assert!(s.contains("offset=9.000"), "{s}");
    }

    // ==== build_final_args (giữ hành vi giai đoạn 1) ========================

    fn aopts(volume: f64, fade_out: f64, fast_mode: bool) -> AudioOptions {
        AudioOptions { volume, fade_out, fast_mode, ..Default::default() }
    }

    fn final_args_for(options: &AudioOptions) -> Vec<String> {
        build_final_args(
            Path::new("/tmp/chain.mp4"),
            Path::new("/tmp/a.mp3"),
            Path::new("/tmp/out.mp4"),
            120.0,
            None,
            options,
            &crate::textover::OverlaySpec::default(),
            None,
        )
    }

    /// Overlay chỉ có 1 drawtext trong chain.
    fn overlay_chain_only() -> crate::textover::OverlaySpec {
        crate::textover::OverlaySpec {
            chain: vec!["drawtext=textfile='/job/t.txt':fontsize=28".into()],
            ..Default::default()
        }
    }

    #[test]
    fn final_overlay_adds_filter_complex_and_maps_vout() {
        let args = build_final_args(
            Path::new("/tmp/chain.mp4"),
            Path::new("/tmp/a.mp3"),
            Path::new("/tmp/out.mp4"),
            120.0,
            None,
            &aopts(100.0, 0.0, false),
            &overlay_chain_only(),
            None,
        );
        let s = args.join(" ");
        let fc = args.iter().position(|a| a == "-filter_complex").expect("thiếu filter_complex");
        assert!(args[fc + 1].contains("[0:v]drawtext=textfile='/job/t.txt':fontsize=28[vout]"), "{}", args[fc + 1]);
        assert!(args.windows(2).any(|w| w[0] == "-map" && w[1] == "[vout]"));
        // Không còn map 0:v:0.
        assert!(!args.windows(2).any(|w| w[0] == "-map" && w[1] == "0:v:0"));
        // Overlay buộc re-encode kể cả fast_mode.
        assert!(s.contains("-c:v libx264"));
        assert!(!s.contains("-c:v copy"));
    }

    /// C3: PassTweaks mặc định → lệnh pass cuối của bản xuất không đổi, khối
    /// encoder libx264 giữ đúng như trước C3.
    #[test]
    fn tweaks_mac_dinh_khong_doi_lenh_ban_xuat() {
        let seg = Some(AudioSegment::new(10.0, 30.0, false, false));
        let ov = overlay_chain_only();
        let a = build_final_args_with_segment(
            Path::new("/tmp/chain.mp4"),
            Path::new("/tmp/a.mp3"),
            Path::new("/tmp/out.mp4"),
            120.0,
            None,
            &aopts(100.0, 0.0, false),
            &ov,
            None,
            seg,
        );
        let b = build_final_args_tweaked(
            Path::new("/tmp/chain.mp4"),
            Path::new("/tmp/a.mp3"),
            Path::new("/tmp/out.mp4"),
            120.0,
            None,
            &aopts(100.0, 0.0, false),
            &ov,
            None,
            seg,
            PassTweaks::default(),
        );
        assert_eq!(a, b);
        let s = a.join(" ");
        assert!(s.contains("-c:v libx264 -preset veryfast -crf 23 -pix_fmt yuv420p"), "{s}");
    }

    /// C3 bản xem thử: ultrafast + co khung hình SAU overlay (nhánh ra
    /// `[vprev]`), copy bị tắt kể cả fast_mode + không có overlay.
    #[test]
    fn tweaks_ban_xem_thu_ultrafast_va_co_khung() {
        let seg = Some(AudioSegment::new(10.0, 20.0, false, false));
        let opts = AudioOptions { quality: "fast".into(), ..aopts(100.0, 0.0, true) };
        let tweaks = PassTweaks { x264_preset: Some("ultrafast"), out_size: Some((540, 960)) };
        let args = build_final_args_tweaked(
            Path::new("/tmp/chain.mp4"),
            Path::new("/tmp/a.mp3"),
            Path::new("/tmp/out.mp4"),
            120.0,
            None,
            &opts,
            &overlay_chain_only(),
            None,
            seg,
            tweaks,
        );
        let s = args.join(" ");
        let fc = args.iter().position(|a| a == "-filter_complex").expect("thiếu filter_complex");
        assert_eq!(
            args[fc + 1],
            "[0:v]drawtext=textfile='/job/t.txt':fontsize=28[vout];[vout]scale=540:960[vprev]"
        );
        assert!(args.windows(2).any(|w| w[0] == "-map" && w[1] == "[vprev]"));
        assert!(!args.windows(2).any(|w| w[0] == "-map" && w[1] == "[vout]"));
        assert!(s.contains("-c:v libx264 -preset ultrafast -crf 26 -pix_fmt yuv420p"), "{s}");
        assert!(!s.contains("-c:v copy"), "{s}");
        assert!(s.ends_with("-t 10.000000 -movflags +faststart -y /tmp/out.mp4"), "{s}");

        // Không overlay + fast_mode: co khung hình vẫn buộc re-encode.
        let args = build_final_args_tweaked(
            Path::new("/tmp/chain.mp4"),
            Path::new("/tmp/a.mp3"),
            Path::new("/tmp/out.mp4"),
            120.0,
            None,
            &opts,
            &crate::textover::OverlaySpec::default(),
            None,
            seg,
            tweaks,
        );
        let s = args.join(" ");
        assert!(s.contains("-filter_complex [0:v:0]null[vout];[vout]scale=540:960[vprev] -map [vprev] -map 1:a:0"), "{s}");
        assert!(!s.contains("-c:v copy"), "{s}");
    }

    /// C3: encoder GPU của job đi thẳng vào lệnh pass cuối với tham số riêng
    /// (`-pix_fmt` theo encoder: qsv chỉ nhận nv12).
    #[test]
    fn final_args_dung_encoder_cua_job() {
        let nv = AudioOptions { encoder: "h264_nvenc".into(), quality: "high".into(), ..Default::default() };
        let s = final_args_for(&nv).join(" ");
        assert!(s.contains("-c:v h264_nvenc -preset p7 -rc vbr -cq 18 -b:v 0 -pix_fmt yuv420p"), "{s}");
        assert!(!s.contains("libx264") && !s.contains("-crf"), "{s}");
        let qsv = AudioOptions { encoder: "h264_qsv".into(), quality: "fast".into(), ..Default::default() };
        let s = final_args_for(&qsv).join(" ");
        assert!(s.contains("-c:v h264_qsv -preset veryfast -global_quality 30 -pix_fmt nv12"), "{s}");
        // fast_mode + không filter → vẫn copy, encoder không tác động.
        assert!(final_args_for(&aopts(100.0, 0.0, true)).join(" ").contains("-c:v copy"));
    }

    #[test]
    fn limit_va_preset_cho_ban_xem_thu() {
        let a = limit_args_duration(vec!["-i".into(), "in.mp4".into(), "-y".into(), "out.mp4".into()], 11.0);
        assert_eq!(a, vec!["-i", "in.mp4", "-y", "-t", "11.000", "out.mp4"]);
        let norm = build_normalize_args(Path::new("/in.mp4"), Path::new("/out.mp4"), Some(540), Some(960), 30, FitMode::Cover, 0);
        let limited = limit_args_duration(with_x264_preset(norm, "ultrafast"), 11.0);
        let s = limited.join(" ");
        assert!(s.contains("-c:v libx264 -preset ultrafast -crf 23"), "{s}");
        assert!(s.ends_with("-t 11.000 /out.mp4"), "{s}");
        // Không phải libx264 → giữ nguyên.
        let nv = build_final_args_tweaked(
            Path::new("/tmp/chain.mp4"),
            Path::new("/tmp/a.mp3"),
            Path::new("/tmp/out.mp4"),
            120.0,
            None,
            &AudioOptions { encoder: "h264_nvenc".into(), ..Default::default() },
            &crate::textover::OverlaySpec::default(),
            None,
            None,
            PassTweaks::default(),
        );
        assert_eq!(with_x264_preset(nv.clone(), "ultrafast"), nv);
    }

    #[test]
    fn with_final_scale_gan_sau_nhan_vout() {
        // Nhãn [vout] phải còn nguyên để ffmpeg nối chuỗi cũ với bước scale.
        assert_eq!(
            with_final_scale("[0:v]drawbox=x=1:y=1:w=10:h=10[vout]", 540, 960),
            "[0:v]drawbox=x=1:y=1:w=10:h=10[vout];[vout]scale=540:960[vprev]"
        );
        assert_eq!(with_final_scale("[0:v]null[vout]  ", 432, 540), "[0:v]null[vout];[vout]scale=432:540[vprev]");
        // Chuỗi chưa có nhãn kết thúc → gắn nhãn vào filter cuối rồi mới scale.
        assert_eq!(with_final_scale("[0:v]null", 304, 540), "[0:v]null[vout];[vout]scale=304:540[vprev]");
    }

    #[test]
    fn final_overlay_logo_adds_third_input() {
        let spec = crate::textover::OverlaySpec {
            logo_prep: Some("[2:v]scale=100:-2[wm]".into()),
            logo_xy: Some(("main_w-overlay_w-10".into(), "main_h-overlay_h-10".into())),
            ..Default::default()
        };
        let args = build_final_args(
            Path::new("/tmp/chain.mp4"),
            Path::new("/tmp/a.mp3"),
            Path::new("/tmp/out.mp4"),
            120.0,
            None,
            &aopts(100.0, 0.0, true), // fast_mode bật nhưng logo buộc encode
            &spec,
            Some(Path::new("/tmp/logo.png")),
        );
        let s = args.join(" ");
        assert!(s.contains("-i /tmp/logo.mp3 -i /tmp/logo.png") || s.contains("-i /tmp/a.mp3 -i /tmp/logo.png"), "{s}");
        assert!(s.contains("-i /tmp/logo.png"), "{s}");
        assert!(s.contains("-c:v libx264"), "logo buộc re-encode: {s}");
        // Logo với filter khác: các nhãn trung gian nối tường minh, không còn
        // dựa vào auto-connect của ffmpeg (từng sinh graph 2 output → lỗi).
        assert!(s.contains("[v0][wm]overlay=x='main_w-overlay_w-10':y='main_h-overlay_h-10'[vout]"), "{s}");
    }

    #[test]
    fn final_no_overlay_keeps_legacy_behavior() {
        let args = final_args_for(&aopts(100.0, 0.0, false));
        assert!(!args.contains(&"-filter_complex".to_string()));
        assert!(args.windows(2).any(|w| w[0] == "-map" && w[1] == "0:v:0"));
    }

    #[test]
    fn final_stream_loop_before_chain_input() {
        let args = final_args_for(&aopts(100.0, 0.0, false));
        let s = args.join(" ");
        let loop_pos = s.find("-stream_loop -1").expect("thiếu -stream_loop -1");
        let input_pos = s.find("-i /tmp/chain.mp4").expect("thiếu -i chain");
        assert!(loop_pos < input_pos);
    }

    #[test]
    fn final_maps_only_chain_video_and_radio_audio() {
        let args = final_args_for(&aopts(100.0, 0.0, false));
        assert!(args.windows(2).any(|w| w[0] == "-map" && w[1] == "0:v:0"));
        assert!(args.windows(2).any(|w| w[0] == "-map" && w[1] == "1:a:0"));
        assert_eq!(args.iter().filter(|a| *a == "-map").count(), 2);
    }

    #[test]
    fn final_volume_fade_and_duration() {
        let args = final_args_for(&aopts(150.0, 2.0, false));
        let af = args.iter().position(|a| a == "-af").unwrap();
        assert!(args[af + 1].contains("volume=1.5"));
        assert!(args[af + 1].contains("afade=t=out:st=118.000:d=2.000"));
        let t = args.iter().position(|a| a == "-t").unwrap();
        assert_eq!(args[t + 1], "120.000000");
    }

    #[test]
    fn mp3_args_encode_flac_to_mp3_320() {
        // A1: tách audio — không video, libmp3lame 320k, đúng duration + filter.
        let args = build_mp3_args(
            Path::new("/tmp/radio.flac"),
            Path::new("/tmp/out.mp3"),
            120.0,
            None,
            &aopts(150.0, 2.0, false),
        );
        let s = args.join(" ");
        assert!(s.contains("-i /tmp/radio.flac"), "{s}");
        assert!(s.contains("-vn"), "phải bỏ video: {s}");
        assert!(s.contains("-map 0:a:0"), "{s}");
        assert!(s.contains("-c:a libmp3lame"), "{s}");
        assert!(s.contains("-b:a 320k"), "{s}");
        assert!(s.contains("-ar 44100"), "{s}");
        assert!(!s.contains("-stream_loop"), "audio không lặp: {s}");
        let af = args.iter().position(|a| a == "-af").unwrap();
        assert!(args[af + 1].contains("volume=1.5"));
        assert!(args[af + 1].contains("afade=t=out:st=118.000:d=2.000"));
        let t = args.iter().position(|a| a == "-t").unwrap();
        assert_eq!(args[t + 1], "120.000000");
    }

    #[test]
    fn mp3_args_respect_max_duration() {
        let args = build_mp3_args(
            Path::new("/tmp/a.wav"),
            Path::new("/tmp/o.mp3"),
            300.0,
            Some(60),
            &aopts(100.0, 0.0, false),
        );
        let t = args.iter().position(|a| a == "-t").unwrap();
        assert_eq!(args[t + 1], "60.000000");
    }

    #[test]
    fn final_args_always_output_stereo() {
        // M8: audio nguồn mono → output vẫn stereo (-ac 2).
        let args = final_args_for(&aopts(100.0, 0.0, false));
        let s = args.join(" ");
        assert!(s.contains("-ac 2"), "phải có -ac 2 cho output stereo: {s}");
    }

    #[test]
    fn final_fade_never_negative_start() {
        let args = build_final_args(
            Path::new("/tmp/chain.mp4"),
            Path::new("/tmp/a.mp3"),
            Path::new("/tmp/out.mp4"),
            2.0,
            None,
            &aopts(100.0, 5.0, false),
            &crate::textover::OverlaySpec::default(),
            None,
        );
        let af = args.iter().position(|a| a == "-af").unwrap();
        // Audio 2s + fade 5s: fade co bằng đúng độ dài file để về im lặng.
        assert!(args[af + 1].contains("afade=t=out:st=0.000:d=2.000"), "{}", args[af + 1]);
    }

    fn seg_args(seg: Option<AudioSegment>, fade_out: f64) -> Vec<String> {
        build_final_args_with_segment(
            Path::new("/tmp/chain.mp4"),
            Path::new("/tmp/a.mp3"),
            Path::new("/tmp/out.mp4"),
            25.0,
            Some(10),
            &aopts(100.0, fade_out, false),
            &crate::textover::OverlaySpec::default(),
            None,
            seg,
        )
    }

    fn val<'a>(args: &'a [String], flag: &str) -> &'a str {
        let i = args.iter().position(|a| a == flag).unwrap_or_else(|| panic!("thiếu {flag}: {args:?}"));
        &args[i + 1]
    }

    // B2: phần đầu (0–8.333 của audio 25s): -ss 0, -t = độ dài phần, chỉ có
    // fade-out ở điểm cắt (không fade-in), video vẫn lặp từ đầu chuỗi.
    #[test]
    fn segment_first_part_has_cut_fade_out_only() {
        let args = seg_args(Some(AudioSegment::new(0.0, 8.333, true, false)), 0.0);
        assert_eq!(val(&args, "-ss"), "0.000");
        assert_eq!(val(&args, "-t"), "8.333000");
        assert_eq!(val(&args, "-af"), "afade=t=out:st=8.033:d=0.300");
        assert!(args.join(" ").contains("-stream_loop -1 -i /tmp/chain.mp4"));
    }

    // B2: phần giữa có cả fade-in 0.15s (đầu phần) và fade-out 0.3s (điểm cắt).
    #[test]
    fn segment_middle_part_has_fade_in_and_out() {
        let args = seg_args(Some(AudioSegment::new(8.333, 16.667, false, false)), 0.0);
        assert_eq!(val(&args, "-ss"), "8.333");
        assert_eq!(val(&args, "-t"), "8.334000");
        assert_eq!(val(&args, "-af"), "afade=t=in:st=0:d=0.150,afade=t=out:st=8.034:d=0.300");
    }

    // B2: phần cuối có fade-in, không fade-out điểm cắt; fade-out cuối bài
    // của người dùng vẫn áp dụng như thường.
    #[test]
    fn segment_last_part_keeps_user_fade_out() {
        let args = seg_args(Some(AudioSegment::new(16.667, 25.0, false, true)), 1.0);
        assert_eq!(val(&args, "-ss"), "16.667");
        assert_eq!(val(&args, "-af"), "afade=t=in:st=0:d=0.150,afade=t=out:st=7.333:d=1.000");
    }

    // B2: -ss đứng TRƯỚC -i audio (input option của đúng input audio).
    #[test]
    fn segment_ss_precedes_audio_input() {
        let args = seg_args(Some(AudioSegment::new(5.0, 12.0, false, false)), 0.0);
        let s: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        let chain_i = s.iter().position(|a| *a == "/tmp/chain.mp4").unwrap();
        let ss = s.iter().position(|a| *a == "-ss").unwrap();
        let audio_i = s.iter().position(|a| *a == "/tmp/a.mp3").unwrap();
        assert!(chain_i < ss && ss < audio_i, "{s:?}");
        // -ss nằm ngay trước "-i <audio>": [-ss, "<start>", -i, <audio>]
        assert_eq!(s[ss + 2], "-i");
        assert_eq!(s[ss + 3], "/tmp/a.mp3");
    }

    /// HỒI QUY bản 0.3: có `volume=` thì fade-out KHÔNG được tính lại theo
    /// điểm cắt (tìm chuỗi "afade=…" đứng đầu arg nên không khớp) — fade bắt
    /// đầu ở 118s trong khi file dừng ở 60s, tức không nghe thấy fade nào.
    #[test]
    fn final_fade_recomputed_even_with_volume() {
        let args = build_final_args(
            Path::new("/tmp/chain.mp4"),
            Path::new("/tmp/a.mp3"),
            Path::new("/tmp/out.mp4"),
            120.0,
            Some(60),
            &aopts(150.0, 2.0, false),
            &crate::textover::OverlaySpec::default(),
            None,
        );
        let af = args.iter().position(|a| a == "-af").unwrap();
        assert_eq!(args[af + 1], "volume=1.5000,afade=t=out:st=58.000:d=2.000");
        let t = args.iter().position(|a| a == "-t").unwrap();
        assert_eq!(args[t + 1], "60.000000");
    }

    #[test]
    fn final_quality_profile_changes_encoder() {
        let s = |q: &str| {
            let o = AudioOptions { quality: q.into(), ..Default::default() };
            build_final_args(
                Path::new("/c.mp4"),
                Path::new("/a.mp3"),
                Path::new("/o.mp4"),
                60.0,
                None,
                &o,
                &crate::textover::OverlaySpec::default(),
                None,
            )
            .join(" ")
        };
        let balanced = s("balanced");
        assert!(balanced.contains("-preset veryfast -crf 23 -pix_fmt yuv420p"), "{balanced}");
        assert!(balanced.ends_with("-b:a 192k -ac 2 -t 60.000000 -movflags +faststart -y /o.mp4"), "{balanced}");
        assert!(s("high").contains("-preset slow -crf 18"));
        assert!(s("FAST").contains("-crf 26"));
        assert!(s("").contains("-preset veryfast -crf 23"), "giá trị rỗng → mặc định");
    }

    #[test]
    fn final_no_af_when_volume_100_no_fade() {
        let args = final_args_for(&aopts(100.0, 0.0, false));
        assert!(!args.contains(&"-af".to_string()));
    }

    #[test]
    fn final_max_duration_trims_output() {
        // max 60s < audio 120s → -t 60.
        let args = build_final_args(
            Path::new("/tmp/chain.mp4"),
            Path::new("/tmp/a.mp3"),
            Path::new("/tmp/out.mp4"),
            120.0,
            Some(60),
            &aopts(100.0, 0.0, false),
            &crate::textover::OverlaySpec::default(),
            None,
        );
        let t = args.iter().position(|a| a == "-t").unwrap();
        assert_eq!(args[t + 1], "60.000000");
    }

    #[test]
    fn final_max_duration_no_trim_when_audio_shorter() {
        // max 300s > audio 120s → giữ -t 120.
        let args = build_final_args(
            Path::new("/tmp/chain.mp4"),
            Path::new("/tmp/a.mp3"),
            Path::new("/tmp/out.mp4"),
            120.0,
            Some(300),
            &aopts(100.0, 0.0, false),
            &crate::textover::OverlaySpec::default(),
            None,
        );
        let t = args.iter().position(|a| a == "-t").unwrap();
        assert_eq!(args[t + 1], "120.000000");
    }

    #[test]
    fn final_max_duration_fade_recomputed() {
        // fade 10s nhưng cắt ở 60s → afade bắt đầu 50 (60-10), không phải 110.
        let args = build_final_args(
            Path::new("/tmp/chain.mp4"),
            Path::new("/tmp/a.mp3"),
            Path::new("/tmp/out.mp4"),
            120.0,
            Some(60),
            &aopts(100.0, 10.0, false),
            &crate::textover::OverlaySpec::default(),
            None,
        );
        let af = args.iter().position(|a| a == "-af").unwrap();
        assert!(
            args[af + 1].contains("afade=t=out:st=50.000:d=10.000"),
            "{}",
            args[af + 1]
        );
        let t = args.iter().position(|a| a == "-t").unwrap();
        assert_eq!(args[t + 1], "60.000000");
    }

    #[test]
    fn final_fast_mode_copies_video() {
        let args = final_args_for(&aopts(100.0, 0.0, true));
        assert!(args.windows(2).any(|w| w[0] == "-c:v" && w[1] == "copy"));
        assert!(!args.windows(2).any(|w| w[0] == "-c:v" && w[1] == "libx264"));
        assert!(args.windows(2).any(|w| w[0] == "-c:a" && w[1] == "aac"));
    }

    #[test]
    fn final_faststart_present() {
        let args = final_args_for(&aopts(100.0, 0.0, false));
        assert!(args.windows(2).any(|w| w[0] == "-movflags" && w[1] == "+faststart"));
    }

    // ==== progress parsing ==================================================

    #[test]
    fn parse_progress_prefers_microseconds() {
        assert_eq!(parse_progress_line("out_time_us=1500000"), Some(1.5));
        assert_eq!(parse_progress_line("out_time_ms=1500000"), Some(1.5));
        assert_eq!(parse_progress_line("out_time=00:01:02.500"), Some(62.5));
        assert_eq!(parse_progress_line("frame=10"), None);
        assert_eq!(parse_progress_line("garbage"), None);
    }

    #[test]
    fn parse_timecode_negative() {
        assert_eq!(parse_timecode("-00:00:01.000"), Some(-1.0));
        assert_eq!(parse_timecode("00:02:00.000"), Some(120.0));
        assert_eq!(parse_timecode("45.5"), Some(45.5));
    }
}


#[cfg(test)]
mod rotation_tests {
    use super::*;

    #[test]
    fn normalize_applies_transpose_for_rotated_video() {
        // Video xoay 90°: chèn transpose=1 trước scale trong filter_complex.
        let args = build_normalize_args(
            Path::new("/in.mp4"),
            Path::new("/n.mp4"),
            Some(1080),
            Some(1920),
            30,
            FitMode::Cover,
            90,
        );
        let s = args.join(" ");
        assert!(s.contains("transpose=1"), "{s}");
        // transpose đứng TRƯỚC scale.
        let tp = s.find("transpose=1").unwrap();
        let sc = s.find("scale=").unwrap();
        assert!(tp < sc, "transpose phải trước scale: {s}");
    }

    #[test]
    fn normalize_270_uses_transpose_2() {
        let args = build_normalize_args(
            Path::new("/in.mp4"),
            Path::new("/n.mp4"),
            Some(1080),
            Some(1920),
            30,
            FitMode::Cover,
            270,
        );
        assert!(args.join(" ").contains("transpose=2"));
    }

    #[test]
    fn normalize_180_double_transpose() {
        let args = build_normalize_args(
            Path::new("/in.mp4"),
            Path::new("/n.mp4"),
            Some(1080),
            Some(1920),
            30,
            FitMode::Cover,
            180,
        );
        assert!(args.join(" ").contains("transpose=1,transpose=1"));
    }

    #[test]
    fn normalize_no_rotation_no_transpose() {
        let args = build_normalize_args(
            Path::new("/in.mp4"),
            Path::new("/n.mp4"),
            Some(1080),
            Some(1920),
            30,
            FitMode::Cover,
            0,
        );
        let s = args.join(" ");
        assert!(!s.contains("transpose"), "{s}");
        // 360 ≡ 0.
        let args360 = build_normalize_args(
            Path::new("/in.mp4"),
            Path::new("/n.mp4"),
            Some(1080),
            Some(1920),
            30,
            FitMode::Cover,
            360,
        );
        assert!(!args360.join(" ").contains("transpose"));
    }

    #[test]
    fn normalize_original_preset_rotated_still_uprights() {
        // Preset giữ nguyên gốc + rotation 90 → -vf transpose + chẵn hoá size.
        let args = build_normalize_args(
            Path::new("/in.mp4"),
            Path::new("/n.mp4"),
            None,
            None,
            30,
            FitMode::Cover,
            90,
        );
        let s = args.join(" ");
        assert!(s.contains("-vf transpose=1,scale=trunc(iw/2)*2:trunc(ih/2)*2"), "{s}");
    }

    #[test]
    fn extract_json_object_brace_matching() {
        use crate::jobs::extract_json_object_for_test;
        // Text rác quanh JSON, có '}' trong chuỗi.
        let s = r#"rác {"a": 1} rác {"b": } } cuối"#;
        assert_eq!(extract_json_object_for_test(s), Some(r#"{"a": 1}"#));
        // Ngoặc kép chứa '{' và '}'.
        let s2 = r#"✅ done {"text": "has } brace", "n": 2}"#;
        assert_eq!(extract_json_object_for_test(s2), Some(r#"{"text": "has } brace", "n": 2}"#));
        // Không có object.
        assert_eq!(extract_json_object_for_test("no json"), None);
        // Object chứa chuỗi thoát \" — vẫn khớp đúng.
        let s3 = r#"x {"a": "quote\" inside", "b": [1,2]}"#;
        assert_eq!(extract_json_object_for_test(s3), Some(r#"{"a": "quote\" inside", "b": [1,2]}"#));
    }

    // ==== B4: loop mượt — đơn vị lặp có crossfade ==========================

    #[test]
    fn loop_crossfade_applies_when_chain_long_enough() {
        assert_eq!(loop_crossfade_sec(4.0, 0.5), Some(0.5));
        assert_eq!(loop_crossfade_sec(12.0, 2.0), Some(2.0), "D >= 2f + 0.5 → giữ f");
        assert_eq!(loop_crossfade_sec(4.5, 2.0), Some(2.0), "đúng biên 2f + 0.5");
    }

    #[test]
    fn loop_crossfade_off_when_requested_zero_or_chain_too_short() {
        assert_eq!(loop_crossfade_sec(4.0, 0.0), None, "0 = tắt");
        assert_eq!(loop_crossfade_sec(4.0, -1.0), None);
        assert_eq!(loop_crossfade_sec(0.8, 0.5), None, "D < 1s → tắt");
        assert_eq!(loop_crossfade_sec(1.0, 0.0), None);
        assert_eq!(loop_crossfade_sec(f64::NAN, 0.5), None);
        assert_eq!(loop_crossfade_sec(4.0, f64::INFINITY), None, "giá trị vô hạn → tắt, không panic");
    }

    #[test]
    fn loop_crossfade_auto_reduces_for_short_chain() {
        // D = 1.0 → f tối đa = (1.0 - 0.5) / 2 = 0.25
        assert_eq!(loop_crossfade_sec(1.0, 0.5), Some(0.25));
        // D = 2.0 → f tối đa = 0.75 (< 2.0 yêu cầu)
        assert!((loop_crossfade_sec(2.0, 2.0).unwrap() - 0.75).abs() < 1e-9);
        // D = 1.1 → f = 0.3
        assert!((loop_crossfade_sec(1.1, 1.0).unwrap() - 0.3).abs() < 1e-9);
        // Giảm còn dưới 0.1s → coi như tắt (D vừa đủ 1s nhưng f yêu cầu 0.05)
        assert_eq!(loop_crossfade_sec(1.0, 0.05), None);
    }

    #[test]
    fn needs_loop_only_when_output_longer_than_chain() {
        assert!(needs_loop(4.0, 15.0));
        assert!(!needs_loop(10.0, 5.0), "chuỗi dài hơn audio: không lặp");
        assert!(!needs_loop(5.0, 5.0));
        assert!(needs_loop(5.0, 5.01));
    }

    #[test]
    fn loop_unit_filter_trim_and_offset() {
        let f = loop_unit_filter(4.0, 0.5, 30);
        assert!(f.starts_with("[0:v]split=2[la][lb];"), "{f}");
        // f = 0.5s @30fps = 15 khung → cắt giữa khung 14 và 15 (0.483333); fade lùi 1 khung.
        assert!(f.contains("[la]trim=start=0.483333:end=4.000,setpts=PTS-STARTPTS,fps=30[la2];"), "{f}");
        assert!(f.contains("[lb]trim=start=0:end=0.483333,setpts=PTS-STARTPTS,fps=30[lb2];"), "{f}");
        // offset = D - 2f = 4 - 1 = 3.0; duration = f - 1/fps = 0.5 - 0.033333
        assert!(f.contains("[la2][lb2]xfade=transition=fade:duration=0.466667:offset=3.000[vout]"), "{f}");
        assert_eq!(f.matches("[vout]").count(), 1);
    }

    #[test]
    fn loop_unit_filter_offset_varies_with_d_and_f() {
        assert!(loop_unit_filter(10.0, 1.0, 25).contains("offset=8.000"), "10 - 2*1");
        // 0.5s @25fps = 12.5 khung → làm tròn xuống 12 khung = 0.48s → offset = 10 - 0.96
        assert!(loop_unit_filter(10.0, 0.5, 25).contains("offset=9.040"), "f làm tròn xuống 12/25 s");
        assert!(loop_unit_filter(1.0, 0.25, 30).contains("offset=0.533"), "1 - 2*(7/30)");
        assert!(loop_unit_filter(2.0, 0.75, 30).contains("offset=0.533"), "2 - 2*(22/30)");
        assert!(loop_unit_filter(0.0, 0.0, 30).contains("offset=0.000"), "không âm");
    }

    #[test]
    fn loop_unit_filter_snaps_f_to_whole_frames() {
        // f = 0.35s (tự giảm cho chuỗi 1.2s) @30fps = 10.5 khung → 10 khung: U dài đúng 1.2 - 10/30
        // = 26 khung nguyên → stream_loop không nhân/bỏ khung ở mỗi vòng.
        let f = loop_unit_filter(1.2, 0.35, 30);
        assert!(f.contains("trim=start=0.316667:end=1.200"), "{f}");
        assert!(f.contains("trim=start=0:end=0.316667"), "{f}");
        assert!(f.contains("duration=0.300000:offset=0.533"), "{f}");
        // f quá nhỏ → tối thiểu 2 khung (fade 1 khung) để xfade vẫn chạy.
        let tiny = loop_unit_filter(1.2, 0.05, 30);
        assert!(tiny.contains("trim=start=0.050000:end=1.200"), "{tiny}");
        assert!(tiny.contains("duration=0.033333:offset=1.067"), "{tiny}");
        // fps = 0 (probe lỗi) → coi như 1 fps, không chia cho 0.
        assert!(loop_unit_filter(4.0, 0.5, 0).contains("fps=0"), "fps giữ nguyên trong lệnh");
    }

    #[test]
    fn loop_unit_args_single_input_and_maps_vout() {
        let args = build_loop_unit_args(Path::new("/w/chain.mp4"), Path::new("/w/loop.mp4"), 4.0, 0.5, 30);
        assert_eq!(args.iter().filter(|a| *a == "-i").count(), 1, "đúng 1 input là chuỗi");
        let i = args.iter().position(|a| a == "-i").unwrap();
        assert_eq!(args[i + 1], "/w/chain.mp4");
        let fc = args.iter().position(|a| a == "-filter_complex").unwrap();
        assert_eq!(args[fc + 1], loop_unit_filter(4.0, 0.5, 30));
        assert!(args.contains(&"-map".to_string()) && args.contains(&"[vout]".to_string()));
        assert!(args.contains(&"-an".to_string()), "đơn vị lặp không có audio");
        assert_eq!(args.last().unwrap(), "/w/loop.mp4");
        assert!(!args.iter().any(|a| a == "-stream_loop"), "lặp nằm ở pass cuối");
    }

    // ==== B4: trim audio =====================================================

    fn trim(index: usize, start: f64, end: f64) -> AudioTrim {
        AudioTrim { index, start, end }
    }

    #[test]
    fn trim_filter_chain_without_trim_is_empty() {
        assert_eq!(trim_filter_chain(None, 25.0), "");
    }

    #[test]
    fn trim_filter_chain_full_range_has_no_fade() {
        // Trim đúng toàn file (0 → duration): không fade vì sát cả hai mép.
        assert_eq!(trim_filter_chain(Some(&trim(0, 0.0, 25.0)), 25.0), "atrim=start=0.000:end=25.000,asetpts=PTS-STARTPTS");
        // Sát mép trong 0.1s cũng coi là ở mép.
        assert_eq!(
            trim_filter_chain(Some(&trim(0, 0.05, 24.95)), 25.0),
            "atrim=start=0.050:end=24.950,asetpts=PTS-STARTPTS"
        );
    }

    #[test]
    fn trim_filter_chain_inner_trim_fades_both_ends() {
        assert_eq!(
            trim_filter_chain(Some(&trim(0, 5.0, 17.0)), 25.0),
            "atrim=start=5.000:end=17.000,asetpts=PTS-STARTPTS,afade=t=in:st=0:d=0.150,afade=t=out:st=11.700:d=0.300"
        );
    }

    #[test]
    fn trim_filter_chain_skips_fade_at_file_edges() {
        // Cắt ở đầu file (start = 0) → không fade-in, nhưng có fade-out.
        assert_eq!(
            trim_filter_chain(Some(&trim(0, 0.0, 12.0)), 25.0),
            "atrim=start=0.000:end=12.000,asetpts=PTS-STARTPTS,afade=t=out:st=11.700:d=0.300"
        );
        // Cắt ở cuối file (end = duration) → có fade-in, không fade-out.
        assert_eq!(
            trim_filter_chain(Some(&trim(0, 13.0, 25.0)), 25.0),
            "atrim=start=13.000:end=25.000,asetpts=PTS-STARTPTS,afade=t=in:st=0:d=0.150"
        );
    }

    #[test]
    fn trimmed_len_uses_trim_only_for_matching_index() {
        let trims = vec![trim(1, 5.0, 17.0), trim(0, 2.0, 3.0)];
        assert_eq!(trimmed_len(&trims, 0, 25.0), 1.0);
        assert_eq!(trimmed_len(&trims, 1, 25.0), 12.0);
        assert_eq!(trimmed_len(&trims, 2, 30.0), 30.0, "không trim → trọn file");
        assert_eq!(trimmed_len(&[], 0, 25.0), 25.0);
    }

    #[test]
    fn audio_merge_single_file_with_trim_maps_a0_without_concat() {
        let args = build_audio_merge_args(
            &[PathBuf::from("/w/a.wav")],
            &[trim(0, 5.0, 17.0)],
            &[25.0],
            Path::new("/w/audio_merged.m4a"),
        );
        assert_eq!(args.iter().filter(|a| *a == "-i").count(), 1);
        let fc = args.iter().position(|a| a == "-filter_complex").unwrap();
        assert_eq!(
            args[fc + 1],
            "[0:a]aresample=44100,aformat=channel_layouts=stereo,atrim=start=5.000:end=17.000,asetpts=PTS-STARTPTS,afade=t=in:st=0:d=0.150,afade=t=out:st=11.700:d=0.300[a0]"
        );
        let m = args.iter().position(|a| a == "-map").unwrap();
        assert_eq!(args[m + 1], "[a0]");
        assert!(args.join(" ").contains("-c:a aac -b:a 192k"));
        assert_eq!(args.last().unwrap(), "/w/audio_merged.m4a");
    }

    #[test]
    fn audio_merge_two_files_different_trims_each_in_own_chain() {
        let args = build_audio_merge_args(
            &[PathBuf::from("/w/a.wav"), PathBuf::from("/w/b.mp3")],
            &[trim(1, 2.0, 10.0), trim(0, 0.8, 15.0)],
            &[24.8, 40.0],
            Path::new("/w/audio_merged.m4a"),
        );
        assert_eq!(args.iter().filter(|a| *a == "-i").count(), 2);
        let fc = args.iter().position(|a| a == "-filter_complex").unwrap();
        let f = &args[fc + 1];
        // File 0: trim 0.8–15 của file dài 24.8 → fade cả hai đầu (fade-out từ 14.2 - 0.3 = 13.9).
        assert!(f.contains("[0:a]aresample=44100,aformat=channel_layouts=stereo,atrim=start=0.800:end=15.000,asetpts=PTS-STARTPTS,afade=t=in:st=0:d=0.150,afade=t=out:st=13.900:d=0.300[a0];"), "{f}");
        // File 1: trim 2–10 của file dài 40 → fade cả hai đầu.
        assert!(f.contains("[1:a]aresample=44100,aformat=channel_layouts=stereo,atrim=start=2.000:end=10.000,asetpts=PTS-STARTPTS,afade=t=in:st=0:d=0.150,afade=t=out:st=7.700:d=0.300[a1];"), "{f}");
        assert!(f.ends_with("[a0][a1]concat=n=2:v=0:a=1[aout]"), "{f}");
        let m = args.iter().position(|a| a == "-map").unwrap();
        assert_eq!(args[m + 1], "[aout]");
        // Độ dài sau trim của từng file.
        assert!((trimmed_len(&[trim(1, 2.0, 10.0), trim(0, 0.8, 15.0)], 0, 24.8) - 14.2).abs() < 1e-9);
        assert!((trimmed_len(&[trim(1, 2.0, 10.0), trim(0, 0.8, 15.0)], 1, 40.0) - 8.0).abs() < 1e-9);
    }

    #[test]
    fn audio_merge_two_files_without_trim_keeps_legacy_concat() {
        let args = build_audio_merge_args(
            &[PathBuf::from("/w/a.wav"), PathBuf::from("/w/b.mp3")],
            &[],
            &[10.0, 20.0],
            Path::new("/w/out.m4a"),
        );
        let fc = args.iter().position(|a| a == "-filter_complex").unwrap();
        assert_eq!(
            args[fc + 1],
            "[0:a]aresample=44100,aformat=channel_layouts=stereo[a0];[1:a]aresample=44100,aformat=channel_layouts=stereo[a1];[a0][a1]concat=n=2:v=0:a=1[aout]"
        );
    }

    #[test]
    fn validate_audio_trim_accepts_and_clamps_to_file() {
        let ok = validate_audio_trim(&[trim(0, 5.0, 17.0), trim(1, 0.0, 3.5)], &[25.0, 40.0]).unwrap();
        assert_eq!(ok, vec![trim(0, 5.0, 17.0), trim(1, 0.0, 3.5)]);
        // end vượt quá file 0.03s (dung sai) → kẹp về đúng duration.
        let clamped = validate_audio_trim(&[trim(0, 5.0, 25.03)], &[25.0]).unwrap();
        assert_eq!(clamped, vec![trim(0, 5.0, 25.0)]);
        // Đoạn đúng 1 giây là hợp lệ.
        assert!(validate_audio_trim(&[trim(0, 0.0, 1.0)], &[25.0]).is_ok());
    }

    #[test]
    fn validate_audio_trim_rejects_clear_errors() {
        assert!(validate_audio_trim(&[trim(2, 0.0, 5.0)], &[25.0, 30.0])
            .unwrap_err()
            .contains("không có file audio thứ 3"));
        assert!(validate_audio_trim(&[trim(0, 0.0, 5.0), trim(0, 6.0, 9.0)], &[25.0])
            .unwrap_err()
            .contains("trim 2 lần"));
        assert!(validate_audio_trim(&[trim(0, 12.0, 12.0)], &[25.0]).unwrap_err().contains("phải nhỏ hơn end"));
        assert!(validate_audio_trim(&[trim(0, 12.0, 11.0)], &[25.0]).unwrap_err().contains("phải nhỏ hơn end"));
        assert!(validate_audio_trim(&[trim(0, 5.0, 5.5)], &[25.0]).unwrap_err().contains("tối thiểu 1 giây"));
        assert!(validate_audio_trim(&[trim(0, -1.0, 5.0)], &[25.0]).unwrap_err().contains("nằm ngoài file"));
        assert!(validate_audio_trim(&[trim(0, 5.0, 30.0)], &[25.0]).unwrap_err().contains("nằm ngoài file"));
        assert!(validate_audio_trim(&[trim(0, f64::NAN, 5.0)], &[25.0]).unwrap_err().contains("số giây hợp lệ"));
    }
}

#[cfg(test)]
mod mix_tests {
    use super::*;

    fn duck() -> Ducking {
        Ducking { threshold_db: -26.0, ratio: 6.0, attack_ms: 20.0, release_ms: 400.0 }
    }

    fn measured() -> LoudnormMeasured {
        LoudnormMeasured { input_i: -20.1, input_tp: -2.3, input_lra: 7.0, input_thresh: -30.2, target_offset: 0.3 }
    }

    #[test]
    fn mix_needed_only_with_bgm_or_loudnorm() {
        let base = AudioMixSpec { radio_volume_pct: 100.0, bgm_volume_pct: None, ducking: None, loudnorm: None, duration: 20.0, window: None };
        assert!(!base.needed(), "không bgm, không loudnorm → không cần bước trộn");
        assert!(AudioMixSpec { bgm_volume_pct: Some(15.0), ..base }.needed());
        assert!(AudioMixSpec { loudnorm: Some(Loudnorm { target_i: -14.0, measured: None }), ..base }.needed());
        // Ducking mà không có nhạc nền → không tạo bước trộn (không có gì để hạ).
        assert!(!AudioMixSpec { ducking: Some(duck()), ..base }.needed());
    }

    #[test]
    fn radio_chain_resamples_to_stereo_and_applies_volume() {
        assert_eq!(radio_filter_chain(100.0), "aresample=44100,aformat=channel_layouts=stereo");
        assert_eq!(radio_filter_chain(50.0), "aresample=44100,aformat=channel_layouts=stereo,volume=0.5000");
        assert_eq!(radio_filter_chain(0.0), "aresample=44100,aformat=channel_layouts=stereo,volume=0.0000");
        assert_eq!(radio_filter_chain(175.0), "aresample=44100,aformat=channel_layouts=stereo,volume=1.7500");
    }

    #[test]
    fn bgm_chain_fades_at_absolute_times_and_clamps_to_short_radio() {
        assert_eq!(
            bgm_filter_chain(15.0, 20.0),
            "[1:a]aresample=44100,aformat=channel_layouts=stereo,volume=0.1500,afade=t=in:st=0:d=1.000,afade=t=out:st=18.000:d=2.000[bgm]"
        );
        // Radio 1.5s: fade-in 1s, fade-out 1.5s (không quá file) từ 0s.
        assert_eq!(
            bgm_filter_chain(15.0, 1.5),
            "[1:a]aresample=44100,aformat=channel_layouts=stereo,volume=0.1500,afade=t=in:st=0:d=1.000,afade=t=out:st=0.000:d=1.500[bgm]"
        );
        // Radio 0.5s: cả hai fade co bằng 0.5s.
        assert!(bgm_filter_chain(15.0, 0.5).contains("afade=t=in:st=0:d=0.500,afade=t=out:st=0.000:d=0.500[bgm]"));
        // 0% → volume=0 (im lặng hoàn toàn, vẫn giữ nhánh để graph ổn định).
        assert!(bgm_filter_chain(0.0, 20.0).contains("volume=0.0000,"));
    }

    #[test]
    fn ducking_filter_uses_linear_threshold_and_units() {
        // -26 dB → 10^(-26/20) = 0.05012 → "0.0501".
        assert!((db_to_linear(-26.0) - 0.050119).abs() < 1e-5);
        assert_eq!(db_to_linear(0.0), 1.0);
        assert_eq!(
            ducking_filter(&duck()),
            "sidechaincompress=threshold=0.0501:ratio=6.000:attack=20.0:release=400.0"
        );
        assert_eq!(
            ducking_filter(&Ducking { threshold_db: -18.0, ratio: 4.0, attack_ms: 5.0, release_ms: 250.0 }),
            "sidechaincompress=threshold=0.1259:ratio=4.000:attack=5.0:release=250.0"
        );
    }

    #[test]
    fn loudnorm_filter_single_two_pass_and_measure_variants() {
        let single = Loudnorm { target_i: -14.0, measured: None };
        assert_eq!(loudnorm_filter(&single, false), "loudnorm=I=-14.0:TP=-1.5:LRA=11.0");
        // I chỉnh được (vd. -16 cho podcast), TP/LRA cố định.
        assert_eq!(loudnorm_filter(&Loudnorm { target_i: -16.0, measured: None }, false), "loudnorm=I=-16.0:TP=-1.5:LRA=11.0");
        // Lượt đo: kèm print_format=json, KHÔNG có measured/linear.
        assert_eq!(loudnorm_filter(&single, true), "loudnorm=I=-14.0:TP=-1.5:LRA=11.0:print_format=json");
        // Lượt 2: đủ 5 giá trị đo + offset + linear=true.
        let two = loudnorm_filter(&Loudnorm { target_i: -14.0, measured: Some(measured()) }, false);
        assert_eq!(
            two,
            "loudnorm=I=-14.0:TP=-1.5:LRA=11.0:measured_I=-20.10:measured_TP=-2.30:measured_LRA=7.00:measured_thresh=-30.20:offset=0.30:linear=true"
        );
    }

    /// Vị trí của một chuỗi con trong filter graph (để kiểm thứ tự các bước).
    fn pos(hay: &str, needle: &str) -> usize {
        hay.find(needle).unwrap_or_else(|| panic!("thiếu \"{needle}\" trong:\n{hay}"))
    }

    /// Test tổ hợp: có/không bgm × ducking × loudnorm (không/1 lượt/2 lượt) ×
    /// trim × mono/stereo. Mỗi tổ hợp dựng ĐỦ chuỗi lệnh của pipeline
    /// (ghép+trim → đo → trộn → pass cuối video + MP3) rồi kiểm thứ tự và
    /// tính chất bắt buộc. Mono/stereo không đổi lệnh (aformat chuẩn hoá ở
    /// đầu mỗi nhánh) — test xác nhận điều đó tường minh.
    #[test]
    fn mix_combinations_build_consistent_pipeline() {
        #[derive(Clone, Copy, PartialEq)]
        enum Ln {
            None,
            Single,
            TwoPass,
        }
        let mut combos = 0usize;
        // Duyệt đầy đủ 2×2×3×2×2 = 48 tổ hợp.
        for has_bgm in [false, true] {
            for has_duck in [false, true] {
                for ln in [Ln::None, Ln::Single, Ln::TwoPass] {
                    for has_trim in [false, true] {
                        for mono in [false, true] {
                            combos += 1;
                            let src = Path::new(if mono { "/in/mono.wav" } else { "/in/stereo.m4a" });
                            let bgm = Path::new("/in/bgm.mp3");
                            let merged = Path::new("/job/audio_merged.m4a");
                            let radio: &Path = if has_trim {
                                // Bước [0]: 1 file có trim → vẫn qua merge (atrim).
                                let m = build_audio_merge_args(&[src.to_path_buf()], &[AudioTrim { index: 0, start: 2.0, end: 18.0 }], &[20.0], merged);
                                let ms = m.join(" ");
                                let f = pos(&ms, "-filter_complex");
                                assert!(ms[f..].contains("atrim=start=2.000:end=18.000"), "{ms}");
                                merged
                            } else {
                                src
                            };
                            let mix = Path::new("/job/audio_mix.wav");
                            let ducking = (has_bgm && has_duck).then(duck);
                            let loud = match ln {
                                Ln::None => None,
                                Ln::Single => Some(Loudnorm { target_i: -14.0, measured: None }),
                                Ln::TwoPass => Some(Loudnorm { target_i: -14.0, measured: Some(measured()) }),
                            };
                            let spec = AudioMixSpec {
                                radio_volume_pct: 80.0,
                                bgm_volume_pct: has_bgm.then_some(15.0),
                                ducking,
                                loudnorm: loud,
                                duration: 16.0,
                                window: None,
                            };
                            if !spec.needed() {
                                // Không nhạc nền, không loudnorm → pipeline GIỮ đường cũ:
                                // pass cuối đọc thẳng radio (đã ghép/trim) và áp volume ở đó.
                                assert!(!has_bgm && ln == Ln::None);
                                let audio_opts = AudioOptions { volume: 80.0, fade_out: 0.0, fast_mode: false, quality: "fast".into(), encoder: Default::default() };
                                let overlay = crate::textover::OverlaySpec::default();
                                let fin = build_final_args(Path::new("/job/chain.mp4"), radio, Path::new("/job/out.mp4"), 16.0, None, &audio_opts, &overlay, None);
                                assert!(fin.join(" ").contains("-af volume=0.8000"), "{fin:?}");
                                continue;
                            }

                            // --- lượt đo (chỉ chế độ chính xác) ---
                            if ln == Ln::TwoPass {
                                let meas = build_audio_mix_measure_args(radio, has_bgm.then_some(bgm), &spec);
                                let j = meas.join(" ");
                                assert!(j.starts_with("-hide_banner -loglevel info "), "đo phải dùng loglevel info để in JSON: {j}");
                                assert!(j.contains("print_format=json"), "{j}");
                                assert!(!j.contains("linear=true"), "lượt đo chưa có số đo: {j}");
                                assert!(j.ends_with("-map [aout] -t 16.000000 -f null -"), "{j}");
                                assert_eq!(meas.iter().filter(|a| *a == "-i").count(), if has_bgm { 2 } else { 1 }, "{j}");
                            }

                            // --- lượt áp dụng ---
                            let args = build_audio_mix_args(radio, has_bgm.then_some(bgm), mix, &spec);
                            let j = args.join(" ");
                            let f = args.iter().position(|a| a == "-filter_complex").expect("có -filter_complex");
                            let graph = args[f + 1].clone();
                            // Đầu vào: radio là input 0; bgm là input 1 với -stream_loop -1 TRƯỚC -i.
                            assert!(j.starts_with(&format!("-hide_banner -loglevel error -i {} ", radio.display())), "{j}");
                            assert_eq!(j.contains(&format!("-stream_loop -1 -i {} ", bgm.display())), has_bgm, "{j}");
                            assert_eq!(args.iter().filter(|a| *a == "-i").count(), if has_bgm { 2 } else { 1 }, "{j}");
                            // Nhánh radio: luôn stereo 44,1k + volume 80% (đứng TRƯỚC asplit/amix).
                            let radio_prefix = "[0:a]aresample=44100,aformat=channel_layouts=stereo,volume=0.8000[";
                            assert!(graph.starts_with(radio_prefix), "{graph}");
                            // Nhánh nhạc nền chỉ khi có bgm; fade theo thời điểm tuyệt đối.
                            let bgm_branch = "[1:a]aresample=44100,aformat=channel_layouts=stereo,volume=0.1500,afade=t=in:st=0:d=1.000,afade=t=out:st=14.000:d=2.000[bgm]";
                            assert_eq!(graph.contains(bgm_branch), has_bgm, "{graph}");
                            assert_eq!(graph.contains("asplit=2[rmix][rkey]"), has_bgm && has_duck, "{graph}");
                            assert_eq!(graph.contains("sidechaincompress=threshold=0.0501:ratio=6.000:attack=20.0:release=400.0"), has_bgm && has_duck, "{graph}");
                            assert_eq!(graph.contains("amix=inputs=2:duration=first:normalize=0"), has_bgm, "{graph}");
                            assert_eq!(graph.contains("loudnorm=I=-14.0:TP=-1.5:LRA=11.0"), ln != Ln::None, "{graph}");
                            assert_eq!(graph.contains("linear=true"), ln == Ln::TwoPass, "{graph}");
                            assert!(!graph.contains("print_format"), "lượt áp dụng không in JSON: {graph}");
                            // Thứ tự các bước: radio → (nhạc nền → ducking → amix) → loudnorm → aresample.
                            let p_radio = pos(&graph, "[0:a]");
                            if has_bgm {
                                let p_bgm = pos(&graph, "[1:a]");
                                assert!(p_radio < p_bgm, "{graph}");
                                if has_duck {
                                    let p_sc = pos(&graph, "sidechaincompress");
                                    assert!(p_bgm < p_sc, "{graph}");
                                    assert!(graph.contains("[bgm][rkey]sidechaincompress"), "sidechain = radio: {graph}");
                                    assert!(graph.contains("[rmix][music]amix"), "{graph}");
                                } else {
                                    assert!(graph.contains("[radio][bgm]amix"), "{graph}");
                                }
                                let p_amix = pos(&graph, "amix=");
                                assert!(p_bgm < p_amix, "{graph}");
                                if ln != Ln::None {
                                    assert!(p_amix < pos(&graph, "loudnorm"), "{graph}");
                                }
                            } else {
                                assert!(!graph.contains("[1:a]") && !graph.contains("amix"), "{graph}");
                                // Không bgm: loudnorm (nếu có) đọc thẳng radio.
                                if ln != Ln::None {
                                    assert!(graph.contains("volume=0.8000[mix];[mix]loudnorm"), "{graph}");
                                }
                            }
                            // Kết thúc graph luôn [aout], stereo: loudnorm đi kèm aresample 44,1k.
                            assert!(graph.ends_with("[aout]"), "{graph}");
                            assert_eq!(graph.contains(",aresample=44100[aout]"), ln != Ln::None, "{graph}");
                            // Output: map [aout], WAV 16-bit, stereo, cắt đúng độ dài radio, ghi ra mix.
                            assert!(j.ends_with(&format!("-map [aout] -t 16.000000 -c:a pcm_s16le -ac 2 -y {}", mix.display())), "{j}");

                            // --- pass cuối đọc bản trộn với volume 100 (đã áp ở bước trộn) ---
                            let audio_opts = AudioOptions { volume: 100.0, fade_out: 0.0, fast_mode: false, quality: "fast".into(), encoder: Default::default() };
                            let overlay = crate::textover::OverlaySpec::default();
                            let fin = build_final_args(Path::new("/job/chain.mp4"), mix, Path::new("/job/out.mp4"), 16.0, None, &audio_opts, &overlay, None);
                            let fj = fin.join(" ");
                            assert!(fj.contains(&format!("-i {} -map 0:v:0 -map 1:a:0", mix.display())), "{fj}");
                            assert!(fj.contains("-map 1:a:0") && fj.contains("-c:a aac"), "{fj}");
                            assert!(!fj.contains("volume="), "volume radio chỉ áp MỘT lần (ở bước trộn): {fj}");
                            assert!(fj.contains("-ac 2 -t 16.000000"), "{fj}");
                            let mp3 = build_mp3_args(mix, Path::new("/job/out.mp3"), 16.0, None, &audio_opts);
                            let mj = mp3.join(" ");
                            assert!(mj.contains("-map 0:a:0 -c:a libmp3lame -b:a 320k -ar 44100 -ac 2 -t 16.000000"), "{mj}");
                            assert!(!mj.contains("volume="), "{mj}");
                        }
                    }
                }
            }
        }
        assert_eq!(combos, 48);
    }

    #[test]
    fn mix_without_bgm_without_loudnorm_is_still_well_formed() {
        // Trường hợp biên (pipeline không gọi) vẫn ra graph hợp lệ: radio thẳng [aout].
        let spec = AudioMixSpec { radio_volume_pct: 100.0, bgm_volume_pct: None, ducking: None, loudnorm: None, duration: 5.0, window: None };
        assert_eq!(audio_mix_filter_complex(&spec, false), "[0:a]aresample=44100,aformat=channel_layouts=stereo[aout]");
        // Ducking khai báo nhưng không có bgm → bỏ qua, không tạo sidechain.
        let spec2 = AudioMixSpec { ducking: Some(duck()), ..spec };
        let g = audio_mix_filter_complex(&spec2, false);
        assert!(!g.contains("sidechaincompress") && !g.contains("asplit"), "{g}");
    }

    /// C3 cửa sổ trộn: radio đọc đúng đoạn, nhạc nền dời pha bằng atrim,
    /// không fade-in giữa bài, `-t` = độ dài cửa sổ.
    #[test]
    fn mix_window_doc_doan_va_doi_pha_nhac_nen() {
        let radio = Path::new("/job/radio.wav");
        let bgm = Path::new("/job/bgm.mp3");
        let base = AudioMixSpec {
            radio_volume_pct: 100.0,
            bgm_volume_pct: Some(20.0),
            ducking: None,
            loudnorm: None,
            duration: 600.0,
            window: None,
        };
        let spec = AudioMixSpec { window: Some(MixWindow { start: 125.0, len: 10.0, bgm_offset: Some(65.0) }), ..base };
        let args = build_audio_mix_args(radio, Some(bgm), Path::new("/job/mix.wav"), &spec);
        let s = args.join(" ");
        assert!(
            s.starts_with("-hide_banner -loglevel error -ss 125.000 -t 10.000 -i /job/radio.wav -stream_loop -1 -i /job/bgm.mp3"),
            "{s}"
        );
        let fc = args.iter().position(|a| a == "-filter_complex").expect("thiếu filter_complex");
        // Giữa bài: không fade-in; fade-out vẫn đặt theo mốc cuối bài (còn 475s →
        // st = 473) nên nằm ngoài `-t 10` và không chạm vào bản xem thử.
        assert_eq!(
            args[fc + 1],
            "[0:a]aresample=44100,aformat=channel_layouts=stereo[radio];\
             [1:a]atrim=start=65.000,asetpts=PTS-STARTPTS,aresample=44100,aformat=channel_layouts=stereo,volume=0.2000,afade=t=out:st=473.000:d=2.000[bgm];\
             [radio][bgm]amix=inputs=2:duration=first:normalize=0[aout]"
        );
        assert!(s.contains(" -t 10.000000 -c:a pcm_s16le"), "{s}");
        // Cửa sổ từ đầu bài → có fade-in 1s, nhạc nền từ đầu; fade-out 2s ở st = 600−2.
        let spec = AudioMixSpec { window: Some(MixWindow { start: 0.0, len: 10.0, bgm_offset: None }), ..base };
        let s = build_audio_mix_args(radio, Some(bgm), Path::new("/job/mix.wav"), &spec).join(" ");
        assert!(
            s.contains(
                "[1:a]atrim=start=0.000,asetpts=PTS-STARTPTS,aresample=44100,aformat=channel_layouts=stereo,volume=0.2000,afade=t=in:st=0:d=1.000,afade=t=out:st=598.000:d=2.000[bgm]"
            ),
            "{s}"
        );
        // Cửa sổ chạm cuối bài (còn đúng 10s) → fade-out 2s đúng chỗ (giây 8 của cửa sổ).
        let spec = AudioMixSpec {
            duration: 135.0,
            window: Some(MixWindow { start: 125.0, len: 10.0, bgm_offset: None }),
            ..base
        };
        let s = build_audio_mix_args(radio, Some(bgm), Path::new("/job/mix.wav"), &spec).join(" ");
        assert!(s.contains("afade=t=out:st=8.000:d=2.000"), "{s}");
        assert!(!s.contains("afade=t=in"), "{s}");
        // Lượt đo loudnorm cũng dùng đúng cửa sổ đó.
        let spec = AudioMixSpec { loudnorm: Some(Loudnorm { target_i: -16.0, measured: None }), ..spec };
        let s = build_audio_mix_measure_args(radio, Some(bgm), &spec).join(" ");
        assert!(s.starts_with("-hide_banner -loglevel info -ss 125.000 -t 10.000 -i /job/radio.wav"), "{s}");
        assert!(s.ends_with("-t 10.000000 -f null -"), "{s}");
        assert_eq!(mix_duration(&spec), 10.0);
        // Không cửa sổ → giữ nguyên hành vi cũ (cả bài, fade-in, -t = độ dài bài).
        let s = build_audio_mix_args(radio, Some(bgm), Path::new("/job/mix.wav"), &base).join(" ");
        assert!(s.starts_with("-hide_banner -loglevel error -i /job/radio.wav -stream_loop -1 -i /job/bgm.mp3 -filter_complex "), "{s}");
        assert!(s.contains("afade=t=in:st=0:d=1.000"), "{s}");
        assert!(s.ends_with("-t 600.000000 -c:a pcm_s16le -ac 2 -y /job/mix.wav"), "{s}");
        assert_eq!(mix_duration(&base), 600.0);
    }

    #[test]
    fn parse_loudnorm_measure_reads_json_block_from_realistic_stderr() {
        let stderr = "[Parsed_loudnorm_0 @ 0x5621a2a1e9c0] \n\
{\n\t\"input_i\" : \"-16.06\",\n\t\"input_tp\" : \"-1.50\",\n\t\"input_lra\" : \"7.20\",\n\t\
\"input_thresh\" : \"-26.60\",\n\t\"output_i\" : \"-14.00\",\n\t\"output_tp\" : \"-1.50\",\n\t\
\"output_lra\" : \"7.20\",\n\t\"output_thresh\" : \"-26.60\",\n\t\"normalization_type\" : \"dynamic\",\n\t\
\"target_offset\" : \"0.46\"\n}\nsize=N/A time=00:00:20.00 bitrate=N/A\n";
        let m = parse_loudnorm_measure(stderr).unwrap();
        assert_eq!(m, LoudnormMeasured { input_i: -16.06, input_tp: -1.5, input_lra: 7.2, input_thresh: -26.6, target_offset: 0.46 });
        // File im lặng hoàn toàn → input_i = "-inf" → None (caller rơi về 1 lượt).
        let silent = "[Parsed_loudnorm_0 @ 0x1] \n{\n\t\"input_i\" : \"-inf\",\n\t\"input_tp\" : \"-inf\",\n\t\
\"input_lra\" : \"0.00\",\n\t\"input_thresh\" : \"-70.00\",\n\t\"target_offset\" : \"0.00\"\n}\n";
        assert!(parse_loudnorm_measure(silent).is_none());
        assert!(parse_loudnorm_measure("không có gì ở đây").is_none());
        assert!(parse_loudnorm_measure("[x] {\"input_i\": \"-1.0\"}").is_none(), "thiếu field → None");
        // "{" lạ trong metadata trước khối JSON không làm lệch điểm bắt đầu.
        let noisy = format!("Input #0, mp3, from 'a{{b.mp3'\n{stderr}");
        assert_eq!(parse_loudnorm_measure(&noisy).unwrap().input_i, -16.06);
    }
}
