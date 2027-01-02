//! API `/api/projects` — kho dự án trên server (nguyên văn từ `project.rs`).


use std::path::{Path, PathBuf};

use serde::{Serialize};
use serde_json::Value;

use crate::jobs::{JobRequest};

use axum::body::Body;
use axum::extract::{Multipart, Path as AxumPath, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;
use tokio_util::io::ReaderStream;

use crate::error::{AppError, AppResult};

use crate::project::{
    InputFile,
    MAX_PROJECTS,
    MEDIA_DIR,
    PROJECTS_LOCK,
    PROJECT_FILE,
    Project,
    ProjectInputs,
    StoredProject,
    check_capacity,
    delete_stored,
    dir_bytes,
    escapes_root,
    free_slug,
    is_safe_media_name,
    list_stored,
    parse_projects_max_gb,
    projects_dir,
    projects_max_gb,
    read_stored,
    valid_slug,
    validate_name,
    write_project_file,
};

use super::{
    AppState,
    append_list,
    check_incoming,
    commit_update,
    enqueue_export,
    media_bytes,
    media_file_of,
    new_roles,
    read_incoming,
    remove_dir_quiet,
    remove_target,
    set_role,
    take_role,
};

// ---------------------------------------------------------------------------
// API HTTP: /api/projects — kho dự án trên server
// ---------------------------------------------------------------------------
//
// `POST /api/jobs` và các API dự án nhận cùng một kiểu multipart (cùng hàm
// `routes::read_multipart`), khác nhau ở chỗ file đích: job xếp file vào thư
// mục job rồi xoá khi xong, dự án chép file vào `media/` với tên theo vai trò
// (`video_000.mp4`, `audio_001.mp3`, `bgm.mp3`, `subtitle.srt`, `logo.png`,
// `font.<ext>`) và giữ lại để mở lại dự án sau này.

/// Một file trong `media/` kèm URL để UI tải lại khi mở dự án.
#[derive(Debug, Clone, Serialize)]
pub struct MediaFile {
    /// `videos` | `audios` | `bgm` | `subtitle` | `logo` | `font` |
    /// `part_title_image` (ảnh thẻ dùng chung) | `part_images` (ảnh thẻ riêng
    /// từng phần, `index` = số phần).
    pub role: &'static str,
    /// Thứ tự trong vai trò (từ 0); vai trò một file → 0.
    pub index: usize,
    /// Tên hiển thị (tên file gốc lúc upload).
    pub label: String,
    /// Tên file trong `media/`.
    pub media: String,
    /// URL tải file: `/api/projects/<slug>/media/<tên file>`.
    pub url: String,
    pub bytes: u64,
}

/// Nội dung `GET /api/projects/{slug}`: project.json + danh sách file + kết
/// quả kiểm tra file còn đủ không.
#[derive(Debug, Serialize)]
pub struct ProjectDetail {
    pub slug: String,
    pub version: u32,
    pub name: String,
    pub created_at: String,
    pub updated_at: String,
    pub inputs: ProjectInputs,
    /// Tuỳ chọn render (đúng `JobOptions`, kèm `output_name` nếu có tên).
    pub options: Value,
    pub outputs: Option<String>,
    /// Tổng dung lượng thư mục dự án (`project.json` + `media/`), byte.
    pub bytes: u64,
    pub files: Vec<MediaFile>,
    /// Lỗi chặn việc render (thiếu file…).
    pub errors: Vec<String>,
    /// Cảnh báo không chặn (đường dẫn tuyệt đối…).
    pub warnings: Vec<String>,
}

/// Dựng chi tiết một dự án trong kho (kèm kiểm tra file).
pub fn project_detail(root: &Path, stored: &StoredProject) -> ProjectDetail {
    let dir = root.join(&stored.slug);
    let issues = stored.doc.validate(&dir);
    let mut files: Vec<MediaFile> = Vec::new();
    let mut push = |role: &'static str, index: usize, f: &InputFile| {
        let media = Path::new(&f.path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        files.push(MediaFile {
            role,
            index,
            label: f.display_name().to_string(),
            url: format!("/api/projects/{}/media/{media}", stored.slug),
            bytes: media_file_of(&dir, f).and_then(|p| std::fs::metadata(p).ok()).map_or(0, |m| m.len()),
            media,
        });
    };
    for (i, f) in stored.doc.inputs.videos.iter().enumerate() {
        push("videos", i, f);
    }
    for (i, f) in stored.doc.inputs.audios.iter().enumerate() {
        push("audios", i, f);
    }
    for (role, slot) in [("bgm", &stored.doc.inputs.bgm), ("subtitle", &stored.doc.inputs.subtitle), ("logo", &stored.doc.inputs.logo), ("font", &stored.doc.inputs.font)] {
        if let Some(f) = slot {
            push(role, 0, f);
        }
    }
    // K5: ảnh thẻ tiêu đề (dùng chung + riêng từng phần) cũng nằm trong `files`
    // để mở lại dự án trên web nạp lại đủ ảnh — trước đây chỉ có trong `inputs`.
    if let Some(f) = &stored.doc.inputs.part_title_image {
        push("part_title_image", 0, f);
    }
    for (key, f) in &stored.doc.inputs.part_images {
        let index = key.strip_prefix("part_image_").and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
        push("part_images", index, f);
    }
    ProjectDetail {
        slug: stored.slug.clone(),
        version: stored.doc.version,
        name: stored.doc.name.clone(),
        created_at: stored.doc.created_at.clone(),
        updated_at: stored.doc.updated_at.clone(),
        inputs: stored.doc.inputs.clone(),
        options: stored.doc.to_value()["options"].clone(),
        outputs: stored.doc.outputs.clone(),
        bytes: stored.bytes,
        files,
        errors: issues.errors,
        warnings: issues.warnings,
    }
}

/// GET /api/projects — danh sách dự án (sửa gần nhất trước) + giới hạn kho.
pub async fn list_projects() -> AppResult<Json<Value>> {
    let root = projects_dir();
    let (items, mut warnings) = list_stored(&root);
    let (max_gb, env_warning) =
        parse_projects_max_gb(std::env::var("RVM_PROJECTS_MAX_GB").ok().as_deref());
    warnings.extend(env_warning);
    let used_bytes: u64 = items.iter().map(|p| p.bytes).sum();
    Ok(Json(json!({
        "projects": items.iter().map(project_summary).collect::<Vec<_>>(),
        "max_projects": MAX_PROJECTS,
        "max_gb": max_gb,
        "used_bytes": used_bytes,
        "warnings": warnings,
    })))
}

/// Một dòng của `GET /api/projects` (không kèm options — lấy khi mở dự án).
fn project_summary(p: &StoredProject) -> Value {
    json!({
        "slug": p.slug,
        "name": p.doc.name,
        "created_at": p.doc.created_at,
        "updated_at": p.doc.updated_at,
        "bytes": p.bytes,
        "videos": p.doc.inputs.videos.len(),
        "audios": p.doc.inputs.audios.len(),
        "bgm": p.doc.inputs.bgm.is_some(),
        "subtitle": p.doc.inputs.subtitle.is_some(),
        "logo": p.doc.inputs.logo.is_some(),
        "font": p.doc.inputs.font.is_some(),
    })
}

/// GET /api/projects/{slug} — project.json + danh sách file (kèm URL tải) +
/// kết quả kiểm tra file còn đủ để render không.
pub async fn get_project(AxumPath(slug): AxumPath<String>) -> AppResult<Json<ProjectDetail>> {
    let root = projects_dir();
    let stored = read_stored(&root, &slug).map_err(AppError::not_found)?;
    Ok(Json(project_detail(&root, &stored)))
}

/// Đọc + kiểm tra một request tạo dự án; file đã nằm trong `media` (thư mục
/// tạm) với tên theo vai trò.
async fn build_new(multipart: &mut Multipart, media: &Path) -> AppResult<Project> {
    let inc = read_incoming(multipart, media).await?;
    let name = validate_name(&inc.name.clone().unwrap_or_default()).map_err(AppError::bad_request)?;
    let options = inc
        .options
        .clone()
        .ok_or_else(|| AppError::bad_request("Thiếu options JSON (presets, fit_mode, ...)"))?;
    let options = check_incoming(&inc.req, options).await?;
    let mut doc = Project::new(&name);
    doc.inputs = inc.inputs;
    doc.options = options;
    Ok(doc)
}

/// POST /api/projects — lưu một lần xuất thành dự án. Multipart nhận đúng các
/// field của `POST /api/jobs` (`videos`, `audio`, `subtitle`, `logo`, `bgm`,
/// `font`, `options`) thêm field text `name`. File được chép vào
/// `<data>/projects/<slug>/media/` với tên theo vai trò; `project.json` ghi
/// lại toàn bộ tuỳ chọn. Đủ 50 dự án → 409 `conflict`, vượt
/// `RVM_PROJECTS_MAX_GB` → 507 `disk_full`, kèm thông điệp rõ ràng; không bao
/// giờ tự xoá dự án nào.
pub async fn create_project(
    mut multipart: Multipart,
) -> AppResult<(StatusCode, Json<ProjectDetail>)> {
    let root = projects_dir();
    // Khoá quanh cả lượt nhận file: kiểm tra giới hạn rồi ghi phải liền nhau.
    let _guard = PROJECTS_LOCK.lock().await;
    tokio::fs::create_dir_all(&root)
        .await
        .map_err(|e| AppError::internal(format!("Không tạo được thư mục kho dự án: {e}")))?;
    let max_gb = projects_max_gb();
    // Đủ số dự án → từ chối ngay (409), trước khi nhận hàng trăm MB file.
    check_capacity(&root, max_gb, 0)?;

    // Nhận file vào thư mục tạm (tên bắt đầu bằng dấu chấm nên không nằm trong
    // danh sách dự án); chỉ khi mọi bước qua hết mới đổi tên thành `<slug>`.
    let staging = root.join(format!(".incoming-{}", uuid::Uuid::new_v4().simple()));
    let media = staging.join(MEDIA_DIR);
    let built = build_new(&mut multipart, &media).await;
    let doc = match built {
        Ok(doc) => doc,
        Err(e) => {
            remove_dir_quiet(&staging).await;
            return Err(e);
        }
    };
    if let Err(e) = check_capacity(&root, max_gb, dir_bytes(&staging)) {
        remove_dir_quiet(&staging).await;
        return Err(e.into());
    }
    let slug = free_slug(&root, &doc.name);
    // Ghi + fsync rồi mới đổi tên thư mục staging thành slug: dự án chỉ xuất
    // hiện trong kho khi project.json đã xuống đĩa trọn vẹn.
    // Ghi JSON rồi đổi tên thư mục = một lượt nguyên vẹn: không bao giờ có dự án
    // nửa vời. Lỗi ở bước nào cũng dọn thư mục tạm (hết đĩa lúc ghi JSON, đĩa
    // không cho đổi tên…) — file đã nhận không thành rác vô hình trong kho.
    let committed = write_project_file(&staging.join(PROJECT_FILE), &doc)
        .map_err(|e| AppError::internal(format!("Không ghi được {PROJECT_FILE}: {e}")))
        .and_then(|_| {
            std::fs::rename(&staging, root.join(&slug)).map_err(|e| AppError::internal(format!("Không lưu được dự án: {e}")))
        });
    if let Err(e) = committed {
        remove_dir_quiet(&staging).await;
        return Err(e);
    }
    let stored = read_stored(&root, &slug).map_err(AppError::internal)?;
    Ok((StatusCode::CREATED, Json(project_detail(&root, &stored))))
}

/// Kết quả áp một PUT lên project.json (chưa ghi xuống đĩa).
struct Edit {
    doc: Project,
    /// File cũ bị gỡ (do `remove`, hoặc do vai trò có file mới thay thế) —
    /// chỉ xoá sau khi mọi kiểm tra (kể cả giới hạn kho) đã qua.
    old_files: Vec<InputFile>,
    /// File mới của lần PUT này (đang nằm trong thư mục tạm) — chỉ những file
    /// này mới được chuyển vào `media/`.
    fresh: Vec<InputFile>,
}

/// Request để kiểm tra dự án SAU khi áp PUT: file cũ còn giữ nằm trong `media/`
/// của dự án, file mới (`fresh`, cùng tên file) nằm trong thư mục tạm `media` —
/// kể cả khi tên trùng với file cũ bị thay (vd `bgm.mp3` mới thay `bgm.mp3` cũ).
pub(super) fn merged_request(doc: &Project, dir: &Path, media: &Path, fresh: &[InputFile]) -> JobRequest {
    let mut req = doc.to_job_request(dir);
    let resolve = |p: &PathBuf| -> PathBuf {
        let is_fresh = |rel: &Path| fresh.iter().any(|f| Path::new(&f.path) == rel);
        match p.strip_prefix(dir).ok().filter(|rel| is_fresh(rel)) {
            Some(rel) => {
                let staged = media.join(rel.file_name().unwrap_or_default());
                if staged.is_file() { staged } else { p.clone() }
            }
            None => p.clone(),
        }
    };
    for p in req.video_paths.iter_mut().chain(&mut req.audio_paths) {
        *p = resolve(p);
    }
    for p in req.uploads.paths_mut() {
        *p = resolve(p);
    }
    req
}

/// Áp nội dung PUT lên `doc`: `remove` → file mới (danh sách thì thêm vào
/// sau, vai trò một file thì thay thế) → `options` → `name`. Chỉ kiểm tra,
/// chưa xoá/ghi gì. Mọi thay đổi về file hay options đều được kiểm tra lại
/// theo quy tắc của `POST /api/jobs` nên dự án không bao giờ rơi về trạng thái
/// không xuất được (mất hết audio, trim trỏ file đã gỡ…).
async fn apply_update(
    dir: &Path,
    mut doc: Project,
    multipart: &mut Multipart,
    media: &Path,
) -> AppResult<Edit> {
    let inc = read_incoming(multipart, media).await?;
    let mut old_files: Vec<InputFile> = Vec::new();
    let mut fresh: Vec<InputFile> = Vec::new();
    let mut changed = false;

    for target in &inc.remove {
        let taken = remove_target(&mut doc.inputs, &mut doc.options, target).map_err(AppError::bad_request)?;
        old_files.extend(taken);
        changed = true;
    }
    for (role, files) in new_roles(&inc.inputs) {
        match role {
            "videos" => fresh.extend(append_list(media, &mut doc.inputs.videos, files, "video_").map_err(AppError::internal)?),
            "audios" => fresh.extend(append_list(media, &mut doc.inputs.audios, files, "audio_").map_err(AppError::internal)?),
            _ => {
                old_files.extend(take_role(&mut doc.inputs, role));
                set_role(&mut doc.inputs, role, files.clone());
                fresh.extend(files);
            }
        }
        changed = true;
    }
    for (key, file) in &inc.inputs.part_images {
        old_files.extend(doc.inputs.part_images.insert(key.clone(), file.clone()));
        fresh.push(file.clone());
        changed = true;
    }
    if changed || inc.options.is_some() {
        let req = merged_request(&doc, dir, media, &fresh);
        let options = inc.options.clone().unwrap_or_else(|| doc.options.clone());
        doc.options = check_incoming(&req, options).await?;
        changed = true;
    }
    if let Some(name) = &inc.name {
        let name = validate_name(name).map_err(AppError::bad_request)?;
        if name != doc.name {
            doc.name = name;
            changed = true;
        }
    }
    if changed {
        doc.touch();
    }
    Ok(Edit { doc, old_files, fresh })
}

/// PUT /api/projects/{slug} — sửa dự án. Multipart cùng kiểu với POST nhưng
/// mọi phần đều tuỳ chọn: file theo vai trò (`videos`/`audio` → THÊM vào sau
/// file cũ; `bgm`/`subtitle`/`logo`/`font` → thay file cũ), `options` (ghi
/// đè), `name` (đổi tên), `remove=bgm,media/audio_001.wav` (gỡ cả vai trò
/// hoặc đúng một file). Lỗi bất kỳ → dự án giữ nguyên.
pub async fn update_project(
    AxumPath(slug): AxumPath<String>,
    mut multipart: Multipart,
) -> AppResult<Json<ProjectDetail>> {
    let root = projects_dir();
    let _guard = PROJECTS_LOCK.lock().await;
    let stored = read_stored(&root, &slug).map_err(AppError::not_found)?;
    let dir = root.join(&slug);
    let max_gb = projects_max_gb();

    let staging = root.join(format!(".incoming-{}", uuid::Uuid::new_v4().simple()));
    let media = staging.join(MEDIA_DIR);
    let edit = match apply_update(&dir, stored.doc, &mut multipart, &media).await {
        Ok(edit) => edit,
        Err(e) => {
            remove_dir_quiet(&staging).await;
            return Err(e);
        }
    };
    let added = dir_bytes(&staging);
    let freed = media_bytes(&dir, &edit.old_files);
    // Hết chỗ → từ chối (507), file cũ giữ nguyên (chưa xoá gì).
    if let Err(e) = check_capacity(&root, max_gb, added.saturating_sub(freed)) {
        remove_dir_quiet(&staging).await;
        return Err(e.into());
    }
    let mut edit = edit;
    // Điểm commit là lượt ghi project.json: lỗi đĩa (kể cả hết chỗ ở phút
    // cuối) → lăn ngược, dự án giữ nguyên bộ file cũ.
    if let Err(e) = commit_update(&root, &slug, &staging, &dir, &mut edit.doc, &edit.old_files, &edit.fresh) {
        remove_dir_quiet(&staging).await;
        let disk_full = e.is_disk_full();
        let message = if disk_full {
            format!("{} — ổ đĩa đầy, dự án giữ nguyên như trước. Hãy dọn chỗ rồi lưu lại.", e.message)
        } else {
            e.message
        };
        return Err(if disk_full { AppError::disk_full(message) } else { AppError::internal(message) });
    }
    remove_dir_quiet(&staging).await;
    let stored = read_stored(&root, &slug).map_err(AppError::internal)?;
    Ok(Json(project_detail(&root, &stored)))
}

/// DELETE /api/projects/{slug} — xoá dự án (project.json + media/). Job đang
/// render không bị ảnh hưởng (job làm việc trên bản chép riêng).
pub async fn delete_project(AxumPath(slug): AxumPath<String>) -> AppResult<Json<Value>> {
    let root = projects_dir();
    let _guard = PROJECTS_LOCK.lock().await;
    delete_stored(&root, &slug).map_err(AppError::not_found)?;
    Ok(Json(json!({ "ok": true, "slug": slug })))
}

/// POST /api/projects/{slug}/render — dựng đầu vào từ project.json rồi đi
/// đúng đường của `POST /api/jobs` (kiểm tra → preset → xếp hàng); response
/// giống `POST /api/jobs` thêm khoá `project`. Output vào kho video như thường.
pub async fn render_project(
    State(state): State<AppState>,
    AxumPath(slug): AxumPath<String>,
) -> AppResult<Json<Value>> {
    render_stored(&state, &slug, None).await
}

/// Đường render chung của một dự án đã lưu (dùng cho `/render` của một dự án
/// và cho lô `/api/batches`): kiểm tra đủ file → dựng đầu vào từ project.json
/// (có thể ghi đè preset bằng `presets`) → đúng đường của `POST /api/jobs`.
/// Phản hồi giống `POST /api/jobs` thêm khoá `project`.
pub async fn render_stored(
    state: &AppState,
    slug: &str,
    presets: Option<&[String]>,
) -> AppResult<Json<Value>> {
    let root = projects_dir();
    let stored = read_stored(&root, slug).map_err(AppError::not_found)?;
    let dir = root.join(slug);
    let issues = stored.doc.validate(&dir);
    if !issues.is_ok() {
        return Err(AppError::bad_request(format!(
            "Dự án thiếu file, không xuất được:\n{}",
            issues.errors.join("\n")
        )));
    }
    let mut req = stored.doc.to_job_request(&dir);
    if let Some(ids) = presets {
        crate::cli::override_presets(&mut req.options, ids);
    }
    let job_id = uuid::Uuid::new_v4();
    let Json(mut resp) = enqueue_export(state, job_id, &req).await?;
    resp["project"] = json!(slug);
    Ok(Json(resp))
}

/// MIME theo đuôi file cho `GET .../media/{file}`. Loại có thể mang script
/// (svg, html…) hoặc đuôi lạ → tải về dưới dạng octet-stream, không bao giờ
/// render inline.
pub(super) fn media_mime(name: &str) -> (&'static str, bool) {
    let ext = name.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
    match ext.as_str() {
        "mp4" | "m4v" | "mov" => ("video/mp4", false),
        "webm" => ("video/webm", false),
        "mkv" => ("video/x-matroska", false),
        "avi" => ("video/x-msvideo", false),
        "mp3" => ("audio/mpeg", false),
        "m4a" | "aac" => ("audio/mp4", false),
        "wav" => ("audio/wav", false),
        "ogg" | "oga" | "opus" => ("audio/ogg", false),
        "flac" => ("audio/flac", false),
        "srt" => ("application/x-subrip", false),
        "vtt" => ("text/vtt", false),
        "png" => ("image/png", false),
        "jpg" | "jpeg" => ("image/jpeg", false),
        "webp" => ("image/webp", false),
        "gif" => ("image/gif", false),
        "bmp" => ("image/bmp", false),
        "ttf" => ("font/ttf", false),
        "otf" => ("font/otf", false),
        "woff" => ("font/woff", false),
        "woff2" => ("font/woff2", false),
        _ => ("application/octet-stream", true),
    }
}

/// GET /api/projects/{slug}/media/{file} — tải một file đầu vào của dự án
/// (UI dùng để khôi phục file khi mở dự án). Chỉ nhận tên file an toàn và
/// nằm thật trong `media/` của dự án.
pub async fn project_media(AxumPath((slug, file)): AxumPath<(String, String)>) -> AppResult<Response> {
    let missing = || AppError::not_found("Không tìm thấy file.");
    if !valid_slug(&slug) || !is_safe_media_name(&file) {
        return Err(missing());
    }
    let dir = projects_dir().join(&slug);
    let path = dir.join(MEDIA_DIR).join(&file);
    let meta = tokio::fs::metadata(&path).await.map_err(|_| missing())?;
    // Symlink trong media trỏ ra ngoài dự án → coi như không có.
    if !meta.is_file() || escapes_root(&dir, &path) {
        return Err(missing());
    }
    let (mime, download) = media_mime(&file);
    let handle = tokio::fs::File::open(&path).await.map_err(|_| missing())?;
    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(meta.len()));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    if download {
        if let Ok(v) = HeaderValue::from_str(&crate::naming::content_disposition(true, &file)) {
            headers.insert(header::CONTENT_DISPOSITION, v);
        }
    }
    Ok((headers, Body::from_stream(ReaderStream::new(handle))).into_response())
}
