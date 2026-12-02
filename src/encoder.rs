//! C3: encoder phần cứng — dò tìm lúc khởi động, chọn encoder theo tuỳ chọn
//! người dùng và ánh xạ 3 mức chất lượng sang tham số từng encoder.
//!
//! Mọi quyết định ở đây là HÀM THUẦN (nhận chuỗi/output đã dò, không làm IO)
//! để unit test chạy được trên máy không GPU bằng dữ liệu dò giả. Phần IO
//! ([`list_encoders`], [`probe_encoder`], [`detect_available`]) chỉ chạy một
//! lần lúc khởi động và kết quả được cache trong `JobStore`.
//!
//! Encoder GPU khi render có thể lỗi giữa chừng (driver, hết bộ nhớ, SDK không
//! khớp) → pipeline gọi [`fallback_chain`] để tự chạy lại bằng libx264.

use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// Thời gian chờ tối đa cho 1 lần thử encode 1 khung (driver treo không được
/// làm treo khởi động app).
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// Danh sách encoder H.264 được hỗ trợ. Tên serde = tên codec của ffmpeg.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum VideoEncoder {
    /// CPU — luôn có (baseline, là đích dự phòng của mọi encoder GPU).
    #[default]
    Libx264,
    /// NVIDIA.
    H264Nvenc,
    /// Intel Quick Sync Video.
    H264Qsv,
    /// Apple (macOS).
    H264Videotoolbox,
    /// AMD Advanced Media Framework.
    H264Amf,
}

/// Thứ tự ưu tiên khi người dùng chọn "Tự động": GPU nào đứng trước trong
/// danh sách này mà máy dò thấy thì dùng (máy có 2 card đồ hoạ là hiếm; thứ tự
/// chỉ để kết quả ổn định).
pub const GPU_PRIORITY: [VideoEncoder; 4] = [
    VideoEncoder::H264Nvenc,
    VideoEncoder::H264Qsv,
    VideoEncoder::H264Videotoolbox,
    VideoEncoder::H264Amf,
];

impl VideoEncoder {
    /// Tên codec của ffmpeg (`-c:v <tên>`).
    pub fn name(self) -> &'static str {
        match self {
            VideoEncoder::Libx264 => "libx264",
            VideoEncoder::H264Nvenc => "h264_nvenc",
            VideoEncoder::H264Qsv => "h264_qsv",
            VideoEncoder::H264Videotoolbox => "h264_videotoolbox",
            VideoEncoder::H264Amf => "h264_amf",
        }
    }

    /// Tên hiển thị trong UI / log.
    pub fn label(self) -> &'static str {
        match self {
            VideoEncoder::Libx264 => "CPU (libx264)",
            VideoEncoder::H264Nvenc => "NVIDIA NVENC",
            VideoEncoder::H264Qsv => "Intel Quick Sync",
            VideoEncoder::H264Videotoolbox => "Apple VideoToolbox",
            VideoEncoder::H264Amf => "AMD AMF",
        }
    }

    /// "NVIDIA NVENC (h264_nvenc)"; nhãn libx264 đã kèm tên codec nên giữ
    /// nguyên "CPU (libx264)" (không lặp "… (libx264) (libx264)").
    pub fn display(self) -> String {
        let label = self.label();
        if label.contains(self.name()) {
            label.to_string()
        } else {
            format!("{label} ({})", self.name())
        }
    }

    /// Định dạng pixel của pass cuối. ffmpeg từ chối `-pix_fmt` nằm ngoài danh
    /// sách của encoder ("Specified pixel format … is invalid or not
    /// supported"): `h264_qsv` chỉ nhận `nv12`/`qsv`, các encoder khác nhận
    /// `yuv420p` (giữ nguyên như trước C3 cho libx264).
    pub fn pix_fmt(self) -> &'static str {
        match self {
            VideoEncoder::H264Qsv => "nv12",
            _ => "yuv420p",
        }
    }

    pub fn is_gpu(self) -> bool {
        self != VideoEncoder::Libx264
    }

    /// Đọc tên codec (hoặc alias `nvenc`, `qsv`, `videotoolbox`, `amf`).
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "libx264" | "x264" | "cpu" => Some(VideoEncoder::Libx264),
            "h264_nvenc" | "nvenc" => Some(VideoEncoder::H264Nvenc),
            "h264_qsv" | "qsv" => Some(VideoEncoder::H264Qsv),
            "h264_videotoolbox" | "videotoolbox" => Some(VideoEncoder::H264Videotoolbox),
            "h264_amf" | "amf" => Some(VideoEncoder::H264Amf),
            _ => None,
        }
    }
}

/// Lựa chọn của người dùng trên UI (giá trị gửi trong `options.encoder`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EncoderChoice {
    /// "auto" — ưu tiên GPU nếu máy dò thấy, không thì CPU.
    #[default]
    Auto,
    /// "cpu" / "libx264".
    Cpu,
    /// Một encoder GPU cụ thể.
    Gpu(VideoEncoder),
}

