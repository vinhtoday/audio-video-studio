//! F3: `POST /api/asr` — job nhận dạng giọng nói RIÊNG (tiến độ qua
//! `GET /api/jobs/{id}` và SSE như mọi job, huỷ được), trả `{cues[], srt, ass}`
//! trong trạng thái job khi xong. Engine local whisper.cpp là mặc định,
//! engine online (`z-ai`) vẫn chọn được.

use crate::routes::AsrJobInput;

use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::cues::{
    build_word_cues, karaoke_ass, srt_from_cues, word_cues_to_plain, CueOpts, KaraokeOpts,
};
use crate::jobs::{self, cut_to_wav16k, job_dir_abs, JobStatus, JobStore};
use crate::subtitle::{render_ass, AssStyle};

/// Tuỳ chọn job ASR (field `options` của multipart).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "snake_case")]
pub struct AsrJobOptions {
    /// "local" (whisper.cpp — mặc định) hoặc "online" (dịch vụ z.ai).
    pub engine: String,
    /// tiny | base | small | medium (chỉ dùng cho engine local).
    pub model: String,
    /// "vi" (mặc định), "auto" (tự phát hiện) hoặc mã ngôn ngữ whisper.
    pub language: String,
    /// Xuất ASS karaoke theo từ (`\kf`) khi có mốc từ.
    pub karaoke: bool,
    /// Màu phần đã đọc / chưa đọc của karaoke ("#rrggbb").
    pub karaoke_read_color: String,
    pub karaoke_unread_color: String,
    /// Trần ký tự mỗi dòng phụ đề.
    pub max_chars_per_line: usize,
    /// Số dòng tối đa mỗi cue.
    pub max_lines: usize,
    /// Cắt gọn audio theo file (giống `audio_trim` của job xuất).
    pub audio_trim: Vec<crate::jobs::AudioTrim>,
}

impl Default for AsrJobOptions {
    fn default() -> Self {
        Self {
            engine: "local".into(),
            model: crate::asr::DEFAULT_MODEL_ID.into(),
            language: crate::asr::DEFAULT_LANGUAGE.into(),
            karaoke: false,
            karaoke_read_color: "#ffd500".into(),
            karaoke_unread_color: "#ffffff".into(),
            max_chars_per_line: 42,
            max_lines: 2,
            audio_trim: Vec::new(),
        }
    }
}

impl AsrJobOptions {
    /// Kiểm tra + chuẩn hoá; trả lỗi tiếng Việt cho 400.
    pub(crate) fn validate(&self) -> Result<(), String> {
        if !matches!(self.engine.as_str(), "local" | "online") {
            return Err(format!(
                "engine phải là \"local\" hoặc \"online\" (gặp \"{}\")",
                self.engine
            ));
        }
        if self.engine == "local" && crate::asr::model_by_id(&self.model).is_none() {
            return Err(format!(
                "model không hợp lệ ({}): chọn tiny | base | small | medium",
                self.model
            ));
        }
        if self.language.trim().is_empty() {
            return Err("language không được để trống (\"auto\" để tự phát hiện).".into());
        }
        for c in [&self.karaoke_read_color, &self.karaoke_unread_color] {
            let ok = c.starts_with('#')
                && c.len() == 7
                && c[1..].chars().all(|h| h.is_ascii_hexdigit());
            if !ok {
                return Err(format!("Màu karaoke \"{c}\" phải dạng #rrggbb (ví dụ #ffd500)."));
            }
        }
        self.cue_opts()?.validate()?;
        for t in &self.audio_trim {
            if !(0.0..1e9).contains(&t.start) || t.end <= t.start {
                return Err(format!(
                    "audio_trim của file {}: cần 0 ≤ start < end (gặp {} → {}).",
                    t.index, t.start, t.end
                ));
            }
        }
        Ok(())
    }

    fn cue_opts(&self) -> Result<CueOpts, String> {
        Ok(CueOpts {
            max_chars_per_line: self.max_chars_per_line,
            max_lines: self.max_lines,
            min_dur: 1.0,
            max_dur: 6.0,
            max_repeats: 3,
        })
    }
}

pub use crate::routes::create_asr_job;

// ---------------------------------------------------------------------------
// Runner (nền, qua hàng đợi như job xuất)
// ---------------------------------------------------------------------------

