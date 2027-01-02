//! API `/api/batches` — lô dự án trên web (K5): tạo từ nhiều slug, xem tiến độ
//! trực tiếp, huỷ cả lô, tiếp tục phần chưa xong (kể cả sau khi app khởi động
//! lại), xoá lô. Mỗi dự án đi đúng đường render của dự án đơn
//! (`render_stored`) nên kiểm tra đĩa, giới hạn kho và hàng đợi như thường.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::batch::{self, Batch, BatchProject, STATUS_CANCELLED, STATUS_ERROR, STATUS_INTERRUPTED, STATUS_QUEUED};
use crate::error::{AppError, AppResult};
use crate::project::projects_dir;

use super::{AppState, render_stored};

/// Body của `POST /api/batches`: danh sách slug + preset ghi đè (tuỳ chọn).
#[derive(Deserialize)]
pub(crate) struct CreateBatch {
    slugs: Vec<String>,
    #[serde(default)]
    presets: Option<Vec<String>>,
}

/// Id các job trong phản hồi của `enqueue_export` (`job_ids`, hoặc `job_id`).
fn job_ids_of(resp: &Value) -> Vec<String> {
    match resp.get("job_ids").and_then(Value::as_array) {
        Some(ids) if !ids.is_empty() => ids.iter().filter_map(|v| v.as_str().map(str::to_string)).collect(),
        _ => resp.get("job_id").and_then(Value::as_str).map(|s| vec![s.to_string()]).unwrap_or_default(),
    }
}

/// Xếp hàng lại một dự án của lô (tạo lô hay "Tiếp tục" đều dùng): lỗi của một
/// dự án chỉ được ghi vào dự án đó, không làm hỏng cả lô.
async fn enqueue_one(state: &AppState, batch_id: &str, slug: &str, presets: Option<&[String]>) {
    let (job_ids, status, error) = match render_stored(state, slug, presets).await {
        Ok(Json(resp)) => (job_ids_of(&resp), STATUS_QUEUED.to_string(), None),
        Err(e) => (Vec::new(), STATUS_ERROR.to_string(), Some(e.to_string())),
    };
    state
        .batches
        .update(batch_id, |b| {
            if let Some(p) = b.projects.iter_mut().find(|p| p.slug == slug) {
                p.job_ids = job_ids;
                p.status = status;
                p.error = error;
            }
        })
        .await;
    // Theo dõi tới khi mọi job dừng rồi ghi lại trạng thái (không phụ thuộc dashboard poll).
    tokio::spawn(batch::watch_project(state.clone(), batch_id.to_string(), slug.to_string()));
}

/// POST /api/batches — tạo lô từ các slug đã chọn. Mọi slug phải là dự án có
/// thật và còn đủ file để render (không → 400, chưa job nào được xếp). Lỗi
/// phát sinh khi xếp hàng (đĩa, giới hạn kho…) được ghi vào dự án tương ứng
/// với trạng thái `error` — những dự án khác vẫn chạy. Phản hồi = trạng thái
/// trực tiếp của lô (như GET).
pub(crate) async fn create_batch(
    State(state): State<AppState>,
    Json(req): Json<CreateBatch>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let slugs = batch::validate_slugs(&req.slugs)?;
    let presets = match &req.presets {
        None => None,
        Some(p) if p.is_empty() || p.iter().any(|s| s.trim().is_empty()) => {
            return Err(AppError::bad_request("`presets` cần ít nhất một ID (hoặc bỏ trường để dùng preset từng dự án)."));
        }
        Some(p) => {
            let mut ids = Vec::with_capacity(p.len());
            for id in p {
                let id = id.trim();
                if state.registry.resolve_with_limit(id, None, None, None).is_err() {
                    return Err(AppError::bad_request(format!("Preset \"{id}\" không có trên máy này.")));
                }
                ids.push(id.to_string());
            }
            Some(ids)
        }
    };
    // Kiểm tra đủ file TRƯỚC khi tạo lô: dự án không có / hỏng → 400 rõ ràng, không
    // tạo lô nửa vời (400 chứ không phải 404 vì tài nguyên bị tạo là lô).
    let root = projects_dir();
    for slug in &slugs {
        let stored = crate::project::read_stored(&root, slug)
            .map_err(|_| AppError::bad_request(format!("Dự án \"{slug}\" không có trong kho (thiếu project.json).")))?;
        let issues = stored.doc.validate(&root.join(slug));
        if !issues.is_ok() {
            return Err(AppError::bad_request(format!(
                "Dự án \"{}\" thiếu file, không xuất được:\n{}",
                stored.doc.name,
                issues.errors.join("\n")
            )));
        }
    }
    let batch = state
        .batches
        .insert(Batch {
            id: String::new(),
            created_at: String::new(),
            presets: presets.clone(),
            projects: slugs.iter().map(|s| BatchProject::new(s)).collect(),
        })
        .await;
    for slug in &slugs {
        enqueue_one(&state, &batch.id, slug, presets.as_deref()).await;
    }
    let view = state.batches.view(&batch.id, &state).await.ok_or_else(|| AppError::internal("Không tạo được lô."))?;
    Ok((StatusCode::CREATED, Json(view)))
}