impl EncoderChoice {
    /// Đọc giá trị từ UI/API (không phân biệt hoa thường). Chuỗi rỗng = auto.
    /// Tên lạ → lỗi (create_job trả 400) để không nuốt cấu hình sai.
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "" | "auto" => Ok(EncoderChoice::Auto),
            "cpu" | "libx264" | "x264" => Ok(EncoderChoice::Cpu),
            other => match VideoEncoder::parse(other) {
                Some(e) if e.is_gpu() => Ok(EncoderChoice::Gpu(e)),
                _ => Err(format!(
                    "Bộ mã hoá không hợp lệ \"{s}\" (chỉ nhận: auto, cpu, libx264, h264_nvenc, h264_qsv, h264_videotoolbox, h264_amf)."
                )),
            },
        }
    }

    /// Giá trị gửi lại cho UI/template.
    pub fn as_wire(self) -> &'static str {
        match self {
            EncoderChoice::Auto => "auto",
            EncoderChoice::Cpu => "cpu",
            EncoderChoice::Gpu(e) => e.name(),
        }
    }
}

/// Kết quả chọn encoder cho một job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChosenEncoder {
    pub encoder: VideoEncoder,
    /// Cảnh báo không nghiêm trọng (GPU được chọn nhưng máy không dùng được →
    /// đã rơi về CPU). `None` khi chọn đúng ý.
    pub note: Option<String>,
}

/// Chọn encoder thật sự cho job theo lựa chọn người dùng và danh sách encoder
/// máy DÒ THẤY ([`working_encoders`]). Thuần — test với danh sách giả.
///
/// - `Auto` → GPU đầu tiên trong [`GPU_PRIORITY`] mà máy có; không có → libx264.
/// - `Cpu` → libx264.
/// - `Gpu(x)` → x nếu máy có; không có → libx264 + ghi chú (template kênh lưu
///   chọn GPU rồi mang sang máy khác là trường hợp bình thường).
pub fn choose_encoder(choice: EncoderChoice, available: &[VideoEncoder]) -> ChosenEncoder {
    let has = |e: VideoEncoder| available.contains(&e);
    let cpu = ChosenEncoder { encoder: VideoEncoder::Libx264, note: None };
    match choice {
        EncoderChoice::Auto => {
            for e in GPU_PRIORITY {
                if has(e) {
                    return ChosenEncoder { encoder: e, note: None };
                }
            }
            cpu
        }
        EncoderChoice::Cpu => cpu,
        EncoderChoice::Gpu(want) => {
            if has(want) {
                ChosenEncoder { encoder: want, note: None }
            } else {
                ChosenEncoder {
                    encoder: VideoEncoder::Libx264,
                    note: Some(format!(
                        "Bộ mã hoá {} không dùng được trên máy này — đã xuất bằng CPU (libx264).",
                        want.display()
                    )),
                }
            }
        }
    }
}

/// Đọc output của `ffmpeg -encoders` → các encoder H.264 được hỗ trợ có trong
/// danh sách, theo thứ tự ưu tiên GPU (libx264 đứng đầu). Thuần.
///
/// Mỗi dòng: `<6 cờ> <tên>  <mô tả>` — tên nằm ở cột thứ 2; mô tả có thể chứa
/// chữ trùng tên encoder khác (vd. dòng `libx264 … libx264 H.264`) nên không
/// tra theo từ khoá.
pub fn parse_encoders_list(output: &str) -> Vec<VideoEncoder> {
    let mut listed: Vec<VideoEncoder> = Vec::new();
    for line in output.lines() {
        let mut it = line.split_whitespace();
        let (Some(flags), Some(name)) = (it.next(), it.next()) else { continue };
        // Cột cờ: đúng 6 ký tự trong bảng chữ cờ của ffmpeg (vd. `V....D`).
        if flags.len() != 6 || !flags.chars().all(|c| "VAS.FDXBY".contains(c)) {
            continue;
        }
        if let Some(e) = VideoEncoder::parse(name) {
            if !listed.contains(&e) {
                listed.push(e);
            }
        }
    }
    let mut found = vec![VideoEncoder::Libx264];
    for e in GPU_PRIORITY {
        if listed.contains(&e) {
            found.push(e);
        }
    }
    found
}

