//! API `/api/library`: liệt kê, tải (kể cả khoảng byte) và xoá video trong kho.


use axum::extract::{Path, State};
use axum::http::{HeaderMap, header};
use axum::response::{Response};

use axum::{Json};
use serde_json::json;

use crate::error::{AppError, AppResult};

use super::{AppState, sanitize_filename, serve_video_range, urldecode, urlencode};

// ---------------------------------------------------------------------------
// Kho lưu trữ (library) — ./library/<job_id>/<preset>__<file>.mp4
// ---------------------------------------------------------------------------

/// GET /api/library — liệt kê mọi output đã lưu trong kho (mới nhất trước).
pub(super) async fn list_library(State(_state): State<AppState>) -> AppResult<Json<serde_json::Value>> {
    let mut items: Vec<serde_json::Value> = Vec::new();
    let lib = crate::jobs::library_dir();
    // Đọc thư mục KHÔNG chặn runtime (tokio::fs, chạy trên blocking pool).
    let mut job_dirs: Vec<_> = match tokio::fs::read_dir(&lib).await {
        Ok(mut rd) => {
            let mut v = Vec::new();
            while let Ok(Some(e)) = rd.next_entry().await {
                if e.path().is_dir() {
                    v.push(e);
                }
            }
            v
        }
        Err(_) => Vec::new(), // chưa có kho → rỗng
    };
    // Mới nhất trước theo mtime thư mục.
    job_dirs.sort_by_key(|e| {
        std::cmp::Reverse(
            std::fs::metadata(e.path()).ok().and_then(|m| m.modified().ok()),
        )
    });
    for jd in job_dirs {
        let job_id = jd.file_name().to_string_lossy().into_owned();
        let mut files = Vec::new();
        if let Ok(mut rd) = tokio::fs::read_dir(jd.path()).await {
            while let Ok(Some(e)) = rd.next_entry().await {
                if e.path().is_file() {
                    files.push(e);
                }
            }
        } else {
            continue;
        }
        files.sort_by_key(|e| e.file_name().to_string_lossy().into_owned());
        for f in files {
            let name = f.file_name().to_string_lossy().into_owned();
            // Tên file: <preset_id>__<filename gốc>.
            let (preset_id, display) = name
                .split_once("__")
                .unwrap_or((name.as_str(), name.as_str()));
            let display = display.to_string();
            // std::fs::metadata (path) — sync nhưng nhẹ, gọi 1 lần/file.
            let meta = std::fs::metadata(f.path()).ok();
            let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let modified = meta
                .as_ref()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            items.push(json!({
                "job_id": job_id,
                "preset_id": preset_id,
                "file": name,
                // A2: tên hiển thị cho UI (phần sau "__").
                "display_name": display,
                "size": size,
                "modified": modified,
                "url_stream": format!("/api/library/{job_id}/{preset_id}/stream?file={}", urlencode(&name)),
                "url_download": format!("/api/library/{job_id}/{preset_id}/download?file={}", urlencode(&name)),
            }));
        }
    }
    Ok(Json(json!({ "items": items, "total": items.len() })))
}

/// GET /api/library/:job/:preset/stream?file=<tên file trong dir job>
pub(super) async fn library_stream(
    Path((job, preset)): Path<(String, String)>,
    axum::extract::RawQuery(q): axum::extract::RawQuery,
    req_headers: HeaderMap,
) -> AppResult<Response> {
    serve_library(job, preset, q, true, req_headers).await
}

/// GET /api/library/:job/:preset/download?file=…
pub(super) async fn library_download(
    Path((job, preset)): Path<(String, String)>,
    axum::extract::RawQuery(q): axum::extract::RawQuery,
    req_headers: HeaderMap,
) -> AppResult<Response> {
    serve_library(job, preset, q, false, req_headers).await
}

