//! `POST /api/asr`: nhận multipart (audio + options), lưu file rồi xếp job
//! ASR vào hàng đợi (nguyên văn từ `asrjob.rs`).


use axum::extract::{Multipart, State};
use axum::http::StatusCode;
use axum::Json;

use serde_json::json;

use uuid::Uuid;

use crate::error::{AppError, AppResult};
use crate::jobs::{job_dir_abs, ChildJob, Job, JobStatus};

use crate::asrjob::{AsrJobOptions, run_asr_job};

use super::AppState;

/// Đầu vào đã staging cho runner.
pub(crate) struct AsrJobInput {
    pub(crate) options: AsrJobOptions,
    /// File audio đã lưu trong thư mục job (theo thứ tự upload).
    pub(crate) audio_paths: Vec<std::path::PathBuf>,
}

/// POST /api/asr — multipart: `audio` (1..16 file) + `options` (JSON).
/// Trả về job id; kết quả nằm trong `GET /api/jobs/{id}` (khoá `asr`) và tải
/// file qua `/api/jobs/{id}/download/asr_srt|asr_ass`.
pub async fn create_asr_job(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> AppResult<(StatusCode, Json<serde_json::Value>)> {
    let job_id = Uuid::new_v4();
    let job_dir = job_dir_abs(&job_id);
    tokio::fs::create_dir_all(&job_dir)
        .await
        .map_err(|e| AppError::internal(format!("Không tạo được thư mục job: {e}")))?;

    let mut audio_paths: Vec<std::path::PathBuf> = Vec::new();
    let mut options: Option<AsrJobOptions> = None;
    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(crate::bodylimit::multipart_error)?
    {
        match field.name().unwrap_or_default() {
            "audio" => {
                let path = job_dir.join(format!("input_audio_{:03}", audio_paths.len()));
                crate::routes::stream_to_file(&mut field, &path).await?;
                audio_paths.push(path);
            }
            "options" => {
                let text = crate::bodylimit::read_text_field(&mut field, "options").await?;
                options = Some(serde_json::from_str(&text).map_err(|e| {
                    AppError::bad_request(format!("options JSON không hợp lệ: {e}"))
                })?);
            }
            _ => {
                while field.chunk().await.map_err(crate::bodylimit::multipart_error)?.is_some() {}
            }
        }
    }
    let cleanup = || async { crate::routes::cleanup_dir(&job_dir).await };
    if audio_paths.is_empty() {
        cleanup().await;
        return Err(AppError::bad_request("Thiếu file audio (cần ít nhất 1)."));
    }
    if audio_paths.len() > crate::routes::MAX_AUDIO_FILES {
        cleanup().await;
        return Err(AppError::bad_request("Tối đa 16 file audio."));
    }
    let Some(mut options) = options else {
        cleanup().await;
        return Err(AppError::bad_request(
            "Thiếu options JSON (engine, model, language, karaoke…).",
        ));
    };
    options.language = options.language.trim().to_string();
    if let Err(msg) = options.validate() {
        cleanup().await;
        return Err(AppError::bad_request(msg));
    }
    for t in &options.audio_trim {
        if t.index >= audio_paths.len() {
            cleanup().await;
            return Err(AppError::bad_request(format!(
                "audio_trim trỏ file số {} nhưng chỉ có {} file audio.",
                t.index,
                audio_paths.len()
            )));
        }
    }

    let label = format!(
        "Nhận dạng phụ đề ({})",
        if options.engine == "local" { "whisper local" } else { "ASR online" }
    );
    let date = chrono::Local::now().format("%Y-%m-%d").to_string();
    let name_plan = crate::naming::OutputNamePlan::new(None, "phu_de", false, &date)
        .map_err(AppError::bad_request)?;
    let child = |key: &str, label: &str| ChildJob {
        key: key.into(),
        preset_id: "asr".into(),
        label: label.into(),
        status: JobStatus::Queued,
        progress: 0.0,
        error: None,
        filename: None,
        part: None,
    };
    let job = Job {
        id: job_id,
        status: JobStatus::Queued,
        progress: 0.0,
        error: None,
        zip: None,
        done_count: 0,
        total_count: 2,
        children: vec![child("asr_srt", "Phụ đề .srt"), child("asr_ass", "Phụ đề .ass")],
        cancel: None,
        name_plan,
        finalizing: false,
        notes: Vec::new(),
        encoder: Default::default(),
        preview: false,
        seq: 0,
        label: label.clone(),
        retry: None,
        resume_skip: None,
        resume_outputs: None,
        error_kind: crate::jobs::JobErrorKind::Render,
        asr: None,
    };
    state.store.insert(job).await;

    let store = state.store.clone();
    let input = AsrJobInput { options, audio_paths };
    tokio::spawn(async move {
        if let Some(_permit) = store.acquire_job_slot(&job_id).await {
            run_asr_job(store.clone(), job_id, input).await;
        }
    });
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({ "id": job_id.to_string(), "status": "queued", "progress": 0.0, "label": label })),
    ))
}