/// GET /api/batches — danh sách lô (mới nhất trước) kèm tóm tắt.
pub(crate) async fn list_batches(State(state): State<AppState>) -> Json<Value> {
    Json(json!({ "batches": state.batches.summary(&state.store).await, "max_batches": batch::MAX_BATCHES }))
}

/// GET /api/batches/{id} — trạng thái trực tiếp của lô (dashboard poll).
pub(crate) async fn get_batch(State(state): State<AppState>, Path(id): Path<String>) -> AppResult<Json<Value>> {
    state
        .batches
        .view(&id, &state)
        .await
        .map(Json)
        .ok_or_else(|| AppError::not_found("Không tìm thấy lô."))
}

/// POST /api/batches/{id}/cancel — huỷ mọi job đang chạy / đang chờ của lô.
pub(crate) async fn cancel_batch(State(state): State<AppState>, Path(id): Path<String>) -> AppResult<Json<Value>> {
    let cancelled = state.batches.cancel(&id, &state.store).await?;
    let view = state.batches.view(&id, &state).await.ok_or_else(|| AppError::not_found("Không tìm thấy lô."))?;
    Ok(Json(json!({ "cancelled": cancelled, "batch": view })))
}

/// POST /api/batches/{id}/resume — xếp hàng lại mọi dự án CHƯA xong của lô
/// (bị gián đoạn vì app tắt, lỗi, hoặc đã huỷ) bằng đúng input đã lưu. Dự án
/// đã xong không bị đụng. Không có gì để tiếp tục → 400.
pub(crate) async fn resume_batch(State(state): State<AppState>, Path(id): Path<String>) -> AppResult<Json<Value>> {
    let batch = state.batches.get(&id).await.ok_or_else(|| AppError::not_found("Không tìm thấy lô."))?;
    // Một lượt nguyên vẹn TRONG KHOÁ: lấy các dự án chưa xong theo trạng thái đã lưu
    // (dashboard poll giữ nó khớp với job thật; watcher cũng ghi lại khi job dừng) rồi
    // đánh dấu ngay là "đã xếp lại" (xoá job cũ). Xếp hàng thật chậm (ffprobe + nhận file)
    // nên hai request Tiếp tục tới gần nhau — bấm đúp — request sau không còn thấy dự án
    // chưa xong → 400, không xếp trùng. Xếp hàng lỗi → trạng thái lỗi được ghi lại.
    let resumable = |status: &str| matches!(status, STATUS_INTERRUPTED | STATUS_ERROR | STATUS_CANCELLED);
    let pending: Vec<String> = state
        .batches
        .update(&id, |b| {
            let pending: Vec<String> = b.projects.iter().filter(|p| resumable(&p.status)).map(|p| p.slug.clone()).collect();
            for p in &mut b.projects {
                if pending.contains(&p.slug) {
                    p.status = STATUS_QUEUED.to_string();
                    p.error = None;
                    p.job_ids.clear();
                }
            }
            pending
        })
        .await
        .unwrap_or_default();
    if pending.is_empty() {
        return Err(AppError::bad_request("Không có dự án nào chưa xong để tiếp tục."));
    }
    for slug in &pending {
        enqueue_one(&state, &id, slug, batch.presets.as_deref()).await;
    }
    state.batches.view(&id, &state).await.map(Json).ok_or_else(|| AppError::not_found("Không tìm thấy lô."))
}

/// DELETE /api/batches/{id} — xoá lô khỏi danh sách (job/output đã có không bị
/// đụng). Lô còn job đang chạy / đang chờ → 409, huỷ trước.
pub(crate) async fn delete_batch(State(state): State<AppState>, Path(id): Path<String>) -> AppResult<Json<Value>> {
    let view = state.batches.view(&id, &state).await.ok_or_else(|| AppError::not_found("Không tìm thấy lô."))?;
    let live = view["projects"].as_array().is_some_and(|a| a.iter().any(|p| {
        matches!(p["status"].as_str(), Some(crate::batch::STATUS_QUEUED) | Some(crate::batch::STATUS_RUNNING))
    }));
    if live {
        return Err(AppError::conflict("Lô đang chạy — huỷ lô trước khi xoá."));
    }
    state.batches.remove(&id).await;
    Ok(Json(json!({ "deleted": true })))
}
