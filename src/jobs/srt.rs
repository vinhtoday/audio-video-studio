//! Sinh phụ đề SRT tự động cho job: đo im lặng/phát hiện tiếng nói, cắt
//! WAV 16 kHz, gọi ASR (online hoặc local) và định dạng thời gian SRT.


use std::path::PathBuf;

use tokio_util::sync::CancellationToken;

use super::AsrRenderOpts;

// ---------------------------------------------------------------------------
// Phụ đề tự động — chiến lược 2 bước (không cần timestamps từ ASR):
// 1. ffmpeg silencedetect chia audio thành các đoạn có tiếng (≥ 0.8s, ngắt
//    khi im ≥ 0.35s) → khoảng [start, end] cho mỗi câu.
// 2. Mỗi đoạn cắt ra WAV 16k mono → gọi `z-ai asr` → text.
// Ghép thành SRT chuẩn (số thứ tự + HH:MM:SS,mmm).
// ---------------------------------------------------------------------------
/// F3: lấy tuỳ chọn ASR từ SubtitleOptions của request.
pub(crate) fn asr_render_opts(s: &crate::textover::SubtitleOptions) -> AsrRenderOpts {
    AsrRenderOpts {
        engine: if s.asr_engine == "online" { "online".into() } else { "local".into() },
        model: s.asr_model.clone(),
        language: s.asr_lang.clone(),
    }
}

/// Sinh file SRT phụ đề tự động. Engine "local" (mặc định): whisper-cli nhận
/// dạng một file wav 16 kHz đúng audio sau trim/ghép, có mốc từ → ghi thêm
/// `auto_subtitle_words.json` để render karaoke. Engine "online": giữ nguyên
/// chiến lược silencedetect + `z-ai asr` như trước.
pub(crate) async fn generate_srt_auto(
    audio_path: &std::path::Path,
    total_duration: f64,
    asr_opts: &AsrRenderOpts,
    cancel: &CancellationToken,
) -> Result<PathBuf, String> {
    let dir = audio_path
        .parent()
        .ok_or("Không xác định được thư mục job")?
        .to_path_buf();
    let segments = if asr_opts.engine == "local" {
        generate_srt_local(audio_path, &dir, asr_opts, cancel).await?
    } else {
        asr_online_segments(audio_path, total_duration, cancel, &|_| {}).await?
    };
    let mut srt = String::new();
    let mut idx = 1usize;
    for seg in &segments {
        if !seg.text.is_empty() {
            srt.push_str(&format!(
                "{idx}\n{} --> {}\n{}\n\n",
                srt_time(seg.start),
                srt_time(seg.end),
                seg.text
            ));
            idx += 1;
        }
    }
    if srt.is_empty() {
        return Err("ASR không nhận diện được lời nói nào".into());
    }
    let srt_path = dir.join("auto_subtitle.srt");
    tokio::fs::write(&srt_path, srt)
        .await
        .map_err(|e| format!("Không ghi được SRT: {e}"))?;
    Ok(srt_path)
}

/// Engine local: cut wav 16 kHz + whisper-cli; có mốc từ thì ghi kèm file
/// words cho bước karaoke của render.
async fn generate_srt_local(
    audio_path: &std::path::Path,
    dir: &std::path::Path,
    asr_opts: &AsrRenderOpts,
    cancel: &CancellationToken,
) -> Result<Vec<crate::cues::AsrSegment>, String> {
    let model = crate::asr::model_by_id(&asr_opts.model)
        .ok_or_else(|| format!("model ASR {} không có trong bảng (tiny/base/small/medium)", asr_opts.model))?;
    let model_path = crate::asr::ensure_model(model, cancel, &|_| {}).await?;
    let wav = dir.join("asr_input.wav");
    cut_to_wav16k(audio_path, 0.0, 172_800.0, &wav)
        .map_err(|e| format!("Không đọc được audio cho ASR: {e}"))?;
    let flags = crate::asr::detect_flags().await;
    let opts = crate::asr::LocalAsrOpts {
        model_path: &model_path,
        language: &asr_opts.language,
        threads: crate::asr::threads_from_env(),
        work_dir: dir.to_path_buf(),
        flags,
    };
    let run = crate::asr::transcribe_local(&wav, &dir.join("whisper_auto"), &opts, cancel, &|_| {}).await;
    let _ = tokio::fs::remove_file(&wav).await;
    let run = run?;
    if run.has_words {
        let words_path = dir.join("auto_subtitle_words.json");
        if let Ok(text) = serde_json::to_string(&run.segments) {
            let _ = tokio::fs::write(&words_path, text).await;
        }
    }
    Ok(run.segments)
}

