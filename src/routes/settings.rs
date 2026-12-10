//! API cài đặt: danh sách preset, font (kể cả font hệ thống), đọc/ghi
//! settings và dọn kho.


use axum::extract::{State};

use axum::{Json};
use serde_json::json;

use crate::error::{AppError, AppResult};

use super::AppState;

/// GET /api/presets — danh sách preset cho UI (kèm cảnh báo max_duration).
pub(super) async fn list_presets(
    State(state): State<AppState>,
) -> AppResult<Json<serde_json::Value>> {
    let presets = state.registry.list();
    Ok(Json(json!({ "presets": presets })))
}

/// GET /api/fonts — family các font hệ thống cho dropdown (fc-list).
pub(super) async fn list_fonts() -> Json<serde_json::Value> {
    Json(json!({ "fonts": list_system_fonts() }))
}

/// GET /api/settings — A3: giới hạn kho hiện tại + mức sử dụng thực tế.
pub(super) async fn get_settings(State(state): State<AppState>) -> AppResult<Json<serde_json::Value>> {
    let s = state.settings.get().await;
    let usage = crate::storage::library_usage().await;
    Ok(Json(json!({
        "library_max_gb": s.max_gb,
        "library_max_files": s.max_files,
        "library_used_bytes": usage.total_bytes,
        "library_used_files": usage.total_files,
    })))
}

/// PUT /api/settings — cập nhật giới hạn kho (body JSON 2 field, validate).
pub(super) async fn put_settings(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> AppResult<Json<serde_json::Value>> {
    let max_gb = body
        .get("library_max_gb")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| AppError::bad_request("Thiếu library_max_gb (số nguyên, 1–500)."))?;
    let max_files = body
        .get("library_max_files")
        .and_then(|v| v.as_u64())
        .ok_or_else(|| AppError::bad_request("Thiếu library_max_files (số nguyên, 10–5000)."))?
        as usize;
    crate::storage::validate_settings(max_gb, max_files).map_err(AppError::bad_request)?;
    let s = crate::storage::LibrarySettings { max_gb, max_files };
    state.settings.set(s).await.map_err(AppError::bad_request)?;
    // Giới hạn mới chặt hơn → dọn kho về dưới ngưỡng mới ngay (không đợi job
    // tiếp theo); job đang chạy được bảo vệ.
    let protected = state.store.active_job_ids().await;
    let res = crate::storage::enforce_library_limits(s, protected).await;
    tracing::info!(target: "radio_video_merger::routes", 
        "Cập nhật giới hạn kho: {max_gb} GB / {max_files} file (dọn {} file)",
        res.deleted
    );
    Ok(Json(json!({ "ok": true, "library_max_gb": max_gb, "library_max_files": max_files })))
}

/// POST /api/library/cleanup — A3: nút "Dọn ngay": xoá file cũ nhất cho đến
/// khi kho còn 70% giới hạn. Trả về số file xoá + byte giải phóng.
pub(super) async fn cleanup_library(State(state): State<AppState>) -> AppResult<Json<serde_json::Value>> {
    let s = state.settings.get().await;
    let protected = state.store.active_job_ids().await;
    let res = crate::storage::cleanup_library_to_ratio(s, 0.7, protected).await;
    Ok(Json(json!({
        "deleted": res.deleted,
        "freed_bytes": res.freed_bytes,
        "kept_bytes": res.kept_bytes,
        "kept_files": res.kept_files,
        "warnings": res.warnings,
    })))
}

/// Liệt kê family font hệ thống — ủy quyền cho module fontconfig
/// (fc-list + fallback Windows, quy tắc Q2c).
fn list_system_fonts() -> Vec<String> {
    crate::fontconfig::list_system_fonts()
}