/// Danh sách encoder dùng được từ (1) danh sách `ffmpeg -encoders` liệt kê và
/// (2) kết quả thử encode 1 khung thật (`probe_ok`). Thuần.
///
/// libx264 luôn có mặt (app không còn cách nào khác để encode); nếu lệnh thử
/// với libx264 cũng lỗi thì ghi cảnh báo nhưng vẫn giữ — mọi render sẽ báo
/// lỗi rõ ở pass cuối thay vì app từ chối mọi job ngay từ đầu.
pub fn working_encoders(listed: &[VideoEncoder], mut probe_ok: impl FnMut(VideoEncoder) -> bool) -> Vec<VideoEncoder> {
    let mut out = vec![VideoEncoder::Libx264];
    if !listed.contains(&VideoEncoder::Libx264) || !probe_ok(VideoEncoder::Libx264) {
        tracing::warn!("Encoder libx264 không nằm trong `ffmpeg -encoders` hoặc thử encode 1 khung thất bại — vẫn giữ làm encoder mặc định.");
    }
    for e in GPU_PRIORITY {
        if listed.contains(&e) && probe_ok(e) {
            out.push(e);
        }
    }
    out
}

/// Tham số lệnh thử encode 1 khung thật: `-f lavfi -i color=s=256x256
/// -frames:v 1 -c:v <enc> -f null -`. Thuần (test được); [`probe_encoder`]
/// mới chạy ffmpeg.
pub fn probe_args(encoder: VideoEncoder) -> Vec<String> {
    [
        "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "color=s=256x256", "-frames:v", "1",
        "-c:v", encoder.name(), "-f", "null", "-",
    ]
    .into_iter()
    .map(String::from)
    .collect()
}

/// `ffmpeg -hide_banner -encoders` → chuỗi output (rỗng khi không chạy được).
pub async fn list_encoders(ffmpeg: &Path) -> String {
    match tokio::time::timeout(
        PROBE_TIMEOUT,
        tokio::process::Command::new(ffmpeg)
            .args(["-hide_banner", "-encoders"])
            .kill_on_drop(true)
            .output(),
    )
    .await
    {
        Ok(Ok(out)) => String::from_utf8_lossy(&out.stdout).into_owned(),
        Ok(Err(e)) => {
            tracing::warn!("Không chạy được `ffmpeg -encoders` ({e}) — chỉ dùng libx264.");
            String::new()
        }
        Err(_) => {
            tracing::warn!("`ffmpeg -encoders` vượt {} giây — chỉ dùng libx264.", PROBE_TIMEOUT.as_secs());
            String::new()
        }
    }
}

/// Thử encode đúng 1 khung bằng `encoder` — "dùng được" khi ffmpeg thoát 0.
pub async fn probe_encoder(ffmpeg: &Path, encoder: VideoEncoder) -> bool {
    match tokio::time::timeout(
        PROBE_TIMEOUT,
        tokio::process::Command::new(ffmpeg)
            .args(probe_args(encoder))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .status(),
    )
    .await
    {
        Ok(Ok(status)) => status.success(),
        Ok(Err(e)) => {
            tracing::warn!("Không chạy được ffmpeg để thử encoder {}: {e}", encoder.name());
            false
        }
        Err(_) => {
            tracing::warn!("Thử encoder {} vượt {} giây — coi như không dùng được.", encoder.name(), PROBE_TIMEOUT.as_secs());
            false
        }
    }
}

/// Dò encoder lúc khởi động: `ffmpeg -encoders` → thử 1 khung với từng
/// encoder trong danh sách → [`working_encoders`].
///
/// Biến môi trường `RVM_FAKE_GPU_ENCODERS=h264_nvenc,h264_qsv` (CHỈ để test
/// trên máy không GPU): bỏ qua dò thật, báo các encoder này là "dùng được".
/// Render bằng chúng sẽ lỗi và kích hoạt nhánh thử lại bằng libx264.
pub async fn detect_available(ffmpeg: &Path) -> Vec<VideoEncoder> {
    if let Ok(fake) = std::env::var("RVM_FAKE_GPU_ENCODERS") {
        let mut listed = vec![VideoEncoder::Libx264];
        for name in fake.split(',') {
            if let Some(e) = VideoEncoder::parse(name) {
                if !listed.contains(&e) {
                    listed.push(e);
                }
            }
        }
        tracing::warn!(
            encoders = ?listed.iter().map(|e| e.name()).collect::<Vec<_>>(),
            "RVM_FAKE_GPU_ENCODERS: đang GIẢ dò tìm encoder (chỉ dùng để test)"
        );
        return listed;
    }
    let listed = parse_encoders_list(&list_encoders(ffmpeg).await);
    let mut probed: Vec<VideoEncoder> = Vec::new();
    for e in &listed {
        if probe_encoder(ffmpeg, *e).await {
            probed.push(*e);
        }
    }
    working_encoders(&listed, |e| probed.contains(&e))
}

// ---------------------------------------------------------------------------
// Ánh xạ chất lượng → tham số encoder
// ---------------------------------------------------------------------------

/// Ba mức chất lượng của app (giá trị `options.quality`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    Fast,
    Balanced,
    High,
}

impl Quality {
    /// Giá trị lạ/rỗng → balanced (đúng hành vi cũ của `encode_profile`).
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "fast" => Quality::Fast,
            "high" => Quality::High,
            _ => Quality::Balanced,
        }
    }
}