/// Engine online (lựa chọn phụ): silencedetect chia đoạn có tiếng rồi gọi
/// `z-ai asr` từng đoạn — giữ y nguyên hành vi cũ của phụ đề tự động.
pub(crate) async fn asr_online_segments(
    audio_path: &std::path::Path,
    total_duration: f64,
    cancel: &CancellationToken,
    on_progress: &(dyn Fn(f64) + Send + Sync),
) -> Result<Vec<crate::cues::AsrSegment>, String> {
    let dir = audio_path
        .parent()
        .ok_or("Không xác định được thư mục job")?
        .to_path_buf();
    let segments = detect_speech_segments(audio_path, total_duration, cancel).await
        .map_err(|e| format!("silencedetect lỗi: {e}"))?;
    if segments.is_empty() {
        return Err("Audio không có đoạn tiếng nào (toàn im lặng hoặc nhạc thuần)".into());
    }
    tracing::info!(target: "radio_video_merger::jobs", segs = segments.len(), "ASR online: {} đoạn tiếng", segments.len());
    let total_groups = segments.len();
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut done = 0usize;
    while i < segments.len() {
        // Gom tối đa 3 đoạn liền nhau ≤ 25s thành 1 câu (giảm số lần gọi API).
        let mut group_end = segments[i].1;
        let mut count = 1;
        while count < 3
            && i + count < segments.len()
            && segments[i + count].1 - segments[i].0 <= 25.0
        {
            group_end = segments[i + count].1;
            count += 1;
        }
        let (start, end) = (segments[i].0, group_end);
        let wav = dir.join(format!("asr_seg_{i:03}.wav"));
        if cut_to_wav16k(audio_path, start, end, &wav).is_ok() {
            match asr_transcribe(&wav).await {
                Ok(text) => {
                    let text = text.trim();
                    if !text.is_empty() && text != "#" {
                        out.push(crate::cues::AsrSegment {
                            start,
                            end,
                            text: text.to_string(),
                            words: Vec::new(),
                        });
                    }
                }
                Err(e) => tracing::warn!(target: "radio_video_merger::jobs", seg = i, "ASR đoạn lỗi: {e}"),
            }
        }
        let _ = tokio::fs::remove_file(&wav).await;
        done += 1;
        on_progress(done as f64 / total_groups as f64 * 100.0);
        i += count;
    }
    if out.is_empty() {
        return Err("ASR không nhận diện được lời nói nào".into());
    }
    Ok(out)
}

/// Dò đoạn CÓ tiếng (cho phụ đề tự động) từ các khoảng im lặng mà runner chung
/// trả về: im ≥ 0.35s (-32dB) thì ngắt câu; đoạn cuối tới hết file tính luôn.
async fn detect_speech_segments(
    audio_path: &std::path::Path,
    total_duration: f64,
    cancel: &CancellationToken,
) -> Result<Vec<(f64, f64)>, String> {
    const FILTER: &str = "silencedetect=noise=-32dB:d=0.35";
    let silences = crate::split::detect_silences_with(audio_path, FILTER, cancel)
        .await
        .map_err(|e| format!("silencedetect lỗi: {e}"))?;
    let mut speech: Vec<(f64, f64)> = Vec::new();
    let mut cursor = 0.0f64;
    for (s, e) in silences {
        if s > cursor + 0.15 {
            speech.push((cursor, s));
        }
        cursor = cursor.max(e);
    }
    if cursor < total_duration - 0.1 {
        speech.push((cursor, total_duration));
    }
    // Lọc quá ngắn (< 0.5s thường là tiếng ồn) và đoạn lệch (end <= start).
    Ok(speech
        .into_iter()
        .filter(|(s, e)| e - s >= 0.5 && e > s)
        .collect())
}

/// Cắt [start, end] sang WAV 16kHz mono (định dạng ASR yêu cầu).
pub(crate) fn cut_to_wav16k(audio_path: &std::path::Path, start: f64, end: f64, out: &std::path::Path) -> Result<(), String> {
    let status = std::process::Command::new(crate::ffmpeg::ffmpeg_bin())
        .args(["-hide_banner", "-loglevel", "error", "-ss"])
        .arg(format!("{start:.3}"))
        .arg("-to")
        .arg(format!("{end:.3}"))
        .arg("-i")
        .arg(audio_path)
        .args(["-vn", "-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le", "-y"])
        .arg(out)
        .status()
        .map_err(|e| format!("không chạy được ffmpeg: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("ffmpeg cắt đoạn lỗi".into())
    }
}

/// Gọi `z-ai asr --file <wav>` (CLI của sandbox SDK), đọc text từ JSON ra.
async fn asr_transcribe(wav: &std::path::Path) -> Result<String, String> {
    // Timeout 120s/đoạn: z-ai bị kẹt (mạng, service) không được treo cả job.
    let out = tokio::time::timeout(
        std::time::Duration::from_secs(120),
        tokio::process::Command::new("z-ai")
            .args(["asr", "--file"])
            .arg(wav)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| "z-ai asr vượt 120 giây (timeout)".to_string())?
    .map_err(|e| format!("không chạy được z-ai: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "z-ai asr lỗi: {}",
            String::from_utf8_lossy(&out.stderr).chars().take(300).collect::<String>()
        ));
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    // CLI in "✅ File saved to: …" rồi JSON có thể nằm ở output file hoặc stdout.
    let json_str = extract_json_object(&stdout)
        .ok_or_else(|| "không parse được JSON ASR".to_string())?;
    let v: serde_json::Value =
        serde_json::from_str(json_str).map_err(|e| format!("JSON ASR lỗi: {e}"))?;
    Ok(v
        .get("text")
        .and_then(|t| t.as_str())
        .unwrap_or_default()
        .to_string())
}

/// Tìm object JSON "{…}" bằng brace-matching (bỏ qua chuỗi trong ngoặc
/// kép) — lấy object ĐẦU TIÊN hợp lệ chứ không phải '{' đầu…'}' cuối.
fn extract_json_object(s: &str) -> Option<&str> {
    let b = s.as_bytes();
    let start = s.find('{')?;
    let mut depth = 0i32;
    let mut in_str = false;
    let mut esc = false;
    for (i, &c) in b.iter().enumerate().skip(start) {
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
                    return Some(&s[start..=i]);
                }
            }
            _ => {}
        }
    }
    None
}

/// 12.345s → "00:00:12,345"
pub(crate) fn srt_time(sec: f64) -> String {
    let ms = (sec * 1000.0).round() as u64;
    format!("{:02}:{:02}:{:02},{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

/// Chỉ để unit test gọi hàm private extract_json_object.
#[cfg(test)]
pub fn extract_json_object_for_test(s: &str) -> Option<&str> {
    extract_json_object(s)
}
