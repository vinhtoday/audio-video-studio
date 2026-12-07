//! Định nghĩa routes và các handler HTTP (giai đoạn 2).

use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Multipart, Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde_json::json;
use tokio::io::AsyncWriteExt;
use tokio_util::io::ReaderStream;
use uuid::Uuid;

use crate::encoder::{self, ChosenEncoder, EncoderChoice};
use crate::error::{AppError, AppResult};
use crate::control;
use crate::jobs::{
    AudioOptions, ChildJob, Job, JobOptions, JobRequest, JobStatus, JobStore, Uploads, job_dir_abs, run_job,
};
use crate::presets::{Registry, RenderTarget};
use crate::preview;
use crate::storage::SettingsStore;
use crate::assets;

/// F-refactor: phục vụ tài nguyên tĩnh từ bảng nhúng trong binary — MIME
/// đúng bảng, `Cache-Control` + `ETag` theo hash nội dung (fnv1a-64), hỗ trợ
/// `If-None-Match` → 304. Không đụng đĩa lúc chạy (chép exe đi đâu cũng được).
async fn serve_static(Path(path): Path<String>, headers: HeaderMap) -> Response {
    let Some(asset) = assets::get(&path) else {
        return (StatusCode::NOT_FOUND, "Không có tài nguyên này.").into_response();
    };
    let etag = assets::etag(asset);
    let cache = [(header::CACHE_CONTROL, assets::CACHE_CONTROL), (header::ETAG, &etag)];
    if headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.split(',').any(|t| t.trim() == etag))
        .unwrap_or(false)
    {
        let mut b = Response::builder().status(StatusCode::NOT_MODIFIED);
        for (k, v) in &cache {
            if let Ok(hv) = header::HeaderValue::from_str(v) {
                b = b.header(k, hv);
            }
        }
        return b.body(Body::empty()).unwrap_or_else(|_| StatusCode::NOT_MODIFIED.into_response());
    }
    let mut b = Response::builder().status(StatusCode::OK).header(
        header::CONTENT_TYPE,
        header::HeaderValue::from_static(asset.mime),
    );
    for (k, v) in &cache {
        if let Ok(hv) = header::HeaderValue::from_str(v) {
            b = b.header(k, hv);
        }
    }
    b.body(Body::from(asset.body)).unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// Giới hạn upload: 4GB (tổng multipart).
pub(crate) const MAX_BODY_SIZE: usize = 4 * 1024 * 1024 * 1024;
/// Quy tắc số lượng file (F2: nêu ở `/api/capabilities` để ứng dụng gọi API
/// tự kiểm tra trước khi upload).
pub(crate) const MAX_AUDIO_FILES: usize = 16;
pub(crate) const MAX_PRESETS: usize = 8;
pub(crate) const MAX_CUTS_PER_PRESET: usize = 200;

/// C2: đuôi file nhạc nền được giữ nguyên tên (ffmpeg đọc theo nội dung nên
/// danh sách này chỉ để đặt tên file tạm cho dễ đọc).
const BGM_AUDIO_EXTS: [&str; 10] = ["mp3", "wav", "m4a", "aac", "ogg", "oga", "opus", "flac", "wma", "aiff"];

#[derive(Clone)]
pub struct AppState {
    pub store: JobStore,
    pub registry: Registry,
    /// A3: giới hạn lưu trữ kho video (settings.json + env override).
    pub settings: SettingsStore,
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(|| async { axum::response::Html(String::from_utf8_lossy(crate::assets::index_html()).into_owned()) }))
        // Tài nguyên tĩnh (css/js) — nhúng trong binary, không đọc đĩa.
        .route("/static/{*path}", get(serve_static))
        .route("/api/presets", get(list_presets))
        .route("/api/fonts", get(list_fonts))
        .route("/api/jobs", post(create_job))
        // C3: bộ mã hoá video dò thấy lúc khởi động + bản xem thử 10 giây
        // (tái dùng theo dõi/huỷ/xem của job: /api/jobs/{id}, /cancel, /stream).
        .route("/api/encoders", get(list_encoders))
        .route("/api/preview", post(create_preview))
        // C4: hàng đợi job + thử lại job lỗi.
        .route("/api/queue", get(list_queue))
        .route("/api/queue/cancel-all", post(cancel_all_jobs))
        .route("/api/jobs/{id}/retry", post(retry_job))
        .route("/api/jobs/{id}", get(get_job).delete(delete_job))
        .route("/api/jobs/{id}/download", get(download_job))
        .route("/api/jobs/{id}/download/{preset}", get(download_child))
        .route("/api/jobs/{id}/cancel", post(cancel_job))
        // Stream inline (hỗ trợ Range) — dùng cho player xem trước + thư viện.
        .route("/api/jobs/{id}/stream/{preset}", get(stream_child))
        // A2: xem trước tên file output theo "Tên sản phẩm" + danh sách preset
        // (C2: kèm mẫu đặt tên + số phần).
        .route(
            "/api/output-names",
            post(preview_output_names).layer(DefaultBodyLimit::max(crate::bodylimit::MAX_JSON_BODY_BYTES)),
        )
        // B4: dò im lặng đầu/cuối một file audio để gợi ý trim.
        .route("/api/audio-silence", post(audio_silence))
        // 0.8: xem trước điểm chia phần bằng đúng plan_splits + silencedetect
        // của job thật (UI vẽ điểm cắt trước khi xuất).
        .route("/api/split-preview", post(split_preview))
        // C2: template kênh — lưu/toàn bộ tuỳ chọn không phải file.
        .route("/api/templates", get(list_templates))
        .route("/api/templates/{slug}", get(get_template).put(put_template).delete(delete_template))
        .route("/api/templates/{slug}/logo", get(template_logo))
        .route("/api/templates/{slug}/font", get(template_font))
        // C2: các thẻ đặt tên hợp lệ (UI gợi ý).
        .route("/api/name-tokens", get(name_tokens))
        // A3: giới hạn lưu trữ kho video.
        .route(
            "/api/settings",
            get(get_settings)
                .put(put_settings)
                .layer(DefaultBodyLimit::max(crate::bodylimit::MAX_JSON_BODY_BYTES)),
        )
        .route("/api/library/cleanup", post(cleanup_library))
        // Kho lưu trữ output đã xuất.
        .route("/api/library", get(list_library))
        .route("/api/library/{job}/{preset}/stream", get(library_stream))
        .route("/api/library/{job}/{preset}/download", get(library_download))
        .route("/api/library/{job}/{preset}", delete(library_delete))
        // Dự án: lưu một lần xuất (file + tuỳ chọn) để mở lại hoặc render lại.
        .route(
            "/api/projects",
            get(crate::project::list_projects).post(crate::project::create_project),
        )
        .route(
            "/api/projects/{slug}",
            get(crate::project::get_project)
                .put(crate::project::update_project)
                .delete(crate::project::delete_project),
        )
        .route("/api/projects/{slug}/render", post(crate::project::render_project))
        .route("/api/projects/{slug}/media/{file}", get(crate::project::project_media))
        // F2: điều khiển engine từ ứng dụng khác — khám phá, SSE, tài liệu.
        .route("/api/health", get(control::health))
        .route("/api/version", get(control::version))
        .route("/api/capabilities", get(control::capabilities))
        .route("/api/openapi.json", get(control::openapi))
        .route("/api/jobs/{id}/events", get(control::job_events))
        // F3: nhận dạng giọng nói (ASR) — job riêng, tiến độ/huỷ như job xuất.
        .route("/api/asr", post(crate::asrjob::create_asr_job))
        // F2: 404 dưới /api/ trả JSON đúng dạng lỗi API.
        .fallback(control::not_found_api)
        .layer(DefaultBodyLimit::max(MAX_BODY_SIZE))
        // Trần phần đầu multipart (xem bodylimit.rs) — nằm trong guard để lỗi
        // 413 vẫn được thêm header CORS như mọi lỗi API khác.
        .layer(axum::middleware::from_fn(crate::bodylimit::preamble_limit))
        // F2: token + CORS (mặc định tắt — không đặt biến môi trường thì
        // middleware chỉ việc đổi lỗi framework dưới /api/ sang JSON).
        .layer(axum::middleware::from_fn_with_state(
            crate::access::AccessConfig::from_env(),
            crate::access::guard,
        ))
        .with_state(state)
}

/// GET /api/presets — danh sách preset cho UI (kèm cảnh báo max_duration).
async fn list_presets(
    State(state): State<AppState>,
) -> AppResult<Json<serde_json::Value>> {
    let presets = state.registry.list();
    Ok(Json(json!({ "presets": presets })))
}

/// GET /api/fonts — family các font hệ thống cho dropdown (fc-list).
async fn list_fonts() -> Json<serde_json::Value> {
    Json(json!({ "fonts": list_system_fonts() }))
}

/// GET /api/settings — A3: giới hạn kho hiện tại + mức sử dụng thực tế.
async fn get_settings(State(state): State<AppState>) -> AppResult<Json<serde_json::Value>> {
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
async fn put_settings(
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
    tracing::info!(
        "Cập nhật giới hạn kho: {max_gb} GB / {max_files} file (dọn {} file)",
        res.deleted
    );
    Ok(Json(json!({ "ok": true, "library_max_gb": max_gb, "library_max_files": max_files })))
}

/// POST /api/library/cleanup — A3: nút "Dọn ngay": xoá file cũ nhất cho đến
/// khi kho còn 70% giới hạn. Trả về số file xoá + byte giải phóng.
async fn cleanup_library(State(state): State<AppState>) -> AppResult<Json<serde_json::Value>> {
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

/// POST /api/output-names — A2/C2: xem trước tên file output sẽ nhận được.
/// Body: `{ output_name, strip, presets: [id…], pattern?, parts? }` — `pattern`
/// = mẫu `{ten}{preset}{ngay}{phan}` (C2), `parts` = số phần nếu chia phần.
/// Trả về `{ stem, fallback, pattern, files: [{preset_id, name, parts[]}], zip }`
/// — UI hiển thị trực tiếp, người dùng biết chính xác tên file cuối.
async fn preview_output_names(
    State(state): State<AppState>,
    Json(body): Json<serde_json::Value>,
) -> AppResult<Json<serde_json::Value>> {
    let name = body.get("output_name").and_then(|v| v.as_str()).unwrap_or("");
    let strip = body
        .get("strip")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    // Danh sách preset id (giới hạn 8 như tạo job thật).
    let presets: Vec<String> = body
        .get("presets")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|p| p.as_str().map(|s| s.to_string()))
                .take(8)
                .collect()
        })
        .unwrap_or_default();
    let pattern = body.get("pattern").and_then(|v| v.as_str());
    let parts = body.get("parts").and_then(|v| v.as_u64()).unwrap_or(0).min(500) as usize;

    let plan = crate::naming::OutputNamePlan::new(pattern, name, strip, &crate::naming::today_local_ymd())
        .map_err(AppError::bad_request)?;
    // Mẫu mặc định + tên rỗng → tên mặc định theo preset (fallback=true để UI
        // gợi ý "để trống = tên mặc định"); mẫu tuỳ chọn luôn có tên để hiện.
    let fallback = plan.stem.is_none() && plan.is_default();
    if fallback {
        let _ = state.registry; // registry không cần ở nhánh này
        return Ok(Json(json!({
            "stem": serde_json::Value::Null,
            "fallback": true,
            "pattern": plan.pattern,
            "files": [],
            "zip": serde_json::Value::Null,
        })));
    }
    let multi = presets.len() > 1;
    let files: Vec<serde_json::Value> = presets
        .iter()
        .map(|p| {
            // A1: preset tách audio → đuôi .mp3.
            let ext = if crate::presets::is_audio_only(p) { "mp3" } else { "mp4" };
            // Preset lạ/không resolve được vẫn hiện đúng quy tắc tên (UI đã có
            // id từ /api/presets).
            let render = |part: Option<usize>| -> String {
                match plan.render(p, multi, part) {
                    Some(stem) => format!("{stem}.{ext}"),
                    None => default_output_name(&state.registry, p, part),
                }
            };
            let first = render(if parts > 0 { Some(1) } else { None });
            let names: Vec<String> = if parts > 0 { (1..=parts).map(|n| render(Some(n))).collect() } else { Vec::new() };
            json!({
                "preset_id": p,
                "name": first,
                "parts": names,
            })
        })
        .collect();
    let zip = if multi || parts > 1 { Some(plan.zip_name()) } else { None };
    Ok(Json(json!({
        "stem": plan.stem,
        // C2: thân tên render từ mẫu (không preset/phần) cho UI gợi ý.
        "preview": plan.preview_stem(),
        "fallback": false,
        "pattern": plan.pattern,
        "files": files,
        "zip": zip,
    })))
}

/// C2: tên mặc định `radio_<preset>_<WxH>.mp4` khi kế hoạch đặt tên không ra
/// tên (fallback cho bản xem trước — render thật dùng đúng cùng quy tắc).
fn default_output_name(registry: &Registry, preset_id: &str, part: Option<usize>) -> String {
    let ext = if crate::presets::is_audio_only(preset_id) { "mp3" } else { "mp4" };
    let base = match registry.resolve_target(preset_id, None, None) {
        Ok(t) => match (t.width, t.height) {
            (Some(w), Some(h)) => format!("radio_{preset_id}_{w}x{h}.{ext}"),
            _ => format!("radio_{preset_id}.{ext}"),
        },
        Err(_) => format!("radio_{preset_id}.{ext}"),
    };
    match part {
        Some(n) => crate::naming::part_filename(&base, n),
        None => base,
    }
}

/// GET /api/name-tokens — C2: các thẻ hợp lệ của mẫu đặt tên.
async fn name_tokens() -> Json<serde_json::Value> {
    Json(json!({
        "tokens": crate::naming::NAME_TOKENS.iter().map(|(t, d)| json!({"token": t, "desc": d})).collect::<Vec<_>>(),
        "default": crate::naming::DEFAULT_NAME_PATTERN,
    }))
}

// ---------------------------------------------------------------------------
// C2: Template kênh
// ---------------------------------------------------------------------------

/// Thời điểm hiện tại dạng ISO-8601 (giây, có múi giờ địa phương).
fn now_iso() -> String {
    chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false)
}

/// GET /api/templates — `{ templates: [...], warnings: [...] }`. Thư mục/file
/// lạ hoặc template.json sai bị BỎ QUA và nêu trong `warnings` (không làm
/// chết request).
async fn list_templates(State(state): State<AppState>) -> AppResult<Json<serde_json::Value>> {
    let registry = state.registry.clone();
    let (templates, warnings) = tokio::task::spawn_blocking(move || crate::templates::list_all(&registry))
        .await
        .map_err(|e| AppError::internal(format!("Không liệt kê được template: {e}")))?;
    Ok(Json(json!({ "templates": templates, "warnings": warnings })))
}

/// Đọc một template trên đĩa: 404 nếu không có, 400 nếu slug/data sai.
async fn load_template(
    state: &AppState,
    slug: &str,
) -> AppResult<(PathBuf, crate::templates::TemplateFile)> {
    let dir = crate::templates::template_dir(slug).map_err(AppError::bad_request)?;
    let path = dir.join(crate::templates::TEMPLATE_JSON);
    let text = tokio::fs::read_to_string(&path)
        .await
        .map_err(|_| AppError::not_found(format!("Không tìm thấy template \"{slug}\".")))?;
    let registry = state.registry.clone();
    let s = slug.to_string();
    let file = tokio::task::spawn_blocking(move || crate::templates::TemplateFile::from_json(&text, &registry))
        .await
        .map_err(|e| AppError::internal(format!("Không đọc được template: {e}")))?
        .map_err(|e| AppError::bad_request(format!("Template \"{s}\" không hợp lệ, đã bỏ qua: {e}")))?;
    Ok((dir, file))
}

/// GET /api/templates/{slug} — chi tiết (kèm options).
async fn get_template(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> AppResult<Json<crate::templates::TemplateDetail>> {
    let (dir, file) = load_template(&state, &slug).await?;
    Ok(Json(file.detail(&slug, &dir)))
}

/// Những gì đọc được từ multipart PUT (file tạm nằm trong `tmp/`).
struct TemplateInput {
    payload: Option<crate::templates::TemplatePayload>,
    logo: Option<PathBuf>,
    /// (đường dẫn tạm, tên file gốc).
    font: Option<(PathBuf, String)>,
}

async fn read_template_multipart(
    multipart: &mut Multipart,
    tmp: &std::path::Path,
) -> AppResult<TemplateInput> {
    let mut input = TemplateInput { payload: None, logo: None, font: None };
    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(crate::bodylimit::multipart_error)?
    {
        match field.name().unwrap_or_default() {
            "template" | "payload" | "options" => {
                let text = crate::bodylimit::read_text_field(&mut field, "template").await?;
                let payload: crate::templates::TemplatePayload = serde_json::from_str(&text)
                    .map_err(|e| AppError::bad_request(format!("Dữ liệu template không hợp lệ: {e}")))?;
                input.payload = Some(payload);
            }
            "logo" => {
                if input.logo.is_some() {
                    return Err(AppError::bad_request("Chỉ được gửi 1 file logo."));
                }
                let orig = field
                    .file_name()
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "logo.png".to_string());
                let ext = orig
                    .rsplit('.')
                    .next()
                    .map(|e| e.to_ascii_lowercase())
                    .filter(|e| ["png", "jpg", "jpeg", "webp", "gif", "bmp"].contains(&e.as_str()))
                    .unwrap_or_else(|| "png".to_string());
                let path = tmp.join(format!("logo.{ext}"));
                stream_to_file(&mut field, &path).await?;
                input.logo = Some(path);
            }
            "font" => {
                if input.font.is_some() {
                    return Err(AppError::bad_request("Chỉ được gửi 1 file font."));
                }
                // id của font upload = tên file gốc (UI đối chiếu theo tên này).
                let orig = field
                    .file_name()
                    .map(|n| n.to_string())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| "font.ttf".to_string());
                let path = tmp.join(crate::templates::FONT_FILE);
                stream_to_file(&mut field, &path).await?;
                input.font = Some((path, orig));
            }
            other => {
                tracing::debug!("Bỏ qua field multipart lạ khi lưu template: {other}");
                while field
                    .chunk()
                    .await
                    .map_err(crate::bodylimit::multipart_error)?
                    .is_some()
                {}
            }
        }
    }
    Ok(input)
}

/// `created_at` của template hiện có (giữ nguyên khi cập nhật), hoặc now.
async fn existing_created_at(dir: &std::path::Path) -> String {
    let path = dir.join(crate::templates::TEMPLATE_JSON);
    match tokio::fs::read(&path).await {
        Ok(bytes) => serde_json::from_slice::<serde_json::Value>(&bytes)
            .ok()
            .and_then(|v| v.get("created_at").and_then(|c| c.as_str()).map(|s| s.to_string()))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(now_iso),
        Err(_) => now_iso(),
    }
}

/// PUT /api/templates/{slug} — tạo/sửa. Multipart: `template` = JSON
/// `{ "name", "options" }` (hoặc nguyên file đã xuất `{version, name, options}`),
/// `logo` = ảnh (tuỳ chọn), `font` = file font (tuỳ chọn). Logo/font không
/// gửi lại thì giữ bản đã lưu. Lỗi dữ liệu → 400 với lý do; không ghi gì
/// xuống thư mục template cho đến khi mọi kiểm tra qua.
async fn put_template(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    mut multipart: Multipart,
) -> AppResult<Json<crate::templates::TemplateDetail>> {
    let tmp = crate::datadir::data_dir().join("tmp").join(format!("template_{}", Uuid::new_v4()));
    tokio::fs::create_dir_all(&tmp)
        .await
        .map_err(|e| AppError::internal(format!("Không tạo được thư mục tạm: {e}")))?;
    let input = match read_template_multipart(&mut multipart, &tmp).await {
        Ok(i) => i,
        Err(e) => {
            cleanup_dir(&tmp).await;
            return Err(e);
        }
    };
    // Slug: mặc định lấy từ đường dẫn; payload có `slug` (Nhập JSON giữ slug
    // gốc) thì dùng payload. Cả hai đều qua sanitize_slug nên không thể traversal.
    let slug = match input
        .payload
        .as_ref()
        .and_then(|p| p.slug.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(s) => crate::templates::sanitize_slug(s),
        None => crate::templates::sanitize_slug(&slug),
    };
    let dir = crate::templates::template_dir(&slug).map_err(AppError::bad_request)?;
    match save_template(&state, &slug, &dir, input).await {
        Ok(detail) => {
            cleanup_dir(&tmp).await;
            Ok(Json(detail))
        }
        Err(e) => {
            cleanup_dir(&tmp).await;
            Err(e)
        }
    }
}

/// Phần kiểm tra + ghi của PUT (tách ra để luôn dọn thư mục tạm).
async fn save_template(
    state: &AppState,
    slug: &str,
    dir: &std::path::Path,
    input: TemplateInput,
) -> AppResult<crate::templates::TemplateDetail> {
    use crate::templates::{LOGO_FILE, FONT_FILE, TEMPLATE_VERSION, TemplateFile};

    let payload = input
        .payload
        .ok_or_else(|| AppError::bad_request("Thiếu field \"template\" (JSON: name + options)."))?;
    if payload.version != TEMPLATE_VERSION {
        return Err(AppError::bad_request(format!(
            "Phiên bản template {} không hỗ trợ (ứng dụng hỗ trợ phiên bản {TEMPLATE_VERSION}).",
            payload.version
        )));
    }
    let name = crate::templates::validate_name(&payload.name).map_err(AppError::bad_request)?;
    let mut options = payload.options;
    crate::templates::normalize_options(&mut options);
    crate::templates::validate_options(&options, &state.registry).map_err(AppError::bad_request)?;

    // Logo: bật watermark logo → phải có ảnh (mới gửi hoặc đã lưu).
    let existing_logo = dir.join(LOGO_FILE);
    let existing_font = dir.join(FONT_FILE);
    let wants_logo = crate::templates::wants_logo(&options);
    if wants_logo && input.logo.is_none() && !existing_logo.is_file() {
        return Err(AppError::bad_request(
            "Template bật watermark logo nhưng không có ảnh — hãy gửi field \"logo\".",
        ));
    }
    // Font: options dùng font upload → phải có file font; mọi id upload trong
    // options được đổi về tên gốc của font đang lưu để khớp khi áp dụng lại.
    let font_ids = crate::templates::upload_font_ids(&options);
    let new_font_name = match &input.font {
        Some((_, orig)) => Some(orig.clone()),
        None if existing_font.is_file() => {
            // Lấy tên gốc đã lưu trong template.json cũ (mặc định "font.ttf").
            let path = dir.join(crate::templates::TEMPLATE_JSON);
            tokio::fs::read(&path)
                .await
                .ok()
                .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
                .and_then(|v| v.get("font_name").and_then(|f| f.as_str()).map(|s| s.to_string()))
                .or_else(|| Some(crate::templates::FONT_FILE.to_string()))
        }
        None => None,
    };
    if !font_ids.is_empty() && new_font_name.is_none() {
        return Err(AppError::bad_request(
            "Template dùng font upload nhưng không kèm file font — hãy gửi field \"font\".",
        ));
    }
    if let Some(fname) = &new_font_name {
        for fc in [&mut options.text.font, &mut options.watermark.font, &mut options.subtitle.font] {
            if let crate::textover::FontChoice::Upload { id } = fc {
                *id = fname.clone();
            }
        }
    }

    let file = TemplateFile {
        version: TEMPLATE_VERSION,
        name,
        options,
        font_name: new_font_name,
        created_at: existing_created_at(dir).await,
        updated_at: now_iso(),
    };

    // Ghi: file lớn (logo/font) trước, template.json sau cùng (tmp + rename)
    // để không bao giờ có template.json trỏ tới file chưa có.
    tokio::fs::create_dir_all(dir)
        .await
        .map_err(|e| AppError::internal(format!("Không tạo được thư mục template: {e}")))?;
    if let Some(l) = &input.logo {
        let _ = tokio::fs::remove_file(&existing_logo).await;
        tokio::fs::rename(l, &existing_logo)
            .await
            .map_err(|e| AppError::internal(format!("Không lưu được logo: {e}")))?;
    }
    if let Some((f, _)) = &input.font {
        let _ = tokio::fs::remove_file(&existing_font).await;
        tokio::fs::rename(f, &existing_font)
            .await
            .map_err(|e| AppError::internal(format!("Không lưu được font: {e}")))?;
    }
    let text = serde_json::to_string_pretty(&file).map_err(|e| AppError::internal(format!("Không tạo được template.json: {e}")))?;
    let json_tmp = dir.join(format!("template.{}.tmp", Uuid::new_v4()));
    tokio::fs::write(&json_tmp, &text)
        .await
        .map_err(|e| AppError::internal(format!("Không ghi được template.json: {e}")))?;
    tokio::fs::rename(&json_tmp, dir.join(crate::templates::TEMPLATE_JSON))
        .await
        .map_err(|e| AppError::internal(format!("Không hoàn tất template.json: {e}")))?;
    tracing::info!(slug = %slug, "Đã lưu template kênh \"{}\"", file.name);
    Ok(file.detail(slug, dir))
}

/// DELETE /api/templates/{slug} — xoá cả thư mục (json + logo + font).
async fn delete_template(Path(slug): Path<String>) -> AppResult<Json<serde_json::Value>> {
    let dir = crate::templates::template_dir(&slug).map_err(AppError::bad_request)?;
    if !dir.is_dir() {
        return Err(AppError::not_found(format!("Không tìm thấy template \"{slug}\".")));
    }
    tokio::fs::remove_dir_all(&dir)
        .await
        .map_err(|e| AppError::internal(format!("Không xoá được template: {e}")))?;
    tracing::info!(slug = %slug, "Đã xoá template kênh");
    Ok(Json(json!({ "ok": true, "slug": slug })))
}

/// MIME theo magic bytes của ảnh (file luôn tên `logo.png` nhưng nội dung
/// có thể là JPG/WEBP… — trình duyệt và ffmpeg đều sniff nên vẫn dùng được).
fn sniff_image_mime(b: &[u8]) -> &'static str {
    if b.starts_with(&[0x89, b'P', b'N', b'G']) {
        "image/png"
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else if b.len() >= 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        "image/webp"
    } else if b.starts_with(b"GIF8") {
        "image/gif"
    } else {
        "application/octet-stream"
    }
}

fn bytes_response(bytes: Vec<u8>, mime: &'static str, download_name: Option<&str>) -> Response {
    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, header::HeaderValue::from_static(mime));
    if let Some(name) = download_name {
        if let Ok(v) = header::HeaderValue::from_str(&crate::naming::content_disposition(true, name)) {
            headers.insert(header::CONTENT_DISPOSITION, v);
        }
    }
    (headers, bytes).into_response()
}

/// GET /api/templates/{slug}/logo — ảnh logo của template (inline).
async fn template_logo(State(state): State<AppState>, Path(slug): Path<String>) -> AppResult<Response> {
    let (dir, _) = load_template(&state, &slug).await?;
    let bytes = tokio::fs::read(dir.join(crate::templates::LOGO_FILE))
        .await
        .map_err(|_| AppError::not_found("Template này không có logo."))?;
    let mime = sniff_image_mime(&bytes[..bytes.len().min(16)]);
    Ok(bytes_response(bytes, mime, None))
}

/// GET /api/templates/{slug}/font — file font của template (tải về với tên gốc).
async fn template_font(State(state): State<AppState>, Path(slug): Path<String>) -> AppResult<Response> {
    let (dir, file) = load_template(&state, &slug).await?;
    let bytes = tokio::fs::read(dir.join(crate::templates::FONT_FILE))
        .await
        .map_err(|_| AppError::not_found("Template này không có font."))?;
    let name = file.font_name.unwrap_or_else(|| crate::templates::FONT_FILE.to_string());
    Ok(bytes_response(bytes, "application/octet-stream", Some(&name)))
}

/// Liệt kê family font hệ thống — ủy quyền cho module fontconfig
/// (fc-list + fallback Windows, quy tắc Q2c).
fn list_system_fonts() -> Vec<String> {
    crate::fontconfig::list_system_fonts()
}

/// POST /api/jobs — multipart: `videos` (n lần), `audio` (n lần), `options` (JSON).
/// Stream file xuống đĩa theo từng chunk, không load cả file vào RAM.
/// Sau khi nhận file, mọi bước (kiểm tra, lập kế hoạch, xếp hàng) đi qua
/// [`enqueue_export`] — chung với API dự án: hai đường vào, một pipeline.
async fn create_job(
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

/// Kết quả kiểm tra đầu vào — chung cho mọi đường tạo job (multipart, API dự
/// án, CLI headless).
pub(crate) struct CheckedRequest {
    /// Options đã gộp audio, đã kiểm tra khoảng/trim/mẫu tên, đã chọn encoder.
    pub options: JobOptions,
    /// Có chữ/phụ đề/watermark → fast_mode phải tắt (copy không chạy được).
    pub overlay_on: bool,
    pub fast_mode_adjusted: bool,
    /// Encoder video thật sự dùng cho pass cuối (kèm ghi chú nếu rơi về CPU).
    pub chosen: ChosenEncoder,
}

/// Bước 1 của đường tạo job: kiểm tra audio/video/tuỳ chọn và chọn encoder —
/// đúng thứ tự, đúng thông báo như `POST /api/jobs` vẫn làm. Không đọc dung
/// lượng đĩa và không giải preset (hai bước sau).
pub(crate) async fn check_request(store: &JobStore, req: &JobRequest) -> AppResult<CheckedRequest> {
    check_inputs(req)?;
    // Kiểm tra chung với bản xem thử (C3): audio đã gộp, ngày tạo job đã ghi.
    let Validated { mut options, overlay_on, fast_mode_adjusted } =
        validate_job_options(&req.audio_paths, req.options.clone(), &req.uploads).await?;
    // C3: encoder video thật sự theo lựa chọn của người dùng + encoder máy
    // dò thấy (GPU không dùng được → libx264 + ghi chú); pipeline đọc từ
    // `options.audio.encoder`.
    let chosen = resolve_encoder(store, &mut options)?;
    Ok(CheckedRequest { options, overlay_on, fast_mode_adjusted, chosen })
}

/// Quy tắc bắt buộc về số lượng file — chung cho job và cho lúc lưu dự án:
/// 1–16 file audio; cần ít nhất 1 video trừ khi chỉ chọn "Tách âm thanh" (A1).
pub(crate) fn check_inputs(req: &JobRequest) -> AppResult<()> {
    if req.audio_paths.is_empty() {
        return Err(AppError::bad_request("Thiếu file audio (cần ít nhất 1)."));
    }
    if req.audio_paths.len() > MAX_AUDIO_FILES {
        return Err(AppError::bad_request("Tối đa 16 file audio."));
    }
    // A1: chỉ chọn "Tách âm thanh" thì không cần video — bỏ qua bắt buộc.
    let audio_only_job = req
        .options
        .presets
        .iter()
        .all(|c| crate::presets::is_audio_only(&c.id));
    if req.video_paths.is_empty() && !audio_only_job {
        return Err(AppError::bad_request("Thiếu file video (cần ít nhất 1)."));
    }
    Ok(())
}

/// Bước 2: kiểm tra chỗ trống trên đĩa `at` trước khi render — cần ước tính
/// tổng input × 3 (chuẩn hoá + ghép + output). Thiếu chỗ → từ chối ngay, báo
/// số GB còn/cần để người dùng tự dọn hoặc chọn preset gọn hơn.
/// C2: có bước trộn → thêm dung lượng bản WAV trung gian (stereo 16-bit
/// 44,1k = 176 400 byte/giây × độ dài radio sau trim).
pub(crate) async fn check_disk_space(
    req: &JobRequest,
    options: &JobOptions,
    at: &std::path::Path,
) -> AppResult<()> {
    let mut input_bytes: u64 = 0;
    for p in req.input_paths() {
        if let Ok(m) = tokio::fs::metadata(p).await {
            input_bytes += m.len();
        }
    }
    let mut need_bytes = input_bytes.saturating_mul(3);
    if options.mix.needed(req.uploads.bgm.is_some()) {
        let mut total_sec: f64 = 0.0;
        for (i, p) in req.audio_paths.iter().enumerate() {
            let d = crate::ffmpeg::probe(p).await.map(|info| info.duration).unwrap_or(0.0);
            total_sec += crate::ffmpeg::trimmed_len(&options.audio_trim, i, d);
        }
        need_bytes = need_bytes.saturating_add((total_sec * 44_100.0 * 4.0) as u64);
    }
    match crate::storage::disk_free_bytes(at) {
        Ok(free) if free < need_bytes => {
            let free_gb = free as f64 / 1e9;
            let need_gb = need_bytes as f64 / 1e9;
            // F2: 507 + mã `disk_full` để ứng dụng gọi API phân biệt với lỗi
            // đầu vào (400).
            return Err(AppError::disk_full(format!(
                "Ổ đĩa không đủ chỗ: cần khoảng {need_gb:.1} GB (tổng input × 3 cho \
                 file trung gian + output) nhưng chỉ còn {free_gb:.1} GB trống. Hãy xoá \
                 bớt file ở Kho video hoặc chọn preset nhỏ hơn."
            )));
        }
        Ok(_) => {}
        // Không đọc được dung lượng đĩa (filesystem lạ) → không chặn job vì
        // một phép đo hỏng; log để debug.
        Err(e) => {
            tracing::warn!("Không đọc được dung lượng đĩa: {e}");
        }
    }
    Ok(())
}

/// Kế hoạch xuất đã kiểm tra đầy đủ — chỉ còn việc tạo job cho từng biến thể.
pub(crate) struct ExportPlan {
    /// Options đã kiểm tra, đã gán fast_mode điều chỉnh và encoder đã chọn.
    pub options: JobOptions,
    pub mode: crate::merge::MergeMode,
    pub chosen: ChosenEncoder,
    /// Job con theo preset (chưa chia phần — run_job chia sau).
    pub children: Vec<ChildJob>,
    /// Biến thể ghép (C4) — mỗi biến thể một job.
    pub variants: Vec<crate::merge::MergeVariant>,
    pub merge_notes: Vec<String>,
    pub fast_mode_note: Option<String>,
}

/// Bước 3 + 4: giải preset thành job con (lỗi cú pháp/trùng preset hiện
/// ngay), áp fast_mode đã điều chỉnh, rồi lập biến thể ghép (C4). Lỗi → 400,
/// chưa job nào được tạo.
pub(crate) fn plan_export(
    registry: &Registry,
    checked: CheckedRequest,
    req: &JobRequest,
) -> AppResult<ExportPlan> {
    let CheckedRequest { mut options, overlay_on, fast_mode_adjusted, chosen } = checked;

    // Resolve trước để lỗi preset hiện ngay trong response.
    let mut children: Vec<ChildJob> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for choice in &options.presets {
        let target = registry
            .resolve_target(&choice.id, choice.custom_width, choice.custom_height)
            .map_err(AppError::bad_request)?;
        if !seen.insert(target.preset_id.clone()) {
            return Err(AppError::bad_request(format!(
                "Preset \"{}\" được chọn 2 lần.",
                target.preset_id
            )));
        }
        // B2: khoá = preset_id; run_job sẽ mở rộng thành các phần
        // (khoá `<preset>.phan<N>`) nếu audio vượt giới hạn và chọn chia.
        children.push(ChildJob::for_preset(&target));
    }
    if let Some(a) = options.audio.as_mut() {
        a.fast_mode = fast_mode_adjusted;
    }
    let fast_mode_note = if overlay_on && !fast_mode_adjusted {
        Some("Đã tự tắt chế độ nhanh vì có chữ/phụ đề/watermark (cần re-encode).".to_string())
    } else {
        None
    };

    // ---- C4: chế độ ghép → lập "biến thể" (1 audio × N video / N audio ×
    // video); MỖI biến thể = 1 job trong hàng đợi (chạy theo RVM_MAX_JOBS,
    // huỷ / thử lại độc lập). Sequential → đúng 1 biến thể (hành vi cũ).
    let mode = crate::merge::MergeMode::parse(&options.merge_mode).map_err(AppError::bad_request)?;
    let (variants, merge_notes) = crate::merge::plan_variants(
        mode,
        &req.audio_paths,
        &req.audio_names,
        &req.video_paths,
        &req.video_names,
        &options.audio_trim,
        options.output_name.as_deref(),
        options.merge_names.as_deref(),
        options.output_name_strip,
    )
    .map_err(AppError::bad_request)?;
    let needs_video = children
        .iter()
        .any(|c| !crate::presets::is_audio_only(&c.preset_id));
    if variants.is_empty()
        || (needs_video && req.video_paths.is_empty() && mode != crate::merge::MergeMode::Sequential)
    {
        return Err(AppError::bad_request(format!(
            "Chế độ ghép \"{}\" cần ít nhất 1 file video.",
            mode.label()
        )));
    }
    Ok(ExportPlan { options, mode, chosen, children, variants, merge_notes, fast_mode_note })
}

/// Bước 5: ước tính số file + dung lượng để cảnh báo trước khi vào hàng đợi
/// (dung lượng đĩa đã check ở bước 2 — input × 3). Số file vượt giới hạn
/// kho → người gọi chặn; chỉ chạm giới hạn → UI cảnh báo.
pub(crate) async fn estimate_export(
    req: &JobRequest,
    plan: &ExportPlan,
) -> crate::merge::MergeEstimate {
    let audio_bytes = total_bytes(&req.audio_paths).await;
    let video_bytes = total_bytes(&req.video_paths).await;
    let video_presets = plan
        .children
        .iter()
        .filter(|c| !crate::presets::is_audio_only(&c.preset_id))
        .count();
    let audio_presets = plan.children.len() - video_presets;
    crate::merge::estimate(&plan.variants, audio_bytes, video_bytes, video_presets, audio_presets)
}

async fn total_bytes(paths: &[PathBuf]) -> u64 {
    let mut total = 0u64;
    for p in paths {
        if let Ok(md) = tokio::fs::metadata(p).await {
            total += md.len();
        }
    }
    total
}

/// Kế hoạch chạy của 1 biến thể ghép (C4): job_id, file upload, video,
/// audio và options riêng cho biến thể đó.
type VariantPlan = (Uuid, Uploads, Vec<PathBuf>, Vec<PathBuf>, JobOptions);

/// Bước cuối: mỗi biến thể một job (job ĐẦU mang đúng `job_id`), đưa vào hàng
/// đợi rồi chạy nền qua `RVM_MAX_JOBS`. Trả về id các job theo thứ tự biến thể.
///
/// Job ĐẦU dùng file đã nằm sẵn trong thư mục của nó (file vừa upload qua
/// multipart); đầu vào nằm chỗ khác (thư mục `media/` của dự án, đường dẫn
/// trong project.json) được chép vào thư mục job trước ([`stage_request`]) —
/// job tự chứa đủ input nên xoá/sửa dự án lúc job chạy không làm hỏng job.
pub(crate) async fn spawn_export(
    state: &AppState,
    job_id: Uuid,
    req: &JobRequest,
    plan: ExportPlan,
) -> AppResult<Vec<Uuid>> {
    let ExportPlan { options, mode, chosen, children, variants, merge_notes, fast_mode_note: _ } =
        plan;
    let dir0 = job_dir_abs(&job_id);
    let (req0, staged) = if request_in_dir(req, &dir0) {
        (req.clone(), std::collections::HashMap::new())
    } else {
        match stage_request(req, &dir0).await {
            Ok(pair) => pair,
            Err(e) => {
                cleanup_dir(&dir0).await;
                return Err(AppError::bad_request(format!(
                    "Không chép được file đầu vào vào thư mục job: {e}"
                )));
            }
        }
    };
    let total = children.len();
    let mut plans: Vec<VariantPlan> = Vec::new();
    for (i, v) in variants.iter().enumerate() {
        let mut opts = options.clone();
        opts.audio_trim = v.audio_trims.clone();
        opts.output_name = if v.ten.is_empty() { None } else { Some(v.ten.clone()) };
        // C4: số thứ tự của bộ file (thẻ {stt}) — run_job tính lại name_plan
        // từ options nên phải gắn ở đây, không chỉ trên job.name_plan. Biến
        // thể có tên riêng theo bảng đặt tên → không thêm "_<stt>" vào tên.
        opts.naming_stt = v.naming_stt(variants.len() > 1, opts.output_pattern.as_deref());
        // Dir của biến thể: job ĐẦU dùng đúng dir của job; job khác
        // hard-link toàn bộ input sang dir riêng (huỷ/xoá job này không làm
        // hỏng job kia — hard link cùng inode, không tốn thêm đĩa).
        let id = if i == 0 { job_id } else { Uuid::new_v4() };
        let dir = job_dir_abs(&id);
        let ups = if i == 0 {
            req0.uploads.clone()
        } else {
            clone_inputs(&dir0, &dir, &req0.uploads)
                .await
                .map_err(|e| AppError::bad_request(format!("Không nhân bản input cho biến thể thứ {}: {e}", i + 1)))?
        };
        // C4: mỗi biến thể CHỈ dùng audio/video của nó (audio i × video i),
        // trỏ tới file trong dir của chính biến thể đó (i = 0 → trùng dir
        // cũ). File đã staging giữ tên bản staging (hai file gốc trùng tên
        // thì bản thứ hai đã được đổi thành `_2`…), file upload giữ tên gốc.
        let remap = |p: &PathBuf| -> PathBuf {
            dir.join(staged.get(p).unwrap_or(p).file_name().unwrap_or_default())
        };
        let vids: Vec<PathBuf> = v.videos.iter().map(&remap).collect();
        let auds: Vec<PathBuf> = v.audio.iter().map(&remap).collect();
        plans.push((id, ups, vids, auds, opts));
    }

    let mut ids: Vec<Uuid> = Vec::with_capacity(plans.len());
    for (i, (id, ups, vids, auds, opts)) in plans.into_iter().enumerate() {
        let v = &variants[i];
        // A2/C2: kế hoạch đặt tên tính NGAY lúc tạo job (mẫu đã kiểm tra);
        // C4: nhiều biến thể → gắn số thứ tự {stt} (qua opts.naming_stt).
        let name_plan = opts.name_plan();
        let label = if variants.len() > 1 {
            format!("{} — {}", mode.label(), v.label)
        } else {
            "Xuất video".to_string()
        };
        let job = Job {
            id,
            status: JobStatus::Queued,
            progress: 0.0,
            error: None,
            zip: None,
            done_count: 0,
            total_count: total,
            children: children.clone(),
            cancel: None,
            name_plan,
            finalizing: true,
            // C3: ghi chú chọn encoder; C4: ghi chú chế độ ghép.
            notes: chosen
                .note
                .clone()
                .into_iter()
                .chain(merge_notes.clone())
                .collect(),
            encoder: chosen.encoder,
            preview: false,
            seq: 0,
            label,
            asr: None,
            // C4: giữ input để "Thử lại" được (fail() không dọn dir của job có retry).
            retry: Some(Arc::new(crate::jobs::RetryPayload {
                options: opts.clone(),
                uploads: ups.clone(),
                video_paths: vids.clone(),
                audio_paths: auds.clone(),
            })),
            error_kind: crate::jobs::JobErrorKind::Render,
        };
        state.store.insert(job).await;
        ids.push(id);
        // Chạy nền qua HÀNG ĐỌI (tối đa RVM_MAX_JOBS job cùng lúc, mặc định 1).
        let store = state.store.clone();
        let registry = state.registry.clone();
        tokio::spawn(async move {
            if let Some(_permit) = store.acquire_job_slot(&id).await {
                run_job(store.clone(), registry, id, opts, ups, vids, auds).await;
            }
        });
    }
    Ok(ids)
}

/// Đường tạo job dùng chung: kiểm tra → chỗ trên đĩa → preset → biến thể →
/// ước tính/giới hạn kho → xếp hàng. `POST /api/jobs` gọi sau khi nhận
/// multipart; `POST /api/projects/{slug}/render` gọi với đầu vào dựng từ
/// project.json. Trả về JSON response của `POST /api/jobs` (giữ nguyên khoá).
pub(crate) async fn enqueue_export(
    state: &AppState,
    job_id: Uuid,
    req: &JobRequest,
) -> AppResult<Json<serde_json::Value>> {
    let checked = check_request(&state.store, req).await?;
    check_disk_space(req, &checked.options, std::path::Path::new(".")).await?;
    let plan = plan_export(&state.registry, checked, req)?;

    // Ước tính số file + dung lượng để cảnh báo trước khi vào hàng đợi.
    // Số file vượt hẳn giới hạn kho → chặn ngay; chỉ chạm giới hạn (dọn kho
    // còn cứu được) → trả `over_library_limit` để UI cảnh báo.
    let est = estimate_export(req, &plan).await;
    let settings = state.settings.get().await;
    let usage = crate::storage::library_usage().await;
    let over_library_limit = usage.total_files + est.files > settings.max_files;
    if est.files > settings.max_files {
        return Err(AppError::bad_request(format!(
            "Một lần xuất này tạo khoảng {} file — vượt giới hạn kho ({} file). Hãy giảm số preset hoặc đổi chế độ ghép.",
            est.files, settings.max_files
        )));
    }

    let variant_count = plan.variants.len();
    let fast_mode_note = plan.fast_mode_note.clone();
    let ids = spawn_export(state, job_id, req, plan).await?;

    let mut resp = json!({
        "job_id": job_id.to_string(),
        // C4: các job anh em (chế độ ghép) + ước tính cho UI cảnh báo.
        "job_ids": ids.iter().map(|id| id.to_string()).collect::<Vec<_>>(),
        "variants": variant_count,
        "files": est.files,
        "est_bytes": est.bytes,
        "over_library_limit": over_library_limit,
    });
    if let Some(note) = fast_mode_note {
        resp["fast_mode_note"] = json!(note);
    }
    Ok(Json(resp))
}

/// Đầu vào của request đã nằm sẵn trong thư mục job (file vừa upload) chưa?
fn request_in_dir(req: &JobRequest, dir: &std::path::Path) -> bool {
    let paths = req.input_paths();
    !paths.is_empty() && paths.iter().all(|p| p.parent() == Some(dir))
}

/// Chép (hard-link, lỗi thì copy) file đầu vào từ vị trí bất kỳ vào thư mục
/// job. Tên file giữ nguyên; hai file gốc trùng tên (ở hai thư mục khác nhau)
/// thì bản thứ hai thành `_2`, `_3`… Trả về request đã trỏ vào bản chép và
/// bảng đường dẫn gốc → đường dẫn trong thư mục job.
async fn stage_request(
    req: &JobRequest,
    dir: &std::path::Path,
) -> Result<(JobRequest, std::collections::HashMap<PathBuf, PathBuf>), String> {
    tokio::fs::create_dir_all(dir)
        .await
        .map_err(|e| format!("tạo thư mục job: {e}"))?;
    let mut names: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut map: std::collections::HashMap<PathBuf, PathBuf> = std::collections::HashMap::new();
    let mut out = req.clone();
    for p in out.video_paths.iter_mut().chain(out.audio_paths.iter_mut()) {
        let src = p.clone();
        *p = stage_file(&src, dir, &mut names, &mut map).await?;
    }
    for p in out
        .uploads
        .subtitle
        .iter_mut()
        .chain(out.uploads.logo.iter_mut())
        .chain(out.uploads.bgm.iter_mut())
    {
        let src = p.clone();
        *p = stage_file(&src, dir, &mut names, &mut map).await?;
    }
    for p in out.uploads.fonts.values_mut() {
        let src = p.clone();
        *p = stage_file(&src, dir, &mut names, &mut map).await?;
    }
    Ok((out, map))
}

/// Chép một file vào thư mục job. `map` nhớ đường dẫn gốc → bản chép để các
/// biến thể khớp lại đúng file khi lập job (một file gốc dùng hai lần thì
/// chỉ chép một lần).
async fn stage_file(
    src: &std::path::Path,
    dir: &std::path::Path,
    names: &mut std::collections::HashSet<String>,
    map: &mut std::collections::HashMap<PathBuf, PathBuf>,
) -> Result<PathBuf, String> {
    if let Some(done) = map.get(src) {
        return Ok(done.clone());
    }
    let original = src
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "input".to_string());
    let (stem, ext) = match original.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (original.clone(), String::new()),
    };
    let mut name = original;
    let mut n = 2u32;
    while names.contains(&name) {
        name = format!("{stem}_{n}{ext}");
        n += 1;
        if n > 10_000 {
            name = format!("{stem}_{}{ext}", Uuid::new_v4().simple());
            break;
        }
    }
    let dst = dir.join(&name);
    if std::fs::hard_link(src, &dst).is_err() {
        tokio::fs::copy(src, &dst)
            .await
            .map_err(|e| format!("copy {}: {e}", src.display()))?;
    }
    names.insert(name);
    map.insert(src.to_path_buf(), dst.clone());
    Ok(dst)
}

/// Kết quả kiểm tra tuỳ chọn chung cho bản xuất và bản xem thử (C3).
pub(crate) struct Validated {
    pub(crate) options: JobOptions,
    /// Có chữ/phụ đề/watermark → fast_mode phải tắt (copy không chạy được).
    pub(crate) overlay_on: bool,
    pub(crate) fast_mode_adjusted: bool,
}

/// Kiểm tra options + file upload theo CÙNG một bộ quy tắc cho `POST /api/jobs`
/// và `POST /api/preview`: tham số ngoài khoảng, thiếu file, font chưa upload,
/// trim sai, mẫu đặt tên lạ… → 400. Trả options đã gộp audio (dạng lồng đè
/// dạng flat) và đã ghi ngày tạo job. KHÔNG gồm kiểm tra đĩa và resolve danh
/// sách preset (riêng của bản xuất — bản xem thử chỉ render một preset).
pub(crate) async fn validate_job_options(
    audio_paths: &[PathBuf],
    mut options: JobOptions,
    uploads: &Uploads,
) -> AppResult<Validated> {
    // Gộp audio (dạng lồng đè dạng flat) NGAY để validate đúng giá trị
    // client thực sự gửi — tránh âm lượng ngoài khoảng bị bỏ qua im lặng.
    options.audio = Some(options.audio());
    // audio() luôn trả về giá trị hợp lệ (fallback default) nên as_ref
    // không bao giờ None — nhưng lấy lỗi rõ ràng thay vì panic nếu có sửa
    // đổi trong tương lai làm hỏng bất biến này.
    let Some(audio) = options.audio.as_ref() else {
        return Err(AppError::bad_request("Tuỳ chọn audio không hợp lệ."));
    };
    if !(0.0..=200.0).contains(&audio.volume) {
        return Err(AppError::bad_request("Âm lượng phải từ 0 đến 200%."));
    }
    if !(0.0..=5.0).contains(&audio.fade_out) {
        return Err(AppError::bad_request("Fade-out phải từ 0 đến 5 giây."));
    }
    if !(0.0..=1.0).contains(&options.xfade_duration) {
        return Err(AppError::bad_request("Thời lượng chuyển cảnh phải từ 0 đến 1 giây."));
    }
    if let Err(e) = crate::ffmpeg::validate_xfade_transition(&options.xfade_transition) {
        return Err(AppError::bad_request(e));
    }
    // B4: crossfade điểm nối 0–2 giây.
    if !(0.0..=2.0).contains(&options.loop_crossfade_sec) {
        return Err(AppError::bad_request("Crossfade điểm nối phải từ 0 đến 2 giây."));
    }
    // B4: trim từng file audio — đo ffprobe từng file được trim rồi kiểm
    // start < end, nằm trong file, đoạn tối thiểu 1 giây (400 rõ ràng).
    if !options.audio_trim.is_empty() {
        let mut durations: Vec<f64> = Vec::with_capacity(audio_paths.len());
        for (i, p) in audio_paths.iter().enumerate() {
            match crate::ffmpeg::probe(p).await {
                Ok(info) if info.has_audio && info.duration > 0.0 => durations.push(info.duration),
                Ok(_) => {
                    return Err(AppError::bad_request(format!(
                        "File audio thứ {} không chứa stream audio hợp lệ.",
                        i + 1
                    )));
                }
                Err(e) => {
                    return Err(AppError::bad_request(format!(
                        "Không đọc được file audio thứ {}: {e:#}",
                        i + 1
                    )));
                }
            }
        }
        options.audio_trim = crate::ffmpeg::validate_audio_trim(&options.audio_trim, &durations)
            .map_err(AppError::bad_request)?;
    }
    if options.presets.is_empty() {
        return Err(AppError::bad_request("Chọn ít nhất 1 preset."));
    }
    if options.presets.len() > MAX_PRESETS {
        return Err(AppError::bad_request("Tối đa 8 preset mỗi lần xuất."));
    }

    // Bật overlay mà bật fast_mode → tự tắt copy và báo lại cho UI.
    let overlay_on = options.text.active()
        || options.subtitle.active()
        || options.watermark.active_text()
        || options.watermark.active_logo();
    let fast_mode_adjusted = if audio.fast_mode && overlay_on {
        false
    } else {
        audio.fast_mode
    };

    // Phụ đề bật: hoặc file .srt upload, hoặc chế độ Tự động (jobs sẽ
    // dùng ASR để sinh) — nếu không có gì thì lỗi rõ ràng.
    if options.subtitle.active()
        && uploads.subtitle.is_none()
        && !options.subtitle.auto
    {
        return Err(AppError::bad_request(
            "Bật phụ đề nhưng chưa chọn Tự động hoặc upload file .srt.",
        ));
    }
    // Watermark logo bật nhưng thiếu file → lỗi rõ ràng.
    if options.watermark.active_logo() && uploads.logo.is_none() {
        return Err(AppError::bad_request(
            "Chọn watermark logo nhưng chưa upload file ảnh (PNG).",
        ));
    }
    // Font upload nhưng thiếu file → fallback về mặc định an toàn.
    for fc in [&options.text.font, &options.watermark.font, &options.subtitle.font] {
        if let crate::textover::FontChoice::Upload { id } = fc {
            if !uploads.fonts.contains_key(id) {
                return Err(AppError::bad_request(format!(
                    "Chọn font upload \"{id}\" nhưng không có file font tương ứng."
                )));
            }
        }
    }

    // B2: tuỳ chọn chia phần — chế độ chỉ nhận "cut"/"split"; điểm cắt
    // tay là số giây dương hữu hạn (≤ 200 điểm/preset). Điểm nằm ngoài
    // audio hoặc tạo phần vượt giới hạn được run_job xử lý (về chia tự
    // động + báo trong job.error), không từ chối job.
    if !matches!(options.split.mode.as_str(), "cut" | "split") {
        return Err(AppError::bad_request(
            "Chế độ khi audio vượt giới hạn chỉ nhận \"cut\" hoặc \"split\".",
        ));
    }
    for (pid, cuts) in &options.split.cuts {
        if cuts.len() > MAX_CUTS_PER_PRESET || cuts.iter().any(|c| !c.is_finite() || *c <= 0.0) {
            return Err(AppError::bad_request(format!(
                "Điểm cắt tay của preset \"{pid}\" không hợp lệ (phải là số giây dương)."
            )));
        }
    }

    // C2: tham số nhạc nền/ducking/loudnorm trong khoảng; mẫu đặt tên
    // chỉ chứa thẻ hợp lệ (rỗng/`{ten}` = mặc định → bỏ field); file
    // nhạc nền (nếu có) phải là audio hợp lệ.
    options.mix.validate().map_err(AppError::bad_request)?;
    if let Some(p) = options.output_pattern.as_deref() {
        if crate::naming::is_default_pattern(Some(p)) {
            options.output_pattern = None;
        } else {
            options.output_pattern =
                Some(crate::naming::validate_name_pattern(p).map_err(AppError::bad_request)?);
        }
    }
    if let Some(bgm) = uploads.bgm.as_ref() {
        match crate::ffmpeg::probe(bgm).await {
            Ok(info) if info.has_audio && info.duration > 0.0 => {}
            Ok(_) => {
                return Err(AppError::bad_request(
                    "File nhạc nền không chứa stream audio hợp lệ (duration <= 0).",
                ));
            }
            Err(e) => {
                return Err(AppError::bad_request(format!("Không đọc được file nhạc nền: {e:#}")));
            }
        }
    }
    // C2: ngày tạo job cho thẻ {ngay} — ghi một lần để tên file, tên zip
    // và bản xem trước khớp nhau dù job chạy qua nửa đêm.
    options.naming_date = Some(crate::naming::today_local_ymd());

    Ok(Validated { options, overlay_on, fast_mode_adjusted })
}

/// C3: chọn encoder video thật sự theo lựa chọn của người dùng (`options.encoder`)
/// và encoder máy dò thấy lúc khởi động; ghi tên codec vào `options.audio.encoder`
/// (pipeline đọc từ đó). GPU muốn dùng mà máy không có → libx264 + ghi chú.
fn resolve_encoder(store: &JobStore, options: &mut JobOptions) -> AppResult<ChosenEncoder> {
    let choice = EncoderChoice::parse(&options.encoder).map_err(AppError::bad_request)?;
    let chosen = encoder::choose_encoder(choice, &store.encoders());
    options.audio = Some(AudioOptions { encoder: chosen.encoder.name().into(), ..options.audio() });
    Ok(chosen)
}

/// GET /api/encoders — C3: các bộ mã hoá dùng được trên máy này (lúc khởi động
/// đã dò `ffmpeg -encoders` + chạy thử 1 khung thật) và encoder mà "Tự động"
/// sẽ chọn. UI dựng select "Bộ mã hoá" từ đây.
async fn list_encoders(State(state): State<AppState>) -> Json<serde_json::Value> {
    let available = state.store.encoders();
    let auto = encoder::choose_encoder(EncoderChoice::Auto, &available);
    Json(json!({
        "available": available
            .iter()
            .map(|e| json!({ "id": e.name(), "label": e.label(), "gpu": e.is_gpu() }))
            .collect::<Vec<_>>(),
        "auto": auto.encoder.name(),
    }))
}

/// `start_sec` của bản xem thử: rỗng → 0; phải là số hữu hạn ≥ 0. Thuần.
fn parse_start_sec(raw: &str) -> AppResult<f64> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(0.0);
    }
    let v: f64 = raw
        .parse()
        .map_err(|_| AppError::bad_request(format!("start_sec phải là số giây (≥ 0), nhận được \"{raw}\".")))?;
    if !v.is_finite() || v < 0.0 {
        return Err(AppError::bad_request("start_sec phải là số giây ≥ 0."));
    }
    Ok(v)
}

/// C3: chọn preset để xem thử — `wanted` (field `preset`) phải có trong
/// `options.presets`; bỏ trống → preset video đầu tiên của `options.presets`.
/// "Tách âm thanh" không có video → 400. Thuần (trả lỗi 400).
fn preview_target(registry: &Registry, options: &JobOptions, wanted: Option<&str>) -> AppResult<RenderTarget> {
    let choice = match wanted {
        Some(id) => options
            .presets
            .iter()
            .find(|c| c.id == id.trim())
            .ok_or_else(|| {
                AppError::bad_request(format!("Preset \"{id}\" không có trong danh sách xuất đã chọn."))
            })?,
        None => options
            .presets
            .iter()
            .find(|c| !crate::presets::is_audio_only(&c.id))
            .ok_or_else(|| {
                AppError::bad_request("Bản xem thử cần ít nhất 1 preset video (không phải \"Tách âm thanh\").")
            })?,
    };
    if crate::presets::is_audio_only(&choice.id) {
        return Err(AppError::bad_request(
            "Preset \"Tách âm thanh\" không có video để xem thử — hãy chọn một preset video.",
        ));
    }
    registry
        .resolve_target(&choice.id, choice.custom_width, choice.custom_height)
        .map_err(AppError::bad_request)
}

/// POST /api/preview — C3: bản xem thử 10 giây cho MỘT preset. Multipart giống
/// `POST /api/jobs` (videos, audio, options, subtitle, logo, bgm, font) thêm 2
/// field text: `preset` (id preset cần xem thử — bỏ trống thì lấy preset video
/// đầu tiên trong `options.presets`) và `start_sec` (mốc bắt đầu trên audio,
/// giây; bỏ trống = 0; gần cuối bài thì lùi lại cho đủ 10 giây).
///
/// Trả `{job_id, preset, start_sec, seconds}`; theo dõi / huỷ / xem dùng đúng
/// các route job hiện có (`GET /api/jobs/{id}`, `/cancel`, `/stream/{preset}`).
/// KHÔNG lưu vào kho video (không tính giới hạn kho); file tạm tự xoá sau
/// [`preview::PREVIEW_TTL_SECS`] giây hoặc khi UI đóng hộp xem (`DELETE /api/jobs/{id}`).
async fn create_preview(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> AppResult<Json<serde_json::Value>> {
    let job_id = Uuid::new_v4();
    let job_dir = job_dir_abs(&job_id);
    tokio::fs::create_dir_all(&job_dir)
        .await
        .map_err(|e| AppError::internal(format!("Không tạo được thư mục job: {e}")))?;

    let mut video_paths: Vec<PathBuf> = Vec::new();
    let mut video_names: Vec<String> = Vec::new();
    let mut audio_paths: Vec<PathBuf> = Vec::new();
    let mut audio_names: Vec<String> = Vec::new();
    let mut options: Option<JobOptions> = None;
    let mut uploads = Uploads::default();
    let mut extra: Vec<(String, String)> = Vec::new();
    let result = read_multipart(
        &mut multipart,
        &job_dir,
        &mut video_paths,
        &mut video_names,
        &mut audio_paths,
        &mut audio_names,
        &mut options,
        &mut uploads,
        &mut extra,
    )
    .await;

    let validated = async {
        if let Err(e) = result {
            return Err(e);
        }
        if audio_paths.is_empty() {
            return Err(AppError::bad_request("Thiếu file audio (cần ít nhất 1)."));
        }
        if audio_paths.len() > MAX_AUDIO_FILES {
            return Err(AppError::bad_request("Tối đa 16 file audio."));
        }
        if video_paths.is_empty() {
            return Err(AppError::bad_request("Bản xem thử cần ít nhất 1 file video."));
        }
        let options = options
            .take()
            .ok_or_else(|| AppError::bad_request("Thiếu options JSON (presets, fit_mode, ...)"))?;
        // Cùng bộ kiểm tra với bản xuất (fast_mode không tác dụng: bản xem thử
        // luôn re-encode để co khung hình).
        let Validated { mut options, overlay_on: _, fast_mode_adjusted: _ } =
            validate_job_options(&audio_paths, options, &uploads).await?;
        let wanted = extra
            .iter()
            .find(|(k, _)| k == "preset")
            .map(|(_, v)| v.trim().to_string())
            .filter(|v| !v.is_empty());
        let target = preview_target(&state.registry, &options, wanted.as_deref())?;
        let raw = extra
            .iter()
            .find(|(k, _)| k == "start_sec")
            .map(|(_, v)| v.as_str())
            .unwrap_or_default();
        let start_sec = parse_start_sec(raw)?;
        let chosen = resolve_encoder(&state.store, &mut options)?;
        Ok((options, target, start_sec, chosen))
    }
    .await;

    let (options, target, start_sec, chosen) = match validated {
        Ok(v) => v,
        Err(e) => {
            cleanup_dir(&job_dir).await;
            return Err(e);
        }
    };

    tracing::info!(job = %job_id, preset = %target.preset_id, start_sec, "Tạo bản xem thử 10 giây");
    let job = Job {
        id: job_id,
        status: JobStatus::Queued,
        progress: 0.0,
        error: None,
        zip: None,
        done_count: 0,
        total_count: 1,
        asr: None,
        children: vec![ChildJob {
            label: format!("{} — {}", preview::PREVIEW_LABEL, target.label),
            ..ChildJob::for_preset(&target)
        }],
        cancel: None,
        name_plan: crate::naming::OutputNamePlan::default_plan(
            "",
            false,
            options.naming_date.as_deref().unwrap_or(""),
        ),
        finalizing: true,
        notes: chosen.note.into_iter().collect(),
        encoder: chosen.encoder,
        preview: true,
        seq: 0,
        label: format!("{} — {}", preview::PREVIEW_LABEL, target.label),
        retry: None,
        error_kind: crate::jobs::JobErrorKind::Render,
    };
    state.store.insert(job).await;

    // C4: bản xem thử cũng qua hàng đợi — không render đè lên job đang chạy.
    let store = state.store.clone();
    let registry = state.registry.clone();
    let target_for_job = target.clone();
    tokio::spawn(async move {
        if let Some(_permit) = store.acquire_job_slot(&job_id).await {
            preview::run_preview(
                store.clone(),
                registry,
                job_id,
                options,
                uploads,
                video_paths,
                audio_paths,
                start_sec,
                target_for_job,
            )
            .await;
        }
    });

    Ok(Json(json!({
        "job_id": job_id.to_string(),
        "preset": target.preset_id,
        "start_sec": start_sec,
        "seconds": preview::PREVIEW_SECONDS,
    })))
}

/// B4: POST /api/audio-silence — multipart field `audio` → dò im lặng
/// (`silencedetect`, chạy trong `spawn_blocking` để không chặn runtime) →
/// `{duration, silences: [[s, e], …], start, end}` với `start/end` là đoạn
/// nên giữ sau khi bỏ im lặng đầu/cuối. File tạm nằm trong `<data>/tmp/` và
/// được xoá ngay sau khi dò xong (kể cả lỗi).
async fn audio_silence(mut multipart: Multipart) -> AppResult<Json<serde_json::Value>> {
    let tmp_dir = crate::datadir::data_dir().join("tmp").join(format!("silence_{}", Uuid::new_v4()));
    tokio::fs::create_dir_all(&tmp_dir)
        .await
        .map_err(|e| AppError::internal(format!("Không tạo được thư mục tạm: {e}")))?;
    let path = tmp_dir.join("audio");
    let mut got = false;
    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(crate::bodylimit::multipart_error)?
    {
        if field.name() == Some("audio") {
            stream_to_file(&mut field, &path).await?;
            got = true;
        }
    }
    let result: AppResult<Json<serde_json::Value>> = async {
        if !got {
            return Err(AppError::bad_request("Thiếu file audio (field `audio`)."));
        }
        let info = crate::ffmpeg::probe(&path)
            .await
            .map_err(|e| AppError::bad_request(format!("Không đọc được file audio: {e:#}")))?;
        if !info.has_audio || info.duration <= 0.0 {
            return Err(AppError::bad_request("File không chứa stream audio hợp lệ."));
        }
        let probe_path = path.clone();
        let silences = tokio::task::spawn_blocking(move || {
            crate::split::detect_silences_blocking(&probe_path, crate::split::TRIM_SILENCE_FILTER)
        })
        .await
        .map_err(|e| AppError::internal(format!("Lỗi dò im lặng: {e}")))?
        .map_err(|e| AppError::bad_request(format!("Dò im lặng lỗi: {e:#}")))?;
        let (start, end) = crate::split::suggest_trim(&silences, info.duration);
        Ok(Json(json!({
            "duration": info.duration,
            "silences": silences.iter().map(|(s, e)| json!([s, e])).collect::<Vec<_>>(),
            "start": start,
            "end": end,
        })))
    }
    .await;
    cleanup_dir(&tmp_dir).await;
    result
}

/// 0.8: POST /api/split-preview — xem trước điểm chia phần bằng ĐÚNG hàm
/// `plan_splits` + `silencedetect` mà job thật dùng. Multipart nhận `audio`
/// (một hoặc nhiều file, đúng thứ tự upload), `max_duration_sec` (giây) và
/// `audio_trim` (JSON, nếu có). Trả `{cuts, silence_snapped, parts}`; file
/// tạm nằm trong `<data>/tmp/` và được xoá ngay sau khi dò xong (kể cả lỗi).
async fn split_preview(mut multipart: Multipart) -> AppResult<Json<serde_json::Value>> {
    let tmp_dir = crate::datadir::data_dir().join("tmp").join(format!("splitprev_{}", Uuid::new_v4()));
    tokio::fs::create_dir_all(&tmp_dir)
        .await
        .map_err(|e| AppError::internal(format!("Không tạo được thư mục tạm: {e}")))?;
    let mut audio_paths: Vec<PathBuf> = Vec::new();
    let mut trims: Vec<crate::jobs::AudioTrim> = Vec::new();
    let mut max_sec: Option<f64> = None;
    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(crate::bodylimit::multipart_error)?
    {
        match field.name().unwrap_or_default() {
            "audio" => {
                let path = tmp_dir.join(format!("audio_{}", audio_paths.len()));
                stream_to_file(&mut field, &path).await?;
                audio_paths.push(path);
            }
            "audio_trim" => {
                let text = field
                    .text()
                    .await
                    .map_err(|e| AppError::bad_request(format!("audio_trim không đọc được: {e}")))?;
                trims = serde_json::from_str(&text)
                    .map_err(|e| AppError::bad_request(format!("audio_trim phải là JSON hợp lệ: {e}")))?;
            }
            "max_duration_sec" => {
                let text = field
                    .text()
                    .await
                    .map_err(|e| AppError::bad_request(format!("max_duration_sec không đọc được: {e}")))?;
                max_sec = Some(
                    text.trim()
                        .parse::<f64>()
                        .map_err(|_| AppError::bad_request("max_duration_sec phải là số giây."))?,
                );
            }
            _ => {}
        }
    }
    let result: AppResult<Json<serde_json::Value>> = async {
        if audio_paths.is_empty() {
            return Err(AppError::bad_request("Thiếu file audio (field `audio`)."));
        }
        let max_sec = max_sec
            .filter(|v| v.is_finite() && *v > 0.0)
            .ok_or_else(|| AppError::bad_request("max_duration_sec phải là số giây dương."))?;
        // Đo từng file để kiểm tra trim (cùng quy tắc với POST /api/jobs).
        let mut durations: Vec<f64> = Vec::with_capacity(audio_paths.len());
        for (i, p) in audio_paths.iter().enumerate() {
            match crate::ffmpeg::probe(p).await {
                Ok(info) if info.has_audio && info.duration > 0.0 => durations.push(info.duration),
                Ok(_) => {
                    return Err(AppError::bad_request(format!(
                        "File audio thứ {} không chứa stream audio hợp lệ.",
                        i + 1
                    )));
                }
                Err(e) => {
                    return Err(AppError::bad_request(format!(
                        "Không đọc được file audio thứ {}: {e:#}",
                        i + 1
                    )));
                }
            }
        }
        let trims = if trims.is_empty() {
            Vec::new()
        } else {
            crate::ffmpeg::validate_audio_trim(&trims, &durations).map_err(AppError::bad_request)?
        };
        // Nhiều file hoặc có trim → ghép bằng đúng lệnh của job thật
        // (`build_audio_merge_args`), rồi dò im lặng trên bản đã ghép.
        let audio_path = if audio_paths.len() > 1 || !trims.is_empty() {
            let out = tmp_dir.join("audio_merged.m4a");
            let args = crate::ffmpeg::build_audio_merge_args(&audio_paths, &trims, &durations, &out);
            let outcome = crate::ffmpeg::run_ffmpeg(&args, tokio_util::sync::CancellationToken::new(), |_| {})
                .await
                .map_err(|e| AppError::bad_request(format!("Không chạy được ffmpeg ghép audio: {e:#}")))?;
            if !outcome.success {
                return Err(AppError::bad_request(format!(
                    "Ghép audio lỗi: {}",
                    outcome.stderr_tail.join("\n")
                )));
            }
            out
        } else {
            audio_paths[0].clone()
        };
        let info = crate::ffmpeg::probe(&audio_path)
            .await
            .map_err(|e| AppError::bad_request(format!("Không đọc được file audio: {e:#}")))?;
        if !info.has_audio || info.duration <= 0.0 {
            return Err(AppError::bad_request("File không chứa stream audio hợp lệ."));
        }
        let silences = crate::split::detect_silences(&audio_path, &tokio_util::sync::CancellationToken::new())
            .await
            .map_err(|e| AppError::bad_request(format!("Dò im lặng lỗi: {e:#}")))?;
        let plan = crate::split::plan_splits_detailed(info.duration, max_sec, &silences);
        Ok(Json(json!({
            "duration": info.duration,
            "max_duration_sec": max_sec,
            "cuts": plan.cuts,
            "silence_snapped": plan.silence_snapped,
            "parts": plan.parts.iter().map(|(s, e)| json!({"start": s, "end": e})).collect::<Vec<_>>(),
        })))
    }
    .await;
    cleanup_dir(&tmp_dir).await;
    result
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn read_multipart(
    multipart: &mut Multipart,
    job_dir: &std::path::Path,
    video_paths: &mut Vec<PathBuf>,
    video_names: &mut Vec<String>,
    audio_paths: &mut Vec<PathBuf>,
    audio_names: &mut Vec<String>,
    options: &mut Option<JobOptions>,
    uploads: &mut Uploads,
    // C3: các field text phụ (`start_sec`, `preset` của bản xem thử).
    extra: &mut Vec<(String, String)>,
) -> AppResult<()> {
    let mut video_index = 0usize;
    let mut audio_index = 0usize;
    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(crate::bodylimit::multipart_error)?
    {
        match field.name().unwrap_or_default() {
            // Giai đoạn 1 dùng tên "video" — vẫn chấp nhận để tương thích ngược.
            "videos" | "video" => {
                let path = job_dir.join(format!("input_video_{video_index:03}"));
                // C4: giữ lại TÊN GỐC người dùng upload — chế độ ghép đặt tên
                // theo tên file nguồn, không phải đường dẫn server.
                video_names.push(field.file_name().map(str::to_string).unwrap_or_default());
                stream_to_file(&mut field, &path).await?;
                video_paths.push(path);
                video_index += 1;
            }
            "audio" => {
                // Nhiều file audio: giữ đúng thứ tự upload (UI sắp xếp trước),
                // jobs sẽ ghép nối tiếp thành 1 file chung.
                // C4: giữ lại tên gốc (đặt tên theo nguồn ở chế độ ghép).
                audio_names.push(field.file_name().map(str::to_string).unwrap_or_default());
                let path = job_dir.join(format!("input_audio_{audio_index:03}"));
                stream_to_file(&mut field, &path).await?;
                audio_paths.push(path);
                audio_index += 1;
            }
            // Giai đoạn 3: file .srt phụ đề (1 file duy nhất).
            "subtitle" => {
                let path = job_dir.join("input_subtitle.srt");
                stream_to_file(&mut field, &path).await?;
                uploads.subtitle = Some(path);
                // API dự án lấy tên gốc làm nhãn hiển thị (handler khác bỏ qua).
                extra.push((
                    "subtitle_name".to_string(),
                    field.file_name().map(|n| n.to_string()).unwrap_or_default(),
                ));
            }
            // Giai đoạn 3: logo ảnh (PNG/JPG/WEBP — giữ đuôi gốc, ffmpeg sniff).
            "logo" => {
                let orig = field
                    .file_name()
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "logo.png".to_string());
                let ext = orig
                    .rsplit('.')
                    .next()
                    .map(|e| e.to_ascii_lowercase())
                    .filter(|e| ["png", "jpg", "jpeg", "webp", "gif", "bmp"].contains(&e.as_str()))
                    .unwrap_or_else(|| "png".to_string());
                let path = job_dir.join(format!("input_logo.{ext}"));
                stream_to_file(&mut field, &path).await?;
                uploads.logo = Some(path);
                extra.push(("logo_name".to_string(), orig));
            }
            // C2: nhạc nền — đúng 1 file (file thứ 2 → 400). Giữ đuôi gốc
            // (trong danh sách audio phổ biến) cho dễ đọc; ffmpeg sniff nội
            // dung nên đuôi lạ vẫn chạy.
            "bgm" => {
                if uploads.bgm.is_some() {
                    return Err(AppError::bad_request("Chỉ được upload 1 file nhạc nền."));
                }
                let ext = field
                    .file_name()
                    .and_then(|n| n.rsplit('.').next().map(|e| e.to_ascii_lowercase()))
                    .filter(|e| BGM_AUDIO_EXTS.contains(&e.as_str()))
                    .unwrap_or_else(|| "mp3".to_string());
                let path = job_dir.join(format!("input_bgm.{ext}"));
                stream_to_file(&mut field, &path).await?;
                uploads.bgm = Some(path);
                extra.push((
                    "bgm_name".to_string(),
                    field.file_name().map(|n| n.to_string()).unwrap_or_default(),
                ));
            }
            // Giai đoạn 3: font upload — field "font" lặp lại, id lấy từ
            // filename gốc (UI đặt filename = id để đối chiếu FontChoice::Upload).
            "font" => {
                let id = field
                    .file_name()
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| format!("font_{video_index}"));
                let path = job_dir.join(format!("font_{}", sanitize_filename(&id)));
                stream_to_file(&mut field, &path).await?;
                uploads.fonts.insert(id, path);
            }
            // C3: field text phụ của bản xem thử (start_sec, preset).
            // `name` / `remove`: field text của API dự án (project.rs).
            // `callback_url`: F2 — báo khi job kết thúc.
            "start_sec" | "preset" | "name" | "remove" | "callback_url" => {
                let name = field.name().unwrap_or_default().to_string();
                let text = crate::bodylimit::read_text_field(&mut field, &name).await?;
                extra.push((name, text.trim().to_string()));
            }
            "options" => {
                let text = crate::bodylimit::read_text_field(&mut field, "options").await?;
                *options = Some(serde_json::from_str(&text).map_err(|e| {
                    AppError::bad_request(format!("options JSON không hợp lệ: {e}"))
                })?);
            }
            other => {
                // Field lạ: drain để parser multipart không lỗi.
                tracing::debug!("Bỏ qua field multipart lạ: {other}");
                while field
                    .chunk()
                    .await
                    .map_err(crate::bodylimit::multipart_error)?
                    .is_some()
                {}
            }
        }
    }
    Ok(())
}

/// Stream 1 field multipart xuống file theo từng chunk.
pub(crate) async fn stream_to_file(
    field: &mut axum::extract::multipart::Field<'_>,
    path: &std::path::Path,
) -> Result<(), AppError> {
    let mut file = tokio::fs::File::create(path)
        .await
        .map_err(|e| AppError::internal(format!("Không tạo được file tạm: {e}")))?;
    while let Some(chunk) = field
        .chunk()
        .await
        .map_err(crate::bodylimit::multipart_error)?
    {
        file.write_all(&chunk)
            .await
            .map_err(|e| AppError::internal(format!("Ghi file tạm bị lỗi: {e}")))?;
    }
    file.flush()
        .await
        .map_err(|e| AppError::internal(format!("Flush file tạm bị lỗi: {e}")))?;
    Ok(())
}

/// GET /api/jobs/:id — `{status, progress, children[], ...}`.
async fn get_job(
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
async fn download_job(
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
async fn download_child(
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
async fn stream_child(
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
async fn serve_video_range(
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
fn parse_range(h: &str, total: u64) -> Option<(u64, u64)> {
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

// ---------------------------------------------------------------------------
// Kho lưu trữ (library) — ./library/<job_id>/<preset>__<file>.mp4
// ---------------------------------------------------------------------------

/// GET /api/library — liệt kê mọi output đã lưu trong kho (mới nhất trước).
async fn list_library(State(_state): State<AppState>) -> AppResult<Json<serde_json::Value>> {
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
async fn library_stream(
    Path((job, preset)): Path<(String, String)>,
    axum::extract::RawQuery(q): axum::extract::RawQuery,
    req_headers: HeaderMap,
) -> AppResult<Response> {
    serve_library(job, preset, q, true, req_headers).await
}

/// GET /api/library/:job/:preset/download?file=…
async fn library_download(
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
    // A2: chặn path traversal nhưng GIỮ nguyên Unicode (tên file có dấu
    // tiếng Việt phải tra cứu được; sanitize ASCII cũ làm sai tên).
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
async fn library_delete(
    Path((job, preset)): Path<(String, String)>,
    axum::extract::RawQuery(q): axum::extract::RawQuery,
) -> AppResult<Json<serde_json::Value>> {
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

/// Percent-encode tối thiểu cho query string.
fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Decode %XX và '+' trong query string.
fn urldecode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' => match b
                .get(i + 1..i + 3)
                .and_then(|h| std::str::from_utf8(h).ok())
                .and_then(|h| u8::from_str_radix(h, 16).ok())
            {
                Some(v) => {
                    out.push(v);
                    i += 3;
                }
                None => {
                    out.push(b[i]);
                    i += 1;
                }
            },
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// POST /api/jobs/:id/cancel — kill ffmpeg đang chạy + đánh dấu cancelled.
async fn cancel_job(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    let uuid = parse_uuid(&id)?;
    if state.store.cancel(&uuid).await {
        // A3: huỷ xong → xoá ngay thư mục input/trung gian của job (không
        // đợi tắt app) — fail() đã dọn cho job lỗi, đây là nhánh huỷ.
        let dir = job_dir_abs(&uuid);
        if let Err(e) = tokio::fs::remove_dir_all(&dir).await {
            if e.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!(job = %uuid, "Không dọn được job dir sau huỷ: {e}");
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
async fn delete_job(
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
async fn list_queue(State(state): State<AppState>) -> Json<serde_json::Value> {
    let jobs = state.store.queue_snapshot().await;
    Json(json!({ "jobs": jobs, "max_jobs": state.store.max_jobs() }))
}

/// POST /api/queue/cancel-all — huỷ mọi job đang chờ + đang chạy.
async fn cancel_all_jobs(State(state): State<AppState>) -> AppResult<Json<serde_json::Value>> {
    let ids = state.store.active_job_ids().await;
    let mut cancelled = 0usize;
    for id in ids {
        let Ok(uuid) = id.parse::<Uuid>() else { continue };
        if state.store.cancel(&uuid).await {
            // Giống route huỷ 1 job: dọn luôn dir input/trung gian.
            let dir = job_dir_abs(&uuid);
            if let Err(e) = tokio::fs::remove_dir_all(&dir).await {
                if e.kind() != std::io::ErrorKind::NotFound {
                    tracing::warn!(job = %uuid, "Không dọn được job dir sau huỷ tất cả: {e}");
                }
            }
            cancelled += 1;
        }
    }
    Ok(Json(json!({ "cancelled": cancelled })))
}

/// POST /api/jobs/{id}/retry — chạy lại job lỗi bằng đúng input đã upload
/// (input còn nguyên trong job dir; `fail()` không dọn dir khi job có retry).
async fn retry_job(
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

/// C4: nhân bản input của job đầu sang dir của job anh em bằng hard-link
/// (cùng filesystem → không tốn thêm dung lượng; không link được thì copy).
/// Trả về uploads đã trỏ vào dir mới. Thuần IO, không đụng logic job.
async fn clone_inputs(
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
            tracing::warn!("Không xoá được thư mục {dir:?}: {e}");
        }
    }
}

fn parse_uuid(id: &str) -> AppResult<Uuid> {
    id.parse::<Uuid>()
        .map_err(|_| AppError::bad_request("job_id không hợp lệ."))
}

/// Làm sạch tên file upload để làm tên file trên đĩa: chỉ giữ chữ/số/dấu gạch.
fn sanitize_filename(name: &str) -> String {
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

/// C3: các hàm thuần của route bản xem thử.
#[cfg(test)]
mod preview_route_tests {
    use super::*;

    fn registry() -> Registry {
        Registry::load(None)
    }

    fn opts(presets: &[&str]) -> JobOptions {
        // `PresetChoice` là object `{id, custom_width, custom_height}` trong JSON.
        let ids: Vec<String> = presets.iter().map(|s| format!("{{\"id\":\"{}\"}}", s)).collect();
        serde_json::from_str(&format!("{{\"presets\":[{}]}}", ids.join(","))).unwrap()
    }

    #[test]
    fn start_sec_rong_la_khong_va_tu_choi_gia_tri_la() {
        assert_eq!(parse_start_sec("").unwrap(), 0.0);
        assert_eq!(parse_start_sec("  ").unwrap(), 0.0);
        assert!((parse_start_sec(" 45.5 ").unwrap() - 45.5).abs() < 1e-9);
        assert_eq!(parse_start_sec("120").unwrap(), 120.0);
        assert_eq!(parse_start_sec("0").unwrap(), 0.0);
        for bad in ["abc", "-3", "inf", "NaN", "1e999"] {
            assert!(parse_start_sec(bad).is_err(), "{bad} phải bị từ chối");
        }
    }

    /// Bỏ trống → preset video đầu tiên; ghi rõ thì lấy đúng; "Tách âm thanh" → 400.
    #[test]
    fn preview_target_chon_preset_video() {
        let reg = registry();
        let o = opts(&["audio_only", "tiktok_9x16"]);
        let t = preview_target(&reg, &o, None).unwrap();
        assert_eq!(t.preset_id, "tiktok_9x16");
        assert!(t.width.is_some() && t.height.is_some());
        assert_eq!(preview_target(&reg, &o, Some(" tiktok_9x16 ")).unwrap().preset_id, "tiktok_9x16");
        // Ghi rõ "Tách âm thanh" → không có video để xem thử.
        let err = preview_target(&reg, &o, Some("audio_only")).unwrap_err().to_string();
        assert!(err.contains("không có video để xem thử"), "{err}");
        // Id không có trong danh sách xuất → 400.
        let err = preview_target(&reg, &o, Some("khong_co")).unwrap_err().to_string();
        assert!(err.contains("không có trong danh sách xuất"), "{err}");
        // Chỉ chọn "Tách âm thanh" → không xem thử được.
        assert!(preview_target(&reg, &opts(&["audio_only"]), None).is_err());
        assert!(preview_target(&reg, &opts(&[]), None).is_err());
    }

    /// Custom size: resolve target đúng theo kích thước người dùng nhập.
    #[test]
    fn preview_target_custom_size() {
        let reg = registry();
        let o: JobOptions = serde_json::from_str(
            r#"{"presets":[{"id":"custom","custom_width":1234,"custom_height":5678}]}"#,
        )
        .unwrap();
        let t = preview_target(&reg, &o, None).unwrap();
        assert_eq!((t.preset_id.as_str(), t.width, t.height), ("custom_1234x5678", Some(1234), Some(5678)));
    }
}

#[cfg(test)]
mod range_tests {
    use super::parse_range;

    #[test]
    fn range_binh_thuong() {
        assert_eq!(parse_range("bytes=0-499", 1000), Some((0, 499)));
        assert_eq!(parse_range("bytes=500-", 1000), Some((500, 999)));
        assert_eq!(parse_range("bytes=0-0", 1000), Some((0, 0)));
    }

    #[test]
    fn range_suffix() {
        // 500 byte cuối của file 1000: [500, 999].
        assert_eq!(parse_range("bytes=-500", 1000), Some((500, 999)));
        // suffix lớn hơn file → cả file.
        assert_eq!(parse_range("bytes=-2000", 1000), None);
        assert_eq!(parse_range("bytes=-0", 1000), None);
        // suffix đúng bằng file.
        assert_eq!(parse_range("bytes=-1000", 1000), Some((0, 999)));
    }

    #[test]
    fn range_bien_gioi() {
        // end vượt total → kẹp về total-1.
        assert_eq!(parse_range("bytes=0-99999", 1000), Some((0, 999)));
        // start vượt total → None (416).
        assert_eq!(parse_range("bytes=1000-", 1000), None);
        assert_eq!(parse_range("bytes=2000-3000", 1000), None);
        // start > end.
        assert_eq!(parse_range("bytes=600-500", 1000), None);
        // thiếu prefix / rác.
        assert_eq!(parse_range("items=0-5", 1000), None);
        assert_eq!(parse_range("bytes=abc", 1000), None);
        // khoảng trắng quanh (curl/ffmpeg hay gửi).
        assert_eq!(parse_range(" bytes=0-499 ", 1000), Some((0, 499)));
    }
}
