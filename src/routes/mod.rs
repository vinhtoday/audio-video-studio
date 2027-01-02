//! Định nghĩa routes và các handler HTTP (giai đoạn 2).

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Path};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Router};

use crate::control;
use crate::jobs::{JobStore};
use crate::presets::{Registry};

use crate::storage::SettingsStore;
use crate::assets;

/// F-refactor: phục vụ tài nguyên tĩnh từ bảng nhúng trong binary — MIME
/// đúng bảng, `Cache-Control` + `ETag` theo hash nội dung (fnv1a-64), hỗ trợ
/// `If-None-Match` → 304. Không đụng đĩa lúc chạy (chép exe đi đâu cũng được).
pub(super) async fn serve_static(Path(path): Path<String>, headers: HeaderMap) -> Response {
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

/// K3: trần upload tổng của multipart (`RVM_MAX_UPLOAD_GB`, mặc định 8 GB,
/// kẹp 1–512) — đọc lúc dựng router nên đổi bằng biến môi trường không cần
/// build lại. Vượt trần → 413 với thông báo rõ (xem bodylimit.rs).
pub(crate) fn max_upload_bytes() -> usize {
    let gb: u64 = std::env::var("RVM_MAX_UPLOAD_GB")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(8);
    gb.clamp(1, 512) as usize * 1024 * 1024 * 1024
}
/// Quy tắc số lượng file (F2: nêu ở `/api/capabilities` để ứng dụng gọi API
/// tự kiểm tra trước khi upload).
pub(crate) const MAX_AUDIO_FILES: usize = 16;
/// K3: trần số file video mỗi request (chống phình bộ nhớ / ffprobe hàng loạt).
pub(crate) const MAX_VIDEO_FILES: usize = 32;
pub(crate) const MAX_PRESETS: usize = 8;
pub(crate) const MAX_CUTS_PER_PRESET: usize = 200;

/// C2: đuôi file nhạc nền được giữ nguyên tên (ffmpeg đọc theo nội dung nên
/// danh sách này chỉ để đặt tên file tạm cho dễ đọc).
pub(super) const BGM_AUDIO_EXTS: [&str; 10] = ["mp3", "wav", "m4a", "aac", "ogg", "oga", "opus", "flac", "wma", "aiff"];

#[derive(Clone)]
pub struct AppState {
    pub store: JobStore,
    pub registry: Registry,
    /// A3: giới hạn lưu trữ kho video (settings.json + env override).
    pub settings: SettingsStore,
    /// K5: lô dự án (Batch Dashboard) — persist trong `<data>/batches.json`.
    pub batches: crate::batch::BatchRegistry,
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
        // K3: tiếp tục các phần chưa xong của job bị huỷ/lỗi.
        .route("/api/jobs/{id}/resume", post(resume_job))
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
        // K2: tier / số phút tuỳ chỉnh giới hạn theo từng nền tảng.
        .route("/api/preset-limits", get(get_preset_limits).put(put_preset_limits))
        // K3: tốc độ render đã đo — hộp ước tính trước khi xuất.
        .route("/api/render-stats", get(get_render_stats))
        // K3: phép đo nhanh 3 giây khi chưa có số đo (job đầu tiên).
        .route("/api/render-stats/probe", post(post_render_stats_probe))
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
        // K5: lô dự án — chọn nhiều dự án, theo dõi tiến độ trực tiếp, huỷ / tiếp tục.
        .route(
            "/api/batches",
            get(batches::list_batches).post(batches::create_batch).layer(DefaultBodyLimit::max(crate::bodylimit::MAX_JSON_BODY_BYTES)),
        )
        .route("/api/batches/{id}", get(batches::get_batch).delete(batches::delete_batch))
        .route("/api/batches/{id}/cancel", post(batches::cancel_batch))
        .route("/api/batches/{id}/resume", post(batches::resume_batch))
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
        .layer(DefaultBodyLimit::max(max_upload_bytes()))
        // K3: chặn SỚM request lớn hơn trần upload / đĩa trống (trước khi
        // body được stream xuống đĩa) — xem bodylimit::upload_guard.
        .layer(axum::middleware::from_fn(crate::bodylimit::upload_guard))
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

mod asr;
mod batches;
mod jobs;
mod library;
mod misc;
mod project_inputs;
mod projects;
mod settings;
mod staging;
mod templates;
mod validate;

#[cfg(test)]
mod jobs_tests;

#[cfg(test)]
mod preview_tests;

#[cfg(test)]
mod projects_tests;

use settings::{
    list_presets, list_fonts, get_settings, put_settings, get_preset_limits, put_preset_limits,
    get_render_stats, post_render_stats_probe, cleanup_library,
};
use misc::{
    preview_output_names,
    name_tokens,
    create_preview,
    audio_silence,
    split_preview,
    urlencode,
    urldecode,
};
use templates::{list_templates, get_template, put_template, delete_template, template_logo, template_font};
use jobs::{
    create_job,
    get_job,
    download_job,
    download_child,
    stream_child,
    serve_video_range,
    cancel_job,
    delete_job,
    list_queue,
    cancel_all_jobs,
    retry_job,
    resume_job,
    clone_inputs,
    sanitize_filename,
};
#[allow(unused_imports)]
pub(crate) use validate::{CheckedRequest, check_inputs};
pub(crate) use validate::{
    check_request,
    check_disk_space,
    estimate_disk_need,
    ExportPlan,
    plan_export,
    estimate_export,
    Validated,
    validate_job_options,
};
use validate::{VariantPlan, resolve_encoder, list_encoders};
pub(crate) use staging::{spawn_export, enqueue_export, read_multipart, stream_to_file};
#[cfg(test)]
use misc::{parse_start_sec, preview_target};
#[cfg(test)]
use jobs::parse_range;
use library::{list_library, library_stream, library_download, library_delete};
pub(crate) use jobs::cleanup_dir;
#[cfg(test)]
use project_inputs::{
    extra_text, parse_remove, rename_list, rename_one, remove_media_files, CommitStep, commit_update_with,
    free_media_name, is_managed_media_name, referenced_media_names, simulated_crash, sweep_orphan_media,
};
#[cfg(test)]
use crate::project::{read_stored, write_stored};
use project_inputs::{
    remove_target,
    append_list,
    read_incoming,
    check_incoming,
    new_roles,
    take_role,
    set_role,
    media_file_of,
    media_bytes,
    remove_dir_quiet,
    commit_update,
};
/// Dọn file mồ côi trong `media/` của mọi dự án — gọi lúc khởi động.
pub(crate) use project_inputs::sweep_all_projects;
pub(crate) use project_inputs::sweep_staging_dirs;
#[allow(unused_imports)]
pub use projects::{
    MediaFile,
    ProjectDetail,
    project_detail,
    list_projects,
    get_project,
    create_project,
    update_project,
    delete_project,
    render_project,
    render_stored,
    project_media,
};
#[cfg(test)]
use projects::{merged_request, media_mime};
#[allow(unused_imports)]
pub use asr::create_asr_job;

pub(crate) use asr::AsrJobInput;