pub(crate) async fn run_asr_job(store: JobStore, job_id: Uuid, input: AsrJobInput) {
    let token = CancellationToken::new();
    store.update(&job_id, |j| j.cancel = Some(token.clone())).await;
    let dir = job_dir_abs(&job_id);

    let progress = |p: f64| {
        let store = store.clone();
        let id = job_id;
        tokio::spawn(async move {
            store
                .update(&id, |j| {
                    j.progress = p;
                    for c in j.children.iter_mut() {
                        if c.status != JobStatus::Done {
                            c.progress = p;
                        }
                    }
                })
                .await;
        });
    };

    let result = run_asr(&dir, &input, &token, &|p| progress(p)).await;
    match result {
        Ok(outcome) => {
            let asr_json = json!({
                "engine": input.options.engine,
                "engine_label": if input.options.engine == "local" { "Chạy trên máy bạn" } else { "Dùng dịch vụ online" },
                "model": if input.options.engine == "local" { json!(input.options.model) } else { serde_json::Value::Null },
                "language": input.options.language,
                "karaoke": outcome.karaoke_used,
                "has_words": outcome.has_words,
                "warnings": outcome.warnings,
                "cues": outcome.cues_json,
                "srt": outcome.srt,
                "ass": outcome.ass,
            });
            store
                .update(&job_id, |j| {
                    j.asr = Some(std::sync::Arc::new(asr_json.clone()));
                    for c in j.children.iter_mut() {
                        c.status = JobStatus::Done;
                        c.progress = 100.0;
                        c.filename = Some(if c.key == "asr_srt" { "phu_de.srt".into() } else { "phu_de.ass".into() });
                    }
                    j.status = JobStatus::Done;
                    j.progress = 100.0;
                    j.done_count = j.total_count;
                    j.finalizing = false;
                    j.notes = outcome.warnings.clone();
                })
                .await;
        }
        Err(msg) => {
            jobs::fail(&store, &job_id, &msg).await;
        }
    }
}

struct AsrOutcome {
    karaoke_used: bool,
    has_words: bool,
    warnings: Vec<String>,
    cues_json: Vec<serde_json::Value>,
    srt: String,
    ass: String,
}

async fn run_asr(
    dir: &std::path::Path,
    input: &AsrJobInput,
    token: &CancellationToken,
    progress: &(dyn Fn(f64) + Send + Sync),
) -> Result<AsrOutcome, String> {
    let options = &input.options;
    let cue_opts = options.cue_opts()?;

    // 1. Chuẩn bị audio 16 kHz mono theo TRỤC THỜI GIAN ĐẦU RA (sau trim).
    //    Nhiều file → nhận dạng TỪNG file rồi cộng dồn mốc (transcribe_timeline).
    let pieces = stage_wav16k(dir, input, token, &|p| progress(p * 0.1)).await?;
    progress(10.0);

    // 2. Nhận dạng theo engine.
    let (segments, has_words) = match options.engine.as_str() {
        "local" => {
            let model = crate::asr::model_by_id(&options.model)
                .ok_or_else(|| format!("model {} không có trong bảng", options.model))?;
            // Chưa cài whisper-cli → báo ngay kèm hướng dẫn, KHÔNG tải model
            // (tải xong cũng không chạy được — tránh download 465 MiB vô ích).
            if crate::asr::whisper_cli_path().is_none() {
                return Err(format!(
                    "whisper-cli chưa cài — không chạy được ASR local.\n{}",
                    crate::asr::whisper_install_guide()
                ));
            }
            // Đĩa đủ chỗ cho model trước khi tải.
            if let Ok(free) = crate::storage::disk_free_bytes(std::path::Path::new(".")) {
                if free < model.bytes.saturating_add(200 * 1024 * 1024) {
                    return Err(format!(
                        "Đĩa còn trống không đủ để tải model {} (~{} MiB).",
                        model.id,
                        model.bytes / (1024 * 1024)
                    ));
                }
            }
            progress(10.0);
            let model_path =
                crate::asr::ensure_model(model, token, &|p| progress(10.0 + p * 0.45)).await?;
            progress(55.0);
            let flags = crate::asr::detect_flags().await;
            let opts = crate::asr::LocalAsrOpts {
                model_path: &model_path,
                language: &options.language,
                threads: crate::asr::threads_from_env(),
                work_dir: dir.to_path_buf(),
                flags,
            };
            let segs = crate::asr::transcribe_timeline(&pieces, &opts, token, &|p| {
                progress(55.0 + p * 0.42)
            })
            .await?;
            let has_words = flags.json_full && segs.iter().any(|s| !s.words.is_empty());
            (segs, has_words)
        }
        _ => {
            // Online (lựa chọn phụ): ghép các đoạn thành một file rồi dùng
            // chiến lược silencedetect + z-ai của pipeline xuất.
            let merged = dir.join("asr_merged.wav");
            concat_wav16k(&pieces, &merged).await?;
            let dur: f64 = pieces
                .iter()
                .map(|p| crate::asr::wav16k_duration(p).unwrap_or(0.0))
                .sum();
            let segs =
                jobs::asr_online_segments(&merged, dur, token, &|p| progress(10.0 + p * 0.87))
                    .await?;
            let _ = tokio::fs::remove_file(&merged).await;
            (segs, false)
        }
    };
    progress(97.0);
    if segments.is_empty() {
        return Err("Không nhận diện được lời nói nào trong audio.".into());
    }

    // 3. Hậu xử lý: cue + karaoke + ghi file.
    let (word_cues, mut warnings) = build_word_cues(&segments, &cue_opts);
    if word_cues.is_empty() {
        return Err("Không dựng được cue phụ đề nào từ kết quả nhận dạng.".into());
    }
    let plain = word_cues_to_plain(&word_cues);
    let srt = srt_from_cues(&plain);
    let (ass, karaoke_used) = if options.karaoke && has_words {
        let karaoke = KaraokeOpts {
            read_color: options.karaoke_read_color.clone(),
            unread_color: options.karaoke_unread_color.clone(),
        };
        (karaoke_ass(&word_cues, &karaoke, &default_style()), true)
    } else {
        if options.karaoke {
            warnings.push(
                "Karaoke cần mốc từng từ (engine local + model whisper có hỗ trợ) — đã xuất phụ đề thường."
                    .into(),
            );
        }
        (render_ass(&plain, &default_style()), false)
    };
    tokio::fs::write(dir.join("phu_de.srt"), &srt)
        .await
        .map_err(|e| format!("Không ghi được phu_de.srt: {e}"))?;
    tokio::fs::write(dir.join("phu_de.ass"), &ass)
        .await
        .map_err(|e| format!("Không ghi được phu_de.ass: {e}"))?;
    let cues_json = plain
        .iter()
        .map(|c| json!({ "start": c.start, "end": c.end, "text": c.text }))
        .collect();
    Ok(AsrOutcome { karaoke_used, has_words, warnings, cues_json, srt, ass })
}

