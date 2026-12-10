//! `MediaInfo` cùng các struct đọc kết quả ffprobe và hàm `probe` một
//! file media.


use std::path::{Path};

use anyhow::{Context, Result, bail};
use serde::{Deserialize};

use tokio::process::Command;

use super::ffprobe_bin;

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
