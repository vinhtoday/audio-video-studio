//! API `/api/templates` (Template kênh): liệt kê, đọc/ghi/xoá kèm multipart,
//! logo và font của template.


use std::path::PathBuf;

use axum::extract::{Multipart, Path, State};
use axum::http::{HeaderMap, header};
use axum::response::{IntoResponse, Response};

use axum::{Json};
use serde_json::json;

use uuid::Uuid;

use crate::error::{AppError, AppResult};

use super::{AppState, cleanup_dir, stream_to_file};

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
pub(super) async fn list_templates(State(state): State<AppState>) -> AppResult<Json<serde_json::Value>> {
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
pub(super) async fn get_template(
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
                tracing::debug!(target: "radio_video_merger::routes", "Bỏ qua field multipart lạ khi lưu template: {other}");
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
pub(super) async fn put_template(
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
    tracing::info!(target: "radio_video_merger::routes", slug = %slug, "Đã lưu template kênh \"{}\"", file.name);
    Ok(file.detail(slug, dir))
}

/// DELETE /api/templates/{slug} — xoá cả thư mục (json + logo + font).
pub(super) async fn delete_template(Path(slug): Path<String>) -> AppResult<Json<serde_json::Value>> {
    let dir = crate::templates::template_dir(&slug).map_err(AppError::bad_request)?;
    if !dir.is_dir() {
        return Err(AppError::not_found(format!("Không tìm thấy template \"{slug}\".")));
    }
    tokio::fs::remove_dir_all(&dir)
        .await
        .map_err(|e| AppError::internal(format!("Không xoá được template: {e}")))?;
    tracing::info!(target: "radio_video_merger::routes", slug = %slug, "Đã xoá template kênh");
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
pub(super) async fn template_logo(State(state): State<AppState>, Path(slug): Path<String>) -> AppResult<Response> {
    let (dir, _) = load_template(&state, &slug).await?;
    let bytes = tokio::fs::read(dir.join(crate::templates::LOGO_FILE))
        .await
        .map_err(|_| AppError::not_found("Template này không có logo."))?;
    let mime = sniff_image_mime(&bytes[..bytes.len().min(16)]);
    Ok(bytes_response(bytes, mime, None))
}

/// GET /api/templates/{slug}/font — file font của template (tải về với tên gốc).
pub(super) async fn template_font(State(state): State<AppState>, Path(slug): Path<String>) -> AppResult<Response> {
    let (dir, file) = load_template(&state, &slug).await?;
    let bytes = tokio::fs::read(dir.join(crate::templates::FONT_FILE))
        .await
        .map_err(|_| AppError::not_found("Template này không có font."))?;
    let name = file.font_name.unwrap_or_else(|| crate::templates::FONT_FILE.to_string());
    Ok(bytes_response(bytes, "application/octet-stream", Some(&name)))
}