/// Bảng ánh xạ 3 mức chất lượng sang tham số từng encoder (không gồm
/// `-c:v`/`-pix_fmt`). Số QP/CQ dùng cùng thang với CRF của x264 (thấp = nét
/// hơn, file to hơn).
///
/// | mức | libx264 | h264_nvenc | h264_qsv | h264_videotoolbox | h264_amf |
/// |---|---|---|---|---|---|
/// | fast | `-preset veryfast -crf 26` | `-preset p1 -rc vbr -cq 28 -b:v 0` | `-preset veryfast -global_quality 30` | `-q:v 50` | `-quality speed -rc cqp -qp_i 28 -qp_p 28` |
/// | balanced | `-preset veryfast -crf 23` | `-preset p4 -rc vbr -cq 23 -b:v 0` | `-preset medium -global_quality 25` | `-q:v 65` | `-quality balanced -rc cqp -qp_i 23 -qp_p 23` |
/// | high | `-preset slow -crf 18` | `-preset p7 -rc vbr -cq 18 -b:v 0` | `-preset slower -global_quality 20` | `-q:v 80` | `-quality quality -rc cqp -qp_i 18 -qp_p 18` |
///
/// Cơ sở chọn tham số (đối chiếu mã nguồn FFmpeg n7.1.5 — cùng bản ffmpeg
/// app dùng):
/// - nvenc: `preset` p1…p7 (mặc định p4), `rc vbr` + `cq` (0–51, ghi vào
///   `quality` của encoder: "target quality level … for constant quality mode
///   in VBR rate control"); `-b:v 0` vì bitrate mặc định của encoder là 2M,
///   để nguyên thì mức chất lượng bị chặn bởi 2 Mbps.
/// - qsv: `global_quality` → ICQ (1–51) khi không đặt rate control; `preset`
///   veryfast/faster/fast/medium/slow/slower/veryslow.
/// - videotoolbox: `q:v` = `global_quality`, encoder chia cho 118 rồi
///   `quality >= 100 ? 1.0 : quality / 100` → thang 0–100, càng cao càng nét
///   (khác thang CRF).
/// - amf: `quality` = preset tốc độ (speed/balanced/quality) + `rc cqp` với
///   `qp_i`/`qp_p` (0–51) cùng thang để 3 mức thực sự khác nhau về chất lượng.
///
/// Máy phát triển không có GPU: các dòng GPU được unit test về dạng tham số
/// và đối chiếu với mã nguồn; hành vi thật của driver chưa chạy thử ở đây
/// (xem báo cáo C3).
pub fn quality_args(encoder: VideoEncoder, quality: &str) -> Vec<&'static str> {
    use Quality::{Balanced, Fast, High};
    use VideoEncoder::{H264Amf, H264Nvenc, H264Qsv, H264Videotoolbox, Libx264};
    match (encoder, Quality::parse(quality)) {
        (Libx264, Fast) => vec!["-preset", "veryfast", "-crf", "26"],
        (Libx264, Balanced) => vec!["-preset", "veryfast", "-crf", "23"],
        (Libx264, High) => vec!["-preset", "slow", "-crf", "18"],
        (H264Nvenc, Fast) => vec!["-preset", "p1", "-rc", "vbr", "-cq", "28", "-b:v", "0"],
        (H264Nvenc, Balanced) => vec!["-preset", "p4", "-rc", "vbr", "-cq", "23", "-b:v", "0"],
        (H264Nvenc, High) => vec!["-preset", "p7", "-rc", "vbr", "-cq", "18", "-b:v", "0"],
        (H264Qsv, Fast) => vec!["-preset", "veryfast", "-global_quality", "30"],
        (H264Qsv, Balanced) => vec!["-preset", "medium", "-global_quality", "25"],
        (H264Qsv, High) => vec!["-preset", "slower", "-global_quality", "20"],
        (H264Videotoolbox, Fast) => vec!["-q:v", "50"],
        (H264Videotoolbox, Balanced) => vec!["-q:v", "65"],
        (H264Videotoolbox, High) => vec!["-q:v", "80"],
        (H264Amf, Fast) => vec!["-quality", "speed", "-rc", "cqp", "-qp_i", "28", "-qp_p", "28"],
        (H264Amf, Balanced) => vec!["-quality", "balanced", "-rc", "cqp", "-qp_i", "23", "-qp_p", "23"],
        (H264Amf, High) => vec!["-quality", "quality", "-rc", "cqp", "-qp_i", "18", "-qp_p", "18"],
    }
}