/// Kiểu phụ đề mặc định cho file .ass nhận dạng (tải về mở bằng trình phát).
fn default_style() -> AssStyle {
    AssStyle {
        fontname: "Arial".into(),
        fontsize: 54,
        primary: "&H00FFFFFF".into(),
        secondary: "&H00FFFFFF".into(),
        outline_color: "&H00000000".into(),
        bold: true,
        alignment: 2,
        margin_l: 96,
        margin_r: 96,
        margin_v: 64,
        kind: crate::subtitle::SubtitleStyleKind::Classic,
        play_res_x: 1920,
        play_res_y: 1080,
    }
}

/// Từng file → các đoạn wav 16 kHz mono SAU TRIM, theo đúng thứ tự trục thời
/// gian đầu ra (file i, rồi các khoảng cắt của file i theo thứ tự khai báo).
async fn stage_wav16k(
    dir: &std::path::Path,
    input: &AsrJobInput,
    token: &CancellationToken,
    progress: &(dyn Fn(f64) + Send + Sync),
) -> Result<Vec<std::path::PathBuf>, String> {
    let total: usize = input
        .audio_paths
        .iter()
        .enumerate()
        .map(|(i, _)| input.options.audio_trim.iter().filter(|t| t.index == i).count().max(1))
        .sum();
    let mut pieces = Vec::with_capacity(total);
    let mut done = 0usize;
    for (i, audio) in input.audio_paths.iter().enumerate() {
        let trims: Vec<&crate::jobs::AudioTrim> =
            input.options.audio_trim.iter().filter(|t| t.index == i).collect();
        if trims.is_empty() {
            let p = dir.join(format!("asr_piece_{done:03}.wav"));
            cut_to_wav16k(audio, 0.0, 172_800.0, &p)
                .map_err(|e| format!("Không đọc được file audio thứ {}: {e}", i + 1))?;
            pieces.push(p);
            done += 1;
            progress(done as f64 / total as f64 * 100.0);
            continue;
        }
        for t in trims {
            if token.is_cancelled() {
                return Err("Đã huỷ nhận dạng.".into());
            }
            let p = dir.join(format!("asr_piece_{done:03}.wav"));
            cut_to_wav16k(audio, t.start, t.end, &p)
                .map_err(|e| format!("Không cắt được file audio thứ {}: {e}", i + 1))?;
            pieces.push(p);
            done += 1;
            progress(done as f64 / total as f64 * 100.0);
        }
    }
    Ok(pieces)
}

/// Nối các đoạn wav 16 kHz thành một file (engine online nhận dạng một file).
async fn concat_wav16k(
    pieces: &[std::path::PathBuf],
    out: &std::path::Path,
) -> Result<(), String> {
    if pieces.len() == 1 {
        std::fs::copy(&pieces[0], out).map_err(|e| format!("không chép được audio: {e}"))?;
        return Ok(());
    }
    let list = out.with_extension("txt");
    let body: String = pieces
        .iter()
        .map(|p| format!("file '{}'\n", p.to_string_lossy().replace('\'', "'\\''")))
        .collect();
    std::fs::write(&list, body).map_err(|e| format!("không ghi danh sách concat: {e}"))?;
    let status = tokio::process::Command::new(crate::ffmpeg::ffmpeg_bin())
        .args(["-hide_banner", "-loglevel", "error", "-f", "concat", "-safe", "0", "-i"])
        .arg(&list)
        .args(["-c", "copy", "-y"])
        .arg(out)
        .status()
        .await
        .map_err(|e| format!("không chạy được ffmpeg: {e}"))?;
    let _ = std::fs::remove_file(&list);
    if status.success() {
        Ok(())
    } else {
        Err("ffmpeg ghép audio lỗi".into())
    }
}