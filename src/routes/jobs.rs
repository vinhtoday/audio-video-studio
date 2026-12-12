//! API job: tạo job, tải output (kể cả khoảng byte), huỷ/xoá/thử lại và
//! hàng đợi.


use std::path::PathBuf;

use axum::body::Body;
use axum::extract::{Multipart, Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};

use axum::{Json};
use serde_json::json;

use tokio_util::io::ReaderStream;
use uuid::Uuid;

use crate::error::{AppError, AppResult};
use crate::control;
use crate::jobs::{JobOptions, JobRequest, Uploads, job_dir_abs, run_job};

use super::{AppState, MAX_AUDIO_FILES, enqueue_export, read_multipart};

/// POST /api/jobs — multipart: `videos` (n lần), `audio` (n lần), `options` (JSON).
/// Stream file xuống đĩa theo từng chunk, không load cả file vào RAM.
/// Sau khi nhận file, mọi bước (kiểm tra, lập kế hoạch, xếp hàng) đi qua
/// [`enqueue_export`] — chung với API dự án: hai đường vào, một pipeline.
pub(super) async fn create_job(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> AppResult<Json<serde_json::Value>> {
    let job_id = Uuid::new_v4();
    let job_dir = job_dir_abs(&job_id);
    tokio::fs::create_dir_all(&job_dir)
        .await
        .map_err(|e| AppError::internal(format!("Không tạo được thư mục job: {e}")))?;

    let mut req = JobRequest::default();
    let mut options: Option<JobOptions> = None;
    // C3: /api/jobs không dùng field start_sec/preset (chỉ bản xem thử gửi).
    // F2: field text `callback_url` cũng đi qua đây.
    let mut extra_fields: Vec<(String, String)> = Vec::new();
    let result = read_multipart(
        &mut multipart,
        &job_dir,
        &mut req.video_paths,
        &mut req.video_names,
        &mut req.audio_paths,
        &mut req.audio_names,
        &mut options,
        &mut req.uploads,
        &mut extra_fields,
    )
    .await;

    // Thứ tự báo lỗi giữ y như trước: lỗi nhận file → thiếu audio → quá
    // nhiều audio → thiếu options → (trong check_request) thiếu video…
    let options = match result {
        Err(e) => {
            cleanup_dir(&job_dir).await;
            return Err(e);
        }
        Ok(()) => {
            if req.audio_paths.is_empty() {
                cleanup_dir(&job_dir).await;
                return Err(AppError::bad_request("Thiếu file audio (cần ít nhất 1)."));
            }
            if req.audio_paths.len() > MAX_AUDIO_FILES {
                cleanup_dir(&job_dir).await;
                return Err(AppError::bad_request("Tối đa 16 file audio."));
            }
            match options.take() {
                Some(o) => o,
                None => {
                    cleanup_dir(&job_dir).await;
                    return Err(AppError::bad_request("Thiếu options JSON (presets, fit_mode, ...)"));
                }
            }
        }
    };
    req.options = options;
    // F2: `callback_url` (tuỳ chọn) — kiểm tra TRƯỚC khi xếp hàng để một URL
    // sai không để lại job mồ côi.
    let callback = match extra_fields.iter().find(|(k, _)| k == "callback_url") {
        Some((_, raw)) if !raw.trim().is_empty() => match control::parse_callback_url(raw) {
            Ok(url) => Some(url),
            Err(why) => {
                cleanup_dir(&job_dir).await;
                return Err(AppError::bad_request(format!("callback_url không hợp lệ: {why}")));
            }
        },
        _ => None,
    };
    let resp = match enqueue_export(&state, job_id, &req).await {
        Ok(resp) => resp,
        Err(e) => {
            // Chưa job nào được xếp hàng → dọn luôn file đã upload, không để
            // lại thư mục job mồ côi trong workspace.
            cleanup_dir(&job_dir).await;
            return Err(e);
        }
    };
    if let Some(url) = callback {
        let job_ids: Vec<Uuid> = resp["job_ids"]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str().and_then(|s| s.parse::<Uuid>().ok())).collect())
            .unwrap_or_default();
        control::spawn_callback(state.store.clone(), url, job_id, job_ids);
    }
    Ok(resp)
}

/// GET /api/jobs/:id — `{status, progress, children[], ...}`.
pub(super) async fn get_job(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    let uuid = parse_uuid(&id)?;
    match state.store.get_status(&uuid).await {
        Some(resp) => Ok(Json(
            serde_json::to_value(&resp).unwrap_or_else(|_| json!({ "status": "error" })),
        )),
        None => Err(AppError::not_found("Không tìm thấy job.")),
    }
}

/// GET /api/jobs/:id/download — zip (nếu có) hoặc file duy nhất.
pub(super) async fn download_job(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Response> {
    let uuid = parse_uuid(&id)?;

    // Ưu tiên zip khi có nhiều output. Tên tải về: "Tên sản phẩm".zip nếu
    // người dùng đặt tên (A2), không thì giữ tên cũ.
    if let Some(zip_path) = state.store.get_zip(&uuid).await {
        let zip_name = state
            .store
            .get_output_zip_name(&uuid)
            .await
            .unwrap_or_else(|| "radio_outputs.zip".to_string());
        return serve_file(&zip_path, &zip_name, "application/zip").await;
    }

    // Fallback: file output đầu tiên (nếu chỉ 1 preset).
    let status = state
        .store
        .get_status(&uuid)
        .await
        .ok_or_else(|| AppError::not_found("Job chưa hoàn tất hoặc không tồn tại."))?;
    let Some(child) = status.children.iter().find(|c| c.filename.is_some()) else {
        return Err(AppError::not_found("Job chưa có file output nào."));
    };
    // find() ở trên đã lọc c.filename.is_some() nên luôn lấy được tên file;
    // clone() không panic được nhưng vẫn xử lý None đề phòng bất biến bị phá.
    let Some(filename) = child.filename.clone() else {
        return Err(AppError::not_found("Job chưa có file output nào."));
    };
    // Workspace truoc, library sau (job cu da don workspace).
    let mut path = job_dir_abs(&uuid).join(&filename);
    if !tokio::fs::try_exists(&path).await.unwrap_or(false) {
        path = crate::jobs::library_dir()
            .join(uuid.to_string())
            .join(format!("{}__{filename}", child.preset_id));
    }
    serve_file(&path, &filename, mime_for(&path)).await
}

/// GET /api/jobs/:id/download/:key — file mp4 của 1 job con (`key` = preset_id,
/// hoặc `<preset>.phan<N>` khi preset được chia phần — B2).
pub(super) async fn download_child(
    State(state): State<AppState>,
    Path((id, preset)): Path<(String, String)>,
) -> AppResult<Response> {
    let uuid = parse_uuid(&id)?;
    let path = state
        .store
        .get_child_output(&uuid, &preset)
        .await
        .ok_or_else(|| AppError::not_found("Không tìm thấy output của preset này."))?;
    // A2: tên tải về dùng tên hiển thị người dùng đặt (child.filename), KHÔNG
    // dùng tên vật lý trong kho `<preset_id>__<tên>` khi rơi về fallback.
    let display = state
        .store
        .get_child_display_name(&uuid, &preset)
        .await
        .unwrap_or_else(|| {
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        });
    serve_file(&path, &display, mime_for(&path)).await
}

/// A1: mime theo đuôi file output — mp3 → audio/mpeg, phụ đề → dạng chữ,
/// còn lại mp4.
fn mime_for(path: &std::path::Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()) {
        Some(ext) if ext == "mp3" => "audio/mpeg",
        // F3: file phụ đề nhận dạng tải về.
        Some(ext) if ext == "srt" => "application/x-subrip",
        Some(ext) if ext == "ass" => "text/x-ssa; charset=utf-8",
        _ => "video/mp4",
    }
}

async fn serve_file(path: &std::path::Path, filename: &str, mime: &str) -> AppResult<Response> {
    let file = tokio::fs::File::open(path)
        .await
        .map_err(|e| AppError::internal(format!("Không mở được file output: {e}")))?;
    let stream = ReaderStream::new(file);
    let body = Body::from_stream(stream);

    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        // A1: MP3 tải về với đúng mime (audio/mpeg) thay vì video/mp4.
        header::HeaderValue::from_str(mime).map_err(|_| AppError::internal("mime không hợp lệ"))?,
    );
    // A2: filename ASCII fallback + filename* UTF-8 percent-encode → trình
    // duyệt hiện đúng tên tiếng Việt khi tải về.
    headers.insert(
        header::CONTENT_DISPOSITION,
        header::HeaderValue::from_str(&crate::naming::content_disposition(true, filename))
            .map_err(|_| AppError::internal("Tên file không hợp lệ"))?,
    );

    Ok((headers, body).into_response())
}

// ---------------------------------------------------------------------------
// Stream inline (player trong app) — hỗ trợ HTTP Range để seek được.
// ---------------------------------------------------------------------------

/// GET /api/jobs/:id/stream/:key (key = preset_id hoặc `<preset>.phan<N>` khi chia phần — B2) — stream output của 1 preset (inline).
pub(super) async fn stream_child(
    State(state): State<AppState>,
    Path((id, preset)): Path<(String, String)>,
    req_headers: HeaderMap,
) -> AppResult<Response> {
    let uuid = parse_uuid(&id)?;
    let path = state
        .store
        .get_child_output(&uuid, &preset)
        .await
        .ok_or_else(|| AppError::not_found("Không tìm thấy output của preset này."))?;
    let filename = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let range = req_headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    serve_video_range(&path, &filename, false, range).await
}

/// Serve file video hỗ trợ Range (206 Partial Content) — dùng cho cả stream
/// inline (player) lẫn download attachment.
pub(super) async fn serve_video_range(
    path: &std::path::Path,
    filename: &str,
    download: bool,
    range: Option<String>,
) -> AppResult<Response> {
    use tokio::io::{AsyncReadExt, AsyncSeekExt, SeekFrom};

    let metadata = tokio::fs::metadata(path)
        .await
        .map_err(|e| AppError::internal(format!("Không đọc được file: {e}")))?;
    let total = metadata.len();
    if total == 0 {
        return Err(AppError::internal("File rỗng."));
    }

    let mut file = tokio::fs::File::open(path)
        .await
        .map_err(|e| AppError::internal(format!("Không mở được file: {e}")))?;

    let mut headers = HeaderMap::new();
    // A1: file trong kho có thể là MP3 (preset Tách âm thanh) — mime theo đuôi.
    headers.insert(header::CONTENT_TYPE, {
        let mime = mime_for(path);
        header::HeaderValue::from_static(mime)
    });
    headers.insert(header::ACCEPT_RANGES, header::HeaderValue::from_static("bytes"));
    // A2: kèm filename* UTF-8 để tên tải về giữ dấu tiếng Việt.
    headers.insert(
        header::CONTENT_DISPOSITION,
        header::HeaderValue::from_str(&crate::naming::content_disposition(download, filename))
            .map_err(|_| AppError::internal("Tên file lỗi"))?,
    );

    // Range hợp lệ → 206 + đúng đoạn; không có/không hợp lệ → cả file (200).
    let (start, end, partial) = match range.as_deref().and_then(|h| parse_range(h, total)) {
        Some((s, e)) => {
            headers.insert(
                header::CONTENT_RANGE,
                header::HeaderValue::from_str(&format!("bytes {s}-{e}/{total}"))
                    .map_err(|_| AppError::internal("Header lỗi"))?,
            );
            (s, e, true)
        }
        None => (0, total - 1, false),
    };

    file.seek(SeekFrom::Start(start))
        .await
        .map_err(|e| AppError::internal(format!("Seek lỗi: {e}")))?;

    // STREAM THẬT: ReaderStream + take đúng số byte — file to bao nhiêu cũng
    // không phình RAM, client nhận đủ 100% bytes (không còn cắt cụt).
    let stream = tokio_util::io::ReaderStream::with_capacity(
        file.take(end - start + 1),
        256 * 1024,
    );
    let body = axum::body::Body::from_stream(stream);

    headers.insert(
        header::CONTENT_LENGTH,
        header::HeaderValue::from_str(&(end - start + 1).to_string())
            .map_err(|_| AppError::internal("Header lỗi"))?,
    );

    if partial {
        return Ok((StatusCode::PARTIAL_CONTENT, headers, body).into_response());
    }
    Ok((StatusCode::OK, headers, body).into_response())
}

/// `bytes=0-499` / `bytes=-500` / `bytes=500-` → (start, end). Không hỗ trợ multi-range.
pub(super) fn parse_range(h: &str, total: u64) -> Option<(u64, u64)> {
    let rest = h.trim().strip_prefix("bytes=")?;
    let (s, e) = rest.split_once('-')?;
    // Hai dạng: "bytes=-N" (N byte cuối) và "bytes=S-E" / "bytes=S-".
    let (start, end) = if s.is_empty() {
        let n: u64 = e.parse().ok()?;
        if n == 0 {
            return None; // bytes=-0 không hợp lệ
        }
        (total.checked_sub(n)?, total - 1)
    } else {
        let start: u64 = s.parse().ok()?;
        let end = if e.is_empty() {
            total - 1
        } else {
            e.parse::<u64>().ok()?.min(total - 1)
        };
        (start, end)
    };
    if start > end {
        return None;
    }
    Some((start, end))
}

/// POST /api/jobs/:id/cancel — kill ffmpeg đang chạy + đánh dấu cancelled.
pub(super) async fn cancel_job(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    let uuid = parse_uuid(&id)?;
    if state.store.cancel(&uuid).await {
        // A3: huỷ xong → xoá ngay thư mục input/trung gian của job (không
        // đợi tắt app) — fail() đã dọn cho job lỗi, đây là nhánh huỷ.
        // K3: job CHIA PHẦN giữ lại dir — "Tiếp tục các phần chưa xong" cần
        // input + parts.json; dir được dọn khi xoá job hoặc khởi động sau
        // (job mồ côi).
        if !state.store.has_split_parts(&uuid).await {
            let dir = job_dir_abs(&uuid);
            if let Err(e) = tokio::fs::remove_dir_all(&dir).await {
                if e.kind() != std::io::ErrorKind::NotFound {
                    tracing::warn!(target: "radio_video_merger::routes", job = %uuid, "Không dọn được job dir sau huỷ: {e}");
                }
            }
        }
        Ok(Json(json!({ "cancelled": true })))
    } else {
        Ok(Json(json!({
            "cancelled": false,
            "note": "Job không còn đang chạy (đã xong, lỗi hoặc bị huỷ trước đó)."
        })))
    }
}

/// DELETE /api/jobs/:id — kill ffmpeg (nếu còn) + xoá thư mục tạm.
pub(super) async fn delete_job(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    let uuid = parse_uuid(&id)?;
    let dir = state
        .store
        .remove(&uuid)
        .await
        .ok_or_else(|| AppError::not_found("Không tìm thấy job."))?;
    cleanup_dir(&dir).await;
    Ok(Json(json!({ "deleted": true })))
}

// ===========================================================================
// C4: hàng đợi + chế độ ghép + thử lại
// ===========================================================================

/// GET /api/queue — mọi job (mới nhất trước): đang chạy / đang chờ (kèm vị
/// trí trong hàng đợi) / xong / lỗi / đã huỷ. `max_jobs` = số job chạy cùng
/// lúc (RVM_MAX_JOBS, mặc định 1, tối đa 4).
pub(super) async fn list_queue(State(state): State<AppState>) -> Json<serde_json::Value> {
    let jobs = state.store.queue_snapshot().await;
    Json(json!({ "jobs": jobs, "max_jobs": state.store.max_jobs() }))
}

/// POST /api/queue/cancel-all — huỷ mọi job đang chờ + đang chạy.
pub(super) async fn cancel_all_jobs(State(state): State<AppState>) -> AppResult<Json<serde_json::Value>> {
    let ids = state.store.active_job_ids().await;
    let mut cancelled = 0usize;
    for id in ids {
        let Ok(uuid) = id.parse::<Uuid>() else { continue };
        if state.store.cancel(&uuid).await {
            // Giống route huỷ 1 job: dọn dir input/trung gian — trừ job chia
            // phần (còn parts.json + input để "Tiếp tục các phần chưa xong").
            if !state.store.has_split_parts(&uuid).await {
                let dir = job_dir_abs(&uuid);
                if let Err(e) = tokio::fs::remove_dir_all(&dir).await {
                    if e.kind() != std::io::ErrorKind::NotFound {
                        tracing::warn!(target: "radio_video_merger::routes", job = %uuid, "Không dọn được job dir sau huỷ tất cả: {e}");
                    }
                }
            }
            cancelled += 1;
        }
    }
    Ok(Json(json!({ "cancelled": cancelled })))
}

/// POST /api/jobs/{id}/retry — chạy lại job lỗi bằng đúng input đã upload
/// (input còn nguyên trong job dir; `fail()` không dọn dir khi job có retry).
pub(super) async fn retry_job(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    let uuid = parse_uuid(&id)?;
    let Some(payload) = state.store.reset_for_retry(&uuid).await else {
        return Err(AppError::not_found(
            "Không thử lại được: chỉ job đang lỗi và còn giữ input mới thử lại được.",
        ));
    };
    let store = state.store.clone();
    let registry = state.registry.clone();
    tokio::spawn(async move {
        if let Some(_permit) = store.acquire_job_slot(&uuid).await {
            run_job(
                store.clone(),
                registry,
                uuid,
                payload.options.clone(),
                payload.uploads.clone(),
                payload.video_paths.clone(),
                payload.audio_paths.clone(),
            )
            .await;
        }
    });
    Ok(Json(json!({ "job_id": uuid.to_string() })))
}

/// POST /api/jobs/{id}/resume — K3: tiếp tục các phần CHƯA XONG của job bị
/// huỷ/lỗi (input còn nguyên trong job dir như "Thử lại"). Phần đã xong và
/// còn hợp lệ (ffprobe đọc được, có stream, thời lượng > 0) được BỎ QUA —
/// file trong kho hardlink về workspace để vào zip; input đã đổi so với
/// lần chạy trước → từ chối rõ ràng theo đề bài.
pub(super) async fn resume_job(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    let uuid = parse_uuid(&id)?;
    let manifest = crate::jobs::PartsManifest::load(&uuid).ok_or_else(|| {
        AppError::not_found(
            "Không tiếp tục được: job không có parts.json (không phải job chia phần, đã hoàn tất sạch hoặc workspace đã dọn).",
        )
    })?;
    let payload = state.store.peek_retry(&uuid).await.ok_or_else(|| {
        AppError::not_found("Không tiếp tục được: chỉ job bị huỷ/lỗi và còn giữ input mới tiếp tục được.")
    })?;
    // Vân tay input phải KHÔNG đổi so với lần chạy trước.
    let mut fp_files: Vec<std::path::PathBuf> = payload.video_paths.clone();
    fp_files.extend(payload.audio_paths.iter().cloned());
    let fp = crate::jobs::PartsManifest::fingerprint(
        &serde_json::to_string(&payload.options).unwrap_or_default(),
        &fp_files,
    );
    if fp != manifest.input_fingerprint {
        return Err(AppError::bad_request(
            "Input đã đổi so với lần chạy trước (video / audio / tuỳ chọn) — không tiếp tục được. Hãy tạo job mới.",
        ));
    }

    // Phần đã xong: ffprobe kiểm file trong kho; hợp lệ → bỏ qua render.
    let mut skip: Vec<String> = Vec::new();
    let mut outs: Vec<(String, std::path::PathBuf)> = Vec::new();
    let ws_dir = crate::jobs::job_dir_abs(&uuid);
    for (key, filename) in manifest.done_keys() {
        let lib = manifest.library_file(&uuid, &key, &filename);
        if !tokio::fs::try_exists(&lib).await.unwrap_or(false) {
            continue;
        }
        match crate::ffmpeg::probe(&lib).await {
            Ok(info) if info.duration > 0.0 => {}
            _ => continue, // file hỏng / thiếu stream → render lại phần này
        }
        // Kéo video + file đi kèm (cùng stem) về workspace bằng hardlink
        // (cùng filesystem → không tốn đĩa; lỗi thì copy) để vào zip.
        let link = |from: std::path::PathBuf, to: std::path::PathBuf| async move {
            // Phần dở dang từ lần chạy trước có thể còn nằm ở đích với đúng
            // tên file → phải xoá trước, không được giữ lại (zip sẽ chứa
            // file hỏng nhưng vẫn được đánh dấu "đã xong").
            let _ = tokio::fs::remove_file(&to).await;
            if tokio::fs::hard_link(&from, &to).await.is_ok() {
                return Ok(());
            }
            match tokio::fs::copy(&from, &to).await {
                Ok(_) => Ok(()),
                Err(e) => Err(e),
            }
        };
        if link(lib, ws_dir.join(&filename)).await.is_err() {
            continue;
        }
        if let Some(stem) = std::path::Path::new(&filename)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
        {
            let preset = key.split_once(".phan").map(|(b, _)| b).unwrap_or(key.as_str());
            for ext in ["jpg", "txt", "credits.txt"] {
                let side = format!("{stem}.{ext}");
                let from = crate::jobs::library_dir()
                    .join(uuid.to_string())
                    .join(format!("{preset}__{side}"));
                if tokio::fs::try_exists(&from).await.unwrap_or(false) {
                    let _ = link(from, ws_dir.join(&side)).await;
                }
            }
        }
        skip.push(key.clone());
        outs.push((key, ws_dir.join(&filename)));
    }
    let skipped = skip.len();
    if state
        .store
        .reset_for_resume(&uuid, std::sync::Arc::new(skip), outs)
        .await
        .is_none()
    {
        return Err(AppError::bad_request(
            "Không đưa lại job vào hàng đợi được — job không còn ở trạng thái huỷ/lỗi.",
        ));
    }
    let store = state.store.clone();
    let registry = state.registry.clone();
    tokio::spawn(async move {
        if let Some(_permit) = store.acquire_job_slot(&uuid).await {
            run_job(
                store.clone(),
                registry,
                uuid,
                payload.options.clone(),
                payload.uploads.clone(),
                payload.video_paths.clone(),
                payload.audio_paths.clone(),
            )
            .await;
        }
    });
    Ok(Json(json!({ "job_id": uuid.to_string(), "skipped_done": skipped })))
}

/// C4: nhân bản input của job đầu sang dir của job anh em bằng hard-link
/// (cùng filesystem → không tốn thêm dung lượng; không link được thì copy).
/// Trả về uploads đã trỏ vào dir mới. Thuần IO, không đụng logic job.
pub(super) async fn clone_inputs(
    from: &std::path::Path,
    to: &std::path::Path,
    uploads: &Uploads,
) -> Result<Uploads, std::io::Error> {
    tokio::fs::create_dir_all(to).await?;
    let mut entries = tokio::fs::read_dir(from).await?;
    while let Some(e) = entries.next_entry().await? {
        let p = e.path();
        if !p.is_file() {
            continue;
        }
        let dst = to.join(e.file_name());
        if tokio::fs::try_exists(&dst).await.unwrap_or(false) {
            continue;
        }
        if tokio::fs::hard_link(&p, &dst).await.is_err() {
            tokio::fs::copy(&p, &dst).await?;
        }
    }
    let remap = |p: &std::path::Path| -> PathBuf {
        match p.parent() {
            Some(par) if par == from => to.join(p.file_name().unwrap_or_default()),
            _ => p.to_path_buf(),
        }
    };
    let mut ups = uploads.clone();
    ups.subtitle = ups.subtitle.as_deref().map(remap);
    ups.logo = ups.logo.as_deref().map(remap);
    ups.bgm = ups.bgm.as_deref().map(remap);
    ups.fonts = ups.fonts.iter().map(|(k, p)| (k.clone(), remap(p))).collect();
    Ok(ups)
}

pub(crate) async fn cleanup_dir(dir: &std::path::Path) {
    if let Err(e) = tokio::fs::remove_dir_all(dir).await {
        // Thư mục đã bị dọn từ trước → không có gì để làm, không cảnh báo.
        if e.kind() != std::io::ErrorKind::NotFound {
            tracing::warn!(target: "radio_video_merger::routes", "Không xoá được thư mục {dir:?}: {e}");
        }
    }
}

fn parse_uuid(id: &str) -> AppResult<Uuid> {
    id.parse::<Uuid>()
        .map_err(|_| AppError::bad_request("job_id không hợp lệ."))
}

/// Làm sạch tên file upload để làm tên file trên đĩa: chỉ giữ chữ/số/dấu gạch.
pub(super) fn sanitize_filename(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '_' })
        .collect();
    // Giới hạn 64 ký tự (giữ đuôi mở rộng nếu có).
    if clean.len() > 64 {
        let ext = clean.rfind('.').filter(|i| *i > 48);
        match ext {
            Some(i) => format!("{}{}", &clean[..40], &clean[i..]),
            None => clean[..64].to_string(),
        }
    } else {
        clean
    }
}