/// Khối tham số encode video đầy đủ cho pass cuối:
/// `-c:v <enc> <tham số theo mức chất lượng> -pix_fmt <theo encoder>` (xem
/// [`VideoEncoder::pix_fmt`]). `x264_preset_override = Some("ultrafast")`
/// (bản xem thử) → thay `-preset` của libx264, giữ crf.
pub fn encode_args(encoder: VideoEncoder, quality: &str, x264_preset_override: Option<&str>) -> Vec<String> {
    let mut args: Vec<String> = vec!["-c:v".into(), encoder.name().into()];
    let mut skip_next = false;
    for a in quality_args(encoder, quality) {
        if skip_next {
            skip_next = false;
            continue;
        }
        if a == "-preset" && encoder == VideoEncoder::Libx264 {
            if let Some(p) = x264_preset_override {
                args.push("-preset".into());
                args.push(p.into());
                skip_next = true;
                continue;
            }
        }
        args.push(a.into());
    }
    args.push("-pix_fmt".into());
    args.push(encoder.pix_fmt().into());
    args
}

/// Trình tự thử khi render: encoder GPU → [GPU, libx264]; libx264 → [libx264].
pub fn fallback_chain(encoder: VideoEncoder) -> Vec<VideoEncoder> {
    if encoder.is_gpu() {
        vec![encoder, VideoEncoder::Libx264]
    } else {
        vec![VideoEncoder::Libx264]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Output giả của `ffmpeg -encoders` trên bản Debian (không GPU).
    const MOCK_NO_GPU: &str = "ffmpeg version 7.1.5 Copyright (c) 2000-2026 the FFmpeg developers\n\
Encoders:\n\
 V..... = Video\n\
 A..... = Audio\n\
 S..... = Subtitle\n\
 ------\n\
 V....D libx264              libx264 H.264 / AVC / MPEG-4 AVC / MPEG-4 part 10 (codec h264)\n\
 V....D libx264rgb           libx264 H.264 / AVC / MPEG-4 AVC / MPEG-4 part 10 RGB (codec h264)\n\
 V....D h264                 libx264 H.264 / AVC / MPEG-4 AVC / MPEG-4 part 10 (codec h264)\n\
 V..... h264_v4l2m2m         V4L2 mem2mem H.264 encoder wrapper (codec h264)\n\
 A....D aac                  AAC (Advanced Audio Coding)\n\
 D..... eac3                 E-AC-3\n";

    /// Output giả trên máy có đủ 4 encoder GPU (mô tả dòng hevc chứa chữ nvenc).
    const MOCK_ALL_GPU: &str = "Encoders:\n\
 ------\n\
 V....D h264_amf             AMD AMF advanced media framework (codec h264)\n\
 V....D h264_nvenc           NVIDIA NVENC H.264 encoder (codec h264)\n\
 V....D h264_qsv             Quick Sync Video H.264 / AVC / MPEG-4 AVC / MPEG-4 part 10 (codec h264)\n\
 V....D h264_videotoolbox    VideoToolbox H.264 Encoder (codec h264)\n\
 V....D hevc_nvenc           NVIDIA NVENC hevc encoder (codec hevc)\n\
 V....D libx264              libx264 H.264 / AVC / MPEG-4 AVC / MPEG-4 part 10 (codec h264)\n";

    #[test]
    fn parse_encoders_list_may_khong_gpu() {
        assert_eq!(parse_encoders_list(MOCK_NO_GPU), vec![VideoEncoder::Libx264]);
        assert_eq!(parse_encoders_list(""), vec![VideoEncoder::Libx264]);
    }

    /// Mô tả chứa "libx264" (dòng libx264rgb/h264) không bị nhầm thành
    /// encoder khác; hevc_nvenc không tính; thứ tự theo GPU_PRIORITY.
    #[test]
    fn parse_encoders_list_day_du() {
        assert_eq!(
            parse_encoders_list(MOCK_ALL_GPU),
            vec![
                VideoEncoder::Libx264,
                VideoEncoder::H264Nvenc,
                VideoEncoder::H264Qsv,
                VideoEncoder::H264Videotoolbox,
                VideoEncoder::H264Amf,
            ]
        );
    }

    #[test]
    fn working_khong_gpu_chi_co_libx264() {
        let listed = parse_encoders_list(MOCK_NO_GPU);
        assert_eq!(working_encoders(&listed, |_| true), vec![VideoEncoder::Libx264]);
    }

    #[test]
    fn working_bo_qua_gpu_thu_loi() {
        let listed = parse_encoders_list(MOCK_ALL_GPU);
        // nvenc liệt kê nhưng thử encode lỗi (driver) → chỉ còn 3 GPU kia.
        let ok = working_encoders(&listed, |e| e != VideoEncoder::H264Nvenc);
        assert_eq!(
            ok,
            vec![VideoEncoder::Libx264, VideoEncoder::H264Qsv, VideoEncoder::H264Videotoolbox, VideoEncoder::H264Amf]
        );
        // Mọi GPU đều lỗi → chỉ libx264.
        assert_eq!(working_encoders(&listed, |e| !e.is_gpu()), vec![VideoEncoder::Libx264]);
    }

    #[test]
    fn working_van_giu_libx264_khi_thu_loi() {
        // libx264 không liệt kê / lỗi khi thử → vẫn giữ làm baseline (kèm cảnh báo log).
        let ok = working_encoders(&[VideoEncoder::H264Nvenc], |_| false);
        assert_eq!(ok, vec![VideoEncoder::Libx264]);
        // GPU liệt kê và thử OK vẫn được thêm, bất kể libx264 có qua được không.
        let ok = working_encoders(&[VideoEncoder::H264Nvenc], |e| e != VideoEncoder::Libx264);
        assert_eq!(ok, vec![VideoEncoder::Libx264, VideoEncoder::H264Nvenc]);
    }

    #[test]
    fn choose_auto_uu_tien_gpu() {
        let all = [VideoEncoder::Libx264, VideoEncoder::H264Nvenc, VideoEncoder::H264Qsv];
        let c = choose_encoder(EncoderChoice::Auto, &all);
        assert_eq!(c.encoder, VideoEncoder::H264Nvenc);
        assert!(c.note.is_none());
        // Không có nvenc → GPU tiếp theo trong thứ tự ưu tiên.
        let c = choose_encoder(EncoderChoice::Auto, &[VideoEncoder::Libx264, VideoEncoder::H264Amf]);
        assert_eq!(c.encoder, VideoEncoder::H264Amf);
    }

    #[test]
    fn choose_auto_khong_gpu_ve_cpu() {
        let c = choose_encoder(EncoderChoice::Auto, &[VideoEncoder::Libx264]);
        assert_eq!(c.encoder, VideoEncoder::Libx264);
        assert!(c.note.is_none());
        // Danh sách rỗng (chưa dò) → CPU, không panic.
        assert_eq!(choose_encoder(EncoderChoice::Auto, &[]).encoder, VideoEncoder::Libx264);
    }

    #[test]
    fn choose_cpu() {
        let all = [VideoEncoder::Libx264, VideoEncoder::H264Nvenc];
        let c = choose_encoder(EncoderChoice::Cpu, &all);
        assert_eq!(c.encoder, VideoEncoder::Libx264);
        assert!(c.note.is_none());
    }

    #[test]
    fn choose_gpu_cu_the_dung_duoc() {
        let all = [VideoEncoder::Libx264, VideoEncoder::H264Nvenc, VideoEncoder::H264Qsv];
        let c = choose_encoder(EncoderChoice::Gpu(VideoEncoder::H264Qsv), &all);
        assert_eq!(c.encoder, VideoEncoder::H264Qsv);
        assert!(c.note.is_none());
    }

    /// Fallback ở bước CHỌN: GPU được yêu cầu nhưng máy không có → CPU + ghi chú.
    #[test]
    fn choose_gpu_khong_dung_duoc_ve_cpu() {
        let c = choose_encoder(EncoderChoice::Gpu(VideoEncoder::H264Amf), &[VideoEncoder::Libx264, VideoEncoder::H264Nvenc]);
        assert_eq!(c.encoder, VideoEncoder::Libx264);
        let note = c.note.expect("phải có ghi chú cảnh báo");
        assert!(note.contains("h264_amf") && note.contains("libx264"), "{note}");
    }

    #[test]
    fn parse_choice() {
        assert_eq!(EncoderChoice::parse("auto"), Ok(EncoderChoice::Auto));
        assert_eq!(EncoderChoice::parse(""), Ok(EncoderChoice::Auto));
        assert_eq!(EncoderChoice::parse(" AUTO "), Ok(EncoderChoice::Auto));
        assert_eq!(EncoderChoice::parse("cpu"), Ok(EncoderChoice::Cpu));
        assert_eq!(EncoderChoice::parse("libx264"), Ok(EncoderChoice::Cpu));
        assert_eq!(EncoderChoice::parse("h264_nvenc"), Ok(EncoderChoice::Gpu(VideoEncoder::H264Nvenc)));
        assert_eq!(EncoderChoice::parse("H264_QSV"), Ok(EncoderChoice::Gpu(VideoEncoder::H264Qsv)));
        assert_eq!(EncoderChoice::parse("h264_videotoolbox"), Ok(EncoderChoice::Gpu(VideoEncoder::H264Videotoolbox)));
        assert_eq!(EncoderChoice::parse("h264_amf"), Ok(EncoderChoice::Gpu(VideoEncoder::H264Amf)));
        assert!(EncoderChoice::parse("vaio").is_err());
        assert_eq!(EncoderChoice::Gpu(VideoEncoder::H264Qsv).as_wire(), "h264_qsv");
        assert_eq!(EncoderChoice::Cpu.as_wire(), "cpu");
    }

    #[test]
    fn quality_libx264_giu_dung_thong_so_cu() {
        assert_eq!(quality_args(VideoEncoder::Libx264, "fast"), vec!["-preset", "veryfast", "-crf", "26"]);
        assert_eq!(quality_args(VideoEncoder::Libx264, "balanced"), vec!["-preset", "veryfast", "-crf", "23"]);
        assert_eq!(quality_args(VideoEncoder::Libx264, "high"), vec!["-preset", "slow", "-crf", "18"]);
        // Giá trị lạ → balanced.
        assert_eq!(quality_args(VideoEncoder::Libx264, ""), quality_args(VideoEncoder::Libx264, "balanced"));
    }

    /// nvenc: -preset p1/p4/p7 + -cq giảm dần (thấp = nét hơn), luôn kèm -b:v 0.
    #[test]
    fn quality_nvenc_dung_cq() {
        let fast = quality_args(VideoEncoder::H264Nvenc, "fast");
        let mid = quality_args(VideoEncoder::H264Nvenc, "balanced");
        let high = quality_args(VideoEncoder::H264Nvenc, "high");
        for (args, preset, cq) in [(&fast, "p1", "28"), (&mid, "p4", "23"), (&high, "p7", "18")] {
            let i = args.iter().position(|a| *a == "-cq").expect("phải có -cq");
            assert_eq!(args[i + 1], cq);
            assert!(args.contains(&"-preset") && args.contains(&preset), "{args:?}");
            assert!(args.contains(&"-b:v") && args.contains(&"0"), "{args:?}");
        }
    }

    #[test]
    fn quality_qsv_dung_global_quality() {
        let args = quality_args(VideoEncoder::H264Qsv, "high");
        let i = args.iter().position(|a| *a == "-global_quality").expect("phải có -global_quality");
        assert_eq!(args[i + 1], "20");
        assert!(args.contains(&"-preset"));
        assert!(!args.contains(&"-cq"));
    }

    #[test]
    fn quality_videotoolbox_dung_qv() {
        let args = quality_args(VideoEncoder::H264Videotoolbox, "balanced");
        assert_eq!(args, vec!["-q:v", "65"]);
        // Càng cao càng nét: fast 55 < balanced 65 < high 75.
        let num = |q: &str| quality_args(VideoEncoder::H264Videotoolbox, q)[1].parse::<u32>().unwrap();
        assert!(num("fast") < num("balanced") && num("balanced") < num("high"));
    }

    #[test]
    fn quality_amf_dung_quality() {
        assert_eq!(quality_args(VideoEncoder::H264Amf, "fast")[1], "speed");
        assert_eq!(quality_args(VideoEncoder::H264Amf, "balanced")[1], "balanced");
        assert_eq!(quality_args(VideoEncoder::H264Amf, "high")[1], "quality");
        let args = quality_args(VideoEncoder::H264Amf, "fast");
        assert!(args.contains(&"-rc") && args.contains(&"cqp") && args.contains(&"-qp_i"), "{args:?}");
    }

    #[test]
    fn encode_args_dung_dang() {
        // libx264: khối tham số giữ nguyên như trước C3.
        assert_eq!(
            encode_args(VideoEncoder::Libx264, "balanced", None),
            vec!["-c:v", "libx264", "-preset", "veryfast", "-crf", "23", "-pix_fmt", "yuv420p"]
        );
        // Ghi đè preset x264 cho bản xem thử.
        assert_eq!(
            encode_args(VideoEncoder::Libx264, "fast", Some("ultrafast")),
            vec!["-c:v", "libx264", "-preset", "ultrafast", "-crf", "26", "-pix_fmt", "yuv420p"]
        );
        // GPU: -c:v <tên ffmpeg> … -pix_fmt yuv420p.
        let nv = encode_args(VideoEncoder::H264Nvenc, "high", Some("ultrafast"));
        assert_eq!(&nv[..2], &["-c:v".to_string(), "h264_nvenc".to_string()]);
        assert!(nv.contains(&"-cq".to_string()) && !nv.contains(&"ultrafast".to_string()), "{nv:?}");
        assert!(nv.ends_with(&["-pix_fmt".to_string(), "yuv420p".to_string()]));
        assert_eq!(
            encode_args(VideoEncoder::H264Qsv, "fast", None),
            vec!["-c:v", "h264_qsv", "-preset", "veryfast", "-global_quality", "30", "-pix_fmt", "nv12"]
        );
    }

    /// `-pix_fmt` phải nằm trong danh sách ffmpeg nhận cho từng encoder: qsv
    /// chỉ nhận nv12/qsv, các encoder khác nhận yuv420p.
    #[test]
    fn pix_fmt_theo_encoder() {
        assert_eq!(VideoEncoder::H264Qsv.pix_fmt(), "nv12");
        for e in [VideoEncoder::Libx264, VideoEncoder::H264Nvenc, VideoEncoder::H264Videotoolbox, VideoEncoder::H264Amf] {
            assert_eq!(e.pix_fmt(), "yuv420p", "{}", e.name());
        }
    }

    /// Bảng ánh xạ: mỗi encoder có đủ 3 mức và 3 mức THỰC SỰ khác nhau ở
    /// tham số chất lượng (nvenc -cq, qsv -global_quality, videotoolbox -q:v,
    /// amf -qp_i đều giảm/tăng đều theo mức).
    #[test]
    fn bang_anh_xa_ba_muc_khac_nhau() {
        let num = |e: VideoEncoder, q: &str, key: &str| -> i32 {
            let a = quality_args(e, q);
            let i = a.iter().position(|x| *x == key).unwrap_or_else(|| panic!("{} thiếu {key}", e.name()));
            a[i + 1].parse().unwrap()
        };
        // Thang CRF (thấp = nét): fast > balanced > high.
        for (e, key) in [
            (VideoEncoder::H264Nvenc, "-cq"),
            (VideoEncoder::H264Qsv, "-global_quality"),
            (VideoEncoder::H264Amf, "-qp_i"),
            (VideoEncoder::Libx264, "-crf"),
        ] {
            let (f, b, h) = (num(e, "fast", key), num(e, "balanced", key), num(e, "high", key));
            assert!(f > b && b > h, "{} {key}: {f} {b} {h}", e.name());
        }
        // Thang VideoToolbox (cao = nét).
        let (f, b, h) = (
            num(VideoEncoder::H264Videotoolbox, "fast", "-q:v"),
            num(VideoEncoder::H264Videotoolbox, "balanced", "-q:v"),
            num(VideoEncoder::H264Videotoolbox, "high", "-q:v"),
        );
        assert!(f < b && b < h, "videotoolbox q:v: {f} {b} {h}");
        // Đúng tham số đề bài cho từng encoder ở cả 3 mức: nvenc -cq,
        // qsv -global_quality, videotoolbox -q:v, amf -quality (VideoToolbox
        // không có tuỳ chọn tốc độ kiểu preset trong ffmpeg).
        for (e, key) in [
            (VideoEncoder::H264Nvenc, "-cq"),
            (VideoEncoder::H264Qsv, "-global_quality"),
            (VideoEncoder::H264Videotoolbox, "-q:v"),
            (VideoEncoder::H264Amf, "-quality"),
        ] {
            for q in ["fast", "balanced", "high"] {
                let a = quality_args(e, q);
                assert!(a.windows(2).any(|w| w[0] == key), "{e:?} {q} thiếu {key}: {a:?}");
            }
        }
        // nvenc/qsv/amf ngoài ra còn có preset tốc độ thay đổi theo mức.
        for (e, p) in [
            (VideoEncoder::H264Nvenc, "-preset"),
            (VideoEncoder::H264Qsv, "-preset"),
            (VideoEncoder::H264Amf, "-quality"),
        ] {
            let val = |q: &str| {
                let a = quality_args(e, q);
                let i = a.iter().position(|x| *x == p).expect("preset");
                a[i + 1].to_string()
            };
            assert_ne!(val("fast"), val("high"), "{e:?} preset fast/high");
            assert_ne!(val("fast"), val("balanced"), "{e:?} preset fast/balanced");
        }
    }

    #[test]
    fn fallback_chain_gpu_thu_lai_bang_libx264() {
        assert_eq!(
            fallback_chain(VideoEncoder::H264Nvenc),
            vec![VideoEncoder::H264Nvenc, VideoEncoder::Libx264]
        );
        assert_eq!(fallback_chain(VideoEncoder::H264Amf), vec![VideoEncoder::H264Amf, VideoEncoder::Libx264]);
        assert_eq!(fallback_chain(VideoEncoder::Libx264), vec![VideoEncoder::Libx264]);
    }

    #[test]
    fn probe_args_dung_mot_khung_lavfi() {
        let a = probe_args(VideoEncoder::H264Qsv);
        let j = a.join(" ");
        assert!(j.starts_with("-hide_banner -loglevel error -f lavfi -i color=s=256x256 -frames:v 1 "), "{j}");
        assert!(j.ends_with("-c:v h264_qsv -f null -"), "{j}");
    }

    #[test]
    fn ten_va_nhan() {
        assert_eq!(VideoEncoder::H264Videotoolbox.name(), "h264_videotoolbox");
        assert_eq!(VideoEncoder::Libx264.name(), "libx264");
        assert!(VideoEncoder::H264Amf.is_gpu() && !VideoEncoder::Libx264.is_gpu());
        assert_eq!(VideoEncoder::H264Nvenc.display(), "NVIDIA NVENC (h264_nvenc)");
        // C5: nhãn CPU đã kèm tên codec → không lặp lại.
        assert_eq!(VideoEncoder::Libx264.display(), "CPU (libx264)");
        assert_eq!(serde_json::to_string(&VideoEncoder::H264Qsv).unwrap(), "\"h264_qsv\"");
    }
}