async fn serve_library(
    job: String,
    preset: String,
    q: Option<String>,
    inline: bool,
    req_headers: HeaderMap,
) -> AppResult<Response> {
    // Mọi thư mục kho đều đặt theo UUID của job → ép đúng UUID. Chặn cả
    // ".." (sanitize_filename của routes giữ nguyên dấu chấm — không thể
    // dùng làm path segment: `library/..` trỏ ra ngoài kho).
    let job = job
        .parse::<uuid::Uuid>()
        .map_err(|_| AppError::bad_request("job_id không hợp lệ."))?
        .to_string();
    let (job, preset) = (sanitize_filename(&job), sanitize_filename(&preset));
    let file_param = q
        .as_deref()
        .and_then(|s| s.strip_prefix("file="))
        .map(urldecode)
        .unwrap_or_default();
    let file_name = crate::naming::safe_lookup_name(&file_param)
        .ok_or_else(|| AppError::bad_request("Tên file không hợp lệ."))?;
    let path = crate::jobs::library_dir()
        .join(&job)
        .join(&file_name);
    if !path.exists() {
        return Err(AppError::not_found("File không còn trong kho."));
    }
    // Tên hiển thị: phần sau "__" nếu có.
    let display = file_name
        .split_once("__")
        .map(|(_, f)| f.to_string())
        .unwrap_or_else(|| file_name.clone());
    let _ = preset;
    let range = req_headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    serve_video_range(&path, &display, !inline, range).await
}

/// DELETE /api/library/:job/:preset?file=… — xoá 1 file khỏi kho.
pub(super) async fn library_delete(
    Path((job, preset)): Path<(String, String)>,
    axum::extract::RawQuery(q): axum::extract::RawQuery,
) -> AppResult<Json<serde_json::Value>> {
    // Như serve_library: thư mục kho = UUID của job, ép đúng định dạng.
    let job = job
        .parse::<uuid::Uuid>()
        .map_err(|_| AppError::bad_request("job_id không hợp lệ."))?
        .to_string();
    let job = sanitize_filename(&job);
    let _ = preset;
    let file_param = q
        .as_deref()
        .and_then(|s| s.strip_prefix("file="))
        .map(urldecode)
        .unwrap_or_default();
    // A2: như serve_library — chặn traversal, giữ Unicode.
    let file_name = crate::naming::safe_lookup_name(&file_param)
        .ok_or_else(|| AppError::bad_request("Tên file không hợp lệ."))?;
    let path = crate::jobs::library_dir().join(&job).join(&file_name);
    if !path.exists() {
        return Err(AppError::not_found("File không còn trong kho."));
    }
    tokio::fs::remove_file(&path)
        .await
        .map_err(|e| AppError::internal(format!("Không xoá được: {e}")))?;
    // Thư mục job rỗng → xoá luôn cho gọn.
    if let Some(dir) = path.parent() {
        // Windows: file vừa xoá có thể còn "delete pending" (handle của
        // Defender/indexer giữ) nên mục lục chưa trống NGAY — đã quan sát
        // trên CI Windows còn hiện lâu hơn 0,4 s. Chỉ thử lại khi mọi mục
        // còn lại đúng là file vừa xoá (pending, tối đa ~10 s); còn có mục
        // khác → thư mục thật còn file → dừng ngay (không chậm request).
        // Đọc xong (kết thúc lệnh gán) mới remove_dir để handle ReadDir
        // được thả trước khi xoá.
        let file_vua_xoa = path.file_name().map(std::ffi::OsString::from);
        for _ in 0..100 {
            let con_lai: Vec<std::ffi::OsString> = match tokio::fs::read_dir(dir).await {
                Ok(mut rd) => {
                    let mut v = Vec::new();
                    while let Some(e) = rd.next_entry().await.ok().flatten() {
                        v.push(e.file_name());
                    }
                    v
                }
                Err(_) => Vec::new(),
            };
            if con_lai.is_empty() {
                if tokio::fs::remove_dir(dir).await.is_ok() || !dir.exists() {
                    break;
                }
            } else {
                // Chỉ dừng khi còn file THẬT khác: trên Windows mục
                // "delete pending" có thể hiện tên khác thường (kể cả dạng
                // 8.3) nhưng mở sẽ lỗi; file thật thì metadata OK.
                let con_file_that = con_lai.iter().any(|n| {
                    file_vua_xoa.as_ref() != Some(n) && std::fs::metadata(dir.join(n)).is_ok()
                });
                if con_file_that {
                    break; // còn file khác thật → thư mục không rỗng
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    }
    Ok(Json(json!({ "deleted": true })))
}
