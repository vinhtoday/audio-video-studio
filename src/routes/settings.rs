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

/// GET /api/render-stats — K3: tốc độ render đã đo từ các job trước
/// (byte output / giây audio, giây render / giây audio) — hộp ước tính
/// trước khi xuất dùng số này; `samples = 0` nghĩa là chưa đo.
pub(super) async fn get_render_stats() -> Json<serde_json::Value> {
    let s = crate::renderstats::RenderStats::load().unwrap_or_default();
    Json(json!({
        "bytes_per_sec": if s.ready() { s.bytes_per_sec } else { 0.0 },
        "sec_per_sec": if s.ready() { s.sec_per_sec } else { 0.0 },
        "samples": s.samples,
        "updated_at": s.updated_at,
    }))
}

/// POST /api/render-stats/probe — K3: phép đo nhanh 3 giây khi chưa có số đo
/// (job đầu tiên): render mẫu 3 s đúng thông số encode phổ biến rồi ghi tốc
/// độ vào render_stats.json. Thân rỗng; trả stats sau khi ghi.
pub(super) async fn post_render_stats_probe() -> AppResult<Json<serde_json::Value>> {
    let s = crate::renderstats::quick_probe()
        .await
        .map_err(AppError::internal)?;
    tracing::info!(target: "radio_video_merger::routes",
        "Đo nhanh 3s: {:.0} KB/s audio, render {:.2}× thời gian thực ({} mẫu)",
        s.bytes_per_sec / 1024.0, s.sec_per_sec, s.samples
    );
    Ok(Json(json!({
        "ok": true,
        "bytes_per_sec": s.bytes_per_sec,
        "sec_per_sec": s.sec_per_sec,
        "samples": s.samples,
        "probe_seconds": crate::renderstats::PROBE_SECONDS,
    })))
}

/// GET /api/fonts — family các font hệ thống cho dropdown (fc-list).
pub(super) async fn list_fonts() -> Json<serde_json::Value> {
    Json(json!({ "fonts": list_system_fonts() }))
}

/// GET /api/settings — A3: giới hạn kho hiện tại + mức sử dụng thực tế.
pub(super) async fn get_settings(State(state): State<AppState>) -> AppResult<Json<serde_json::Value>> {
    let s = state.settings.get().await;
    let usage = crate::storage::library_usage().await;
    // K3: đĩa trống tại thư mục kho — hộp ước tính trước khi xuất cần biết.
    let disk_free = crate::storage::disk_free_bytes(&crate::jobs::library_dir()).unwrap_or(0);
    Ok(Json(json!({
        "library_max_gb": s.max_gb,
        "library_max_files": s.max_files,
        "library_used_bytes": usage.total_bytes,
        "library_used_files": usage.total_files,
        "disk_free_bytes": disk_free,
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
    // K3: bảo vệ cả job huỷ/lỗi còn tiếp tục được (còn input + phần đã xong).
    let protected = state.store.protected_job_ids().await;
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
    // K3: bảo vệ cả job huỷ/lỗi còn tiếp tục được (còn input + phần đã xong).
    let protected = state.store.protected_job_ids().await;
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

// ======================= K2: giới hạn nền tảng =======================

/// K2: kiểm tra thân `PUT /api/preset-limits` theo registry: mỗi khoá là một
/// preset có thật; `tier` (nếu có) là tier của chính preset đó; `custom_sec`
/// trong 0–86400. Hàm thuần để unit test đầy đủ.
pub(super) fn parse_preset_limits(
    registry: &crate::presets::Registry,
    body: &serde_json::Value,
) -> AppResult<crate::storage::PresetLimits> {
    let obj = body
        .as_object()
        .ok_or_else(|| AppError::bad_request("Body phải là object {preset_id: {tier?, custom_sec?}}."))?;
    let mut out = crate::storage::PresetLimits::new();
    for (id, v) in obj {
        let item = v.as_object().ok_or_else(|| {
            AppError::bad_request(format!("Giá trị của \"{id}\" phải là object {{tier?, custom_sec?}}."))
        })?;
        let tier = match item.get("tier") {
            None | Some(serde_json::Value::Null) => None,
            Some(serde_json::Value::String(t)) => {
                // Chuỗi rỗng / toàn khoảng trắng coi như bỏ (về mặc định).
                let t = t.trim();
                if t.is_empty() { None } else { Some(t.to_string()) }
            }
            Some(_) => {
                return Err(AppError::bad_request(format!("tier của \"{id}\" phải là chuỗi id tier.")))
            }
        };
        registry.check_limit_tier(id, tier.as_deref()).map_err(AppError::bad_request)?;
        let custom_sec = match item.get("custom_sec") {
            None | Some(serde_json::Value::Null) => None,
            Some(n) => {
                let n = n.as_i64().ok_or_else(|| {
                    AppError::bad_request(format!(
                        "custom_sec của \"{id}\" phải là số giây 0–{}.",
                        crate::storage::MAX_CUSTOM_LIMIT_SEC
                    ))
                })?;
                if !(0..=crate::storage::MAX_CUSTOM_LIMIT_SEC as i64).contains(&n) {
                    return Err(AppError::bad_request(format!(
                        "custom_sec của \"{id}\" phải từ 0 đến {} giây (0 = không giới hạn), nhận {n}.",
                        crate::storage::MAX_CUSTOM_LIMIT_SEC
                    )));
                }
                Some(n as u64)
            }
        };
        // Object rỗng (hoặc toàn null) = về mặc định → không lưu khoá đó.
        if tier.is_some() || custom_sec.is_some() {
            out.insert(id.clone(), crate::storage::PresetLimitChoice { tier, custom_sec });
        }
    }
    Ok(out)
}

/// GET /api/preset-limits — K2: lựa chọn giới hạn (tier / số phút tuỳ chỉnh)
/// của từng nền tảng đã lưu trong settings.json. Trả THẲNG object
/// `{preset_id: {tier?, custom_sec?}}` (giống thân PUT) — preset vắng mặt là
/// đang dùng mặc định.
pub(super) async fn get_preset_limits(
    State(state): State<AppState>,
) -> AppResult<Json<serde_json::Value>> {
    let limits = state.settings.get_limits().await;
    let v = serde_json::to_value(limits).map_err(|e| AppError::bad_request(e.to_string()))?;
    Ok(Json(v))
}

/// PUT /api/preset-limits — K2: THAY toàn bộ lựa chọn giới hạn; preset có
/// object rỗng (hoặc vắng mặt) → về mặc định của preset.
pub(super) async fn put_preset_limits(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> AppResult<Json<serde_json::Value>> {
    let limits = parse_preset_limits(&state.registry, &body)?;
    state
        .settings
        .set_limits(limits.clone())
        .await
        .map_err(AppError::bad_request)?;
    Ok(Json(json!({ "ok": true, "limits": limits })))
}

#[cfg(test)]
mod k2_tests {
    use super::*;

    #[test]
    fn k2_duyet_body_gioi_han() {
        let reg = crate::presets::Registry::load(None);
        let v = |s: &str| serde_json::from_str::<serde_json::Value>(s).unwrap();
        let ok = parse_preset_limits(
            &reg,
            &v(r#"{"tiktok_9x16": {"tier": "60m", "custom_sec": 30}, "threads_4x5": {"custom_sec": 0}}"#),
        )
        .unwrap();
        assert_eq!(ok["tiktok_9x16"].tier.as_deref(), Some("60m"));
        assert_eq!(ok["tiktok_9x16"].custom_sec, Some(30));
        assert_eq!(ok["threads_4x5"].custom_sec, Some(0));
        // Object rỗng → về mặc định (không nằm trong bản lưu).
        assert!(parse_preset_limits(&reg, &v(r#"{"tiktok_9x16": {}}"#)).unwrap().is_empty());
        assert!(
            parse_preset_limits(&reg, &v(r#"{"tiktok_9x16": {"tier": "  ", "custom_sec": null}}"#))
                .unwrap()
                .is_empty()
        );
        // Lỗi 400: preset lạ, tier lạ, custom_sec ngoài khoảng / sai kiểu.
        assert!(parse_preset_limits(&reg, &v(r#"{"khong_co": {"custom_sec": 5}}"#)).is_err());
        assert!(parse_preset_limits(&reg, &v(r#"{"tiktok_9x16": {"tier": "10p"}}"#)).is_err());
        assert!(parse_preset_limits(&reg, &v(r#"{"tiktok_9x16": {"custom_sec": -1}}"#)).is_err());
        assert!(parse_preset_limits(&reg, &v(r#"{"tiktok_9x16": {"custom_sec": 86401}}"#)).is_err());
        assert!(parse_preset_limits(&reg, &v(r#"{"tiktok_9x16": {"custom_sec": "30"}}"#)).is_err());
        assert!(parse_preset_limits(&reg, &v(r#"[1]"#)).is_err());
        assert!(parse_preset_limits(&reg, &v(r#"{"tiktok_9x16": 5}"#)).is_err());
        // Bắt biên: 86400 vẫn hợp lệ.
        let bien = parse_preset_limits(&reg, &v(r#"{"x_16x9": {"custom_sec": 86400}}"#)).unwrap();
        assert_eq!(bien["x_16x9"].custom_sec, Some(86400));
    }
}
