//! F2: các route điều khiển engine cho một ứng dụng khác (trình dựng chạy ở
//! `localhost:5173`, script, cron…).
//!
//! - `GET /api/health`, `GET /api/version`, `GET /api/capabilities` — khám
//!   phá engine trước khi gửi job (health không cần token).
//! - `GET /api/jobs/{id}/events` — Server-Sent Events: mỗi lần trạng thái job
//!   đổi gửi `{status, progress, children[], error?}`; đóng khi job
//!   xong/lỗi/huỷ; comment keep-alive mỗi 15 s; client ngắt thì stream bị
//!   drop, không task nền nào bị giữ lại.
//! - `callback_url` của `POST /api/jobs` — khi job kết thúc, POST (thử lại tối
//!   đa 3 lần, mỗi lần chờ tối đa 5 s) tới một server nghe trên chính máy này
//!   (`localhost` / `127.0.0.1`).
//! - `GET /api/openapi.json` + mục API trong `README.md` — tài liệu API; test
//!   cuối file khớp mọi route trong `routes.rs` với tài liệu.

use std::convert::Infallible;
use std::time::Duration;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderName, HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures_util::Stream;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use uuid::Uuid;

use crate::error::{AppError, AppResult, json_error_response};
use crate::jobs::{JobStatus, JobStatusResponse, JobStore};
use crate::presets::Preset;
use crate::routes::AppState;
use crate::storage::LibrarySettings;

/// Tài liệu OpenAPI 3.0 viết tay, phục vụ tại `GET /api/openapi.json`.
pub const OPENAPI_JSON: &str = include_str!("../docs/openapi.json");

/// Khoảng hỏi trạng thái job cho SSE (độ trễ tối đa của một sự kiện).
const SSE_POLL: Duration = Duration::from_millis(250);
/// Comment keep-alive của SSE — giữ kết nối không bị proxy/trình duyệt đóng.
const SSE_KEEP_ALIVE: Duration = Duration::from_secs(15);
const SSE_KEEP_ALIVE_FRAME: &str = ": keep-alive\n\n";

/// Callback: số lần thử lại sau lần đầu, thời gian chờ tối đa mỗi lần, thời
/// gian chờ trước lần thử lại đầu tiên (nhân đôi sau mỗi lần) và khoảng hỏi
/// trạng thái job.
const CALLBACK_MAX_RETRIES: u32 = 3;
const CALLBACK_TIMEOUT: Duration = Duration::from_secs(5);
const CALLBACK_RETRY_DELAY: Duration = Duration::from_secs(1);
const CALLBACK_POLL: Duration = Duration::from_secs(1);

// ---------------------------------------------------------------------------
// Khám phá engine
// ---------------------------------------------------------------------------

/// `ffmpeg`/`ffprobe` đã resolve có tồn tại trên máy (không chạy process —
/// health phải rẻ và không bao giờ treo).
fn ffmpeg_ready() -> bool {
    crate::ffmpeg::which_in_path(crate::ffmpeg::ffmpeg_bin()).is_some()
        && crate::ffmpeg::which_in_path(crate::ffmpeg::ffprobe_bin()).is_some()
}

/// GET /api/health — không cần token. `ok` = ffmpeg + ffprobe sẵn sàng.
pub async fn health(State(state): State<AppState>) -> Json<Value> {
    let ready = ffmpeg_ready();
    let queue = state.store.queue_snapshot().await;
    let running = queue.iter().filter(|j| j.status == JobStatus::Running).count();
    let queued = queue.iter().filter(|j| j.status == JobStatus::Queued).count();
    let encoders: Vec<&str> = state.store.encoders().iter().map(|e| e.name()).collect();
    Json(json!({
        "ok": ready,
        "version": env!("CARGO_PKG_VERSION"),
        "ffmpeg": ready,
        "encoders": encoders,
        "queue": {
            "running": running,
            "queued": queued,
            "max_parallel": state.store.max_jobs(),
        },
    }))
}

/// GET /api/version
pub async fn version() -> Json<Value> {
    Json(json!({
        "name": crate::APP_TITLE,
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

/// Các giới hạn của engine — tách hàm thuần để unit test không phải đụng đĩa.
pub(crate) fn limits_json(settings: &LibrarySettings, max_jobs: usize, presets: &[Preset]) -> Value {
    let per_preset: Vec<Value> = presets
        .iter()
        .filter_map(|p| p.max_duration_sec.map(|s| json!({ "preset": p.id, "max_duration_sec": s })))
        .collect();
    json!({
        "max_body_bytes": crate::routes::max_upload_bytes(),
        "max_json_body_bytes": crate::bodylimit::MAX_JSON_BODY_BYTES,
        "max_text_field_bytes": crate::bodylimit::MAX_TEXT_FIELD_BYTES,
        "max_multipart_preamble_bytes": crate::bodylimit::MAX_MULTIPART_PREAMBLE_BYTES,
        "max_audio_files": crate::routes::MAX_AUDIO_FILES,
        "max_presets_per_job": crate::routes::MAX_PRESETS,
        "max_jobs_parallel": max_jobs,
        "max_projects": crate::project::MAX_PROJECTS,
        "projects_max_gb": crate::project::projects_max_gb(),
        "library_max_gb": settings.max_gb,
        "library_max_files": settings.max_files,
        "library_max_gb_range": [crate::storage::MIN_GB, crate::storage::MAX_GB],
        "library_max_files_range": [crate::storage::MIN_FILES, crate::storage::MAX_FILES],
        "max_cuts_per_preset": crate::routes::MAX_CUTS_PER_PRESET,
        "max_preset_limit_sec": crate::presets::MAX_PRESET_LIMIT_SEC,
        "part_parallel": crate::jobs::part_parallel(),
        "max_upload_gb": (crate::routes::max_upload_bytes() / (1024 * 1024 * 1024)) as u64,
        "preview_seconds": crate::preview::PREVIEW_SECONDS,
        "max_duration_sec": per_preset,
    })
}

/// GET /api/capabilities — những gì engine hỗ trợ + giới hạn, để ứng dụng
/// gọi API tự kiểm tra trước khi gửi job thay vì đoán từ thông báo lỗi.
pub async fn capabilities(State(state): State<AppState>) -> Json<Value> {
    let settings = state.settings.get().await;
    let available = state.store.encoders();
    let gpu: Vec<&str> = available.iter().filter(|e| e.is_gpu()).map(|e| e.name()).collect();
    let auto = crate::encoder::choose_encoder(crate::encoder::EncoderChoice::Auto, &available);
    let choices: Vec<&str> = ["auto", "cpu"].iter().copied().chain(gpu.iter().copied()).collect();
    let presets: Vec<Preset> = state.registry.list().to_vec();
    let limits = limits_json(&settings, state.store.max_jobs(), &presets);
    // F3: trạng thái ASR — engine local có sẵn không, cờ whisper-cli, model.
    let whisper = crate::asr::whisper_cli_path();
    let flags = crate::asr::detect_flags().await;
    let asr = json!({
        "default_engine": "local",
        "engines": ["local", "online"],
        "local_available": whisper.is_some(),
        "local_binary": whisper.as_ref().map(|p| p.display().to_string()),
        "install_hint": if whisper.is_none() { Some(crate::asr::whisper_install_guide()) } else { None },
        "flags": {
            "output_json": flags.json,
            "output_json_full": flags.json_full,
            "language": flags.language,
            "threads": flags.threads,
            "print_progress": flags.print_progress,
        },
        "default_model": crate::asr::DEFAULT_MODEL_ID,
        "models": crate::asr::MODELS.iter().map(|m| json!({
            "id": m.id, "bytes": m.bytes, "sha256": m.sha256, "note": m.note,
        })).collect::<Vec<_>>(),
        "default_language": crate::asr::DEFAULT_LANGUAGE,
        "threads_env": crate::asr::THREADS_ENV,
        "online_note": "engine online gửi audio tới máy chủ nhận dạng z.ai",
    });
    // F4: mẫu caption theo nền tảng (captions_config.json trong thư mục dữ liệu).
    let caption_platforms = crate::caption::load_platforms();
    Json(json!({
        "presets": presets,
        "merge_modes": [
            { "id": "sequential", "label": crate::merge::MergeMode::Sequential.label() },
            { "id": "audio_per_video", "label": crate::merge::MergeMode::AudioPerVideo.label() },
            { "id": "video_per_audio", "label": crate::merge::MergeMode::VideoPerAudio.label() },
        ],
        "fit_modes": ["cover", "pad", "blur"],
        "qualities": ["fast", "balanced", "high"],
        "split_modes": ["cut", "split"],
        "label_positions": ["top", "middle", "bottom"],
        "encoders": {
            "available": available
                .iter()
                .map(|e| json!({ "id": e.name(), "label": e.label(), "gpu": e.is_gpu() }))
                .collect::<Vec<_>>(),
            "auto": auto.encoder.name(),
            "choices": choices,
        },
        "limits": limits,
        "asr": asr,
        "caption_platforms": caption_platforms,
    }))
}

/// GET /api/openapi.json
pub async fn openapi() -> Response {
    let mut resp = Response::new(Body::from(OPENAPI_JSON));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    resp
}

/// Fallback 404: dưới `/api/` trả JSON đúng dạng lỗi API, ngoài đó giữ 404
/// trần như trước.
pub async fn not_found_api(uri: Uri) -> Response {
    if crate::access::is_api_path(uri.path()) {
        json_error_response(StatusCode::NOT_FOUND, "not_found", "Không tìm thấy route API này.")
    } else {
        StatusCode::NOT_FOUND.into_response()
    }
}

// ---------------------------------------------------------------------------
// Server-Sent Events
// ---------------------------------------------------------------------------

/// GET /api/jobs/{id}/events — xem [`event_stream`].
pub async fn job_events(State(state): State<AppState>, Path(id): Path<String>) -> AppResult<Response> {
    let uuid: Uuid = id.parse().map_err(|_| AppError::bad_request("job_id không hợp lệ."))?;
    if state.store.get_status(&uuid).await.is_none() {
        return Err(AppError::not_found("Không tìm thấy job."));
    }
    let stream = event_stream(state.store, uuid, SSE_POLL, SSE_KEEP_ALIVE);
    let mut resp = Response::new(Body::from_stream(stream));
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/event-stream; charset=utf-8"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    // Reverse proxy (nginx) không được buffer luồng sự kiện.
    h.insert(HeaderName::from_static("x-accel-buffering"), HeaderValue::from_static("no"));
    Ok(resp)
}

fn is_terminal(status: JobStatus) -> bool {
    matches!(status, JobStatus::Done | JobStatus::Error | JobStatus::Cancelled)
}

/// Một khung SSE: `data: {json}\n\n` với đúng các khoá đã hứa.
fn sse_frame(s: &JobStatusResponse) -> String {
    let mut v = json!({
        "status": s.status,
        "progress": s.progress,
        "children": s.children,
    });
    if let Some(err) = &s.error {
        v["error"] = json!(err);
    }
    format!("data: {v}\n\n")
}

struct SseCursor {
    store: JobStore,
    id: Uuid,
    /// Khung gần nhất đã gửi (rỗng = chưa gửi gì).
    last: String,
    /// Thời gian kể từ hoạt động gần nhất (gửi sự kiện hoặc keep-alive).
    idle: Duration,
    poll: Duration,
    keep_alive: Duration,
    done: bool,
}

/// Stream SSE cho một job: sự kiện đầu tiên gửi ngay, sau đó hỏi `get_status`
/// mỗi `poll` và chỉ gửi khi JSON đổi; không có gì đổi quá `keep_alive` thì
/// gửi comment. Job kết thúc → gửi sự kiện cuối rồi đóng. Không sinh task
/// nền: client ngắt kết nối → axum drop stream → mọi trạng thái được giải
/// phóng (stream chỉ giữ `JobStore` vốn đã có sẵn).
fn event_stream(
    store: JobStore,
    id: Uuid,
    poll: Duration,
    keep_alive: Duration,
) -> impl Stream<Item = Result<String, Infallible>> {
    let init = SseCursor {
        store,
        id,
        last: String::new(),
        idle: Duration::ZERO,
        poll,
        keep_alive,
        done: false,
    };
    futures_util::stream::unfold(init, |mut cur| async move {
        if cur.done {
            return None;
        }
        let mut first = cur.last.is_empty();
        loop {
            if !first {
                tokio::time::sleep(cur.poll).await;
                cur.idle += cur.poll;
            }
            first = false;
            // Job bị xoá khỏi server (DELETE /api/jobs/{id}) → đóng stream.
            let snapshot = cur.store.get_status(&cur.id).await?;
            let frame = sse_frame(&snapshot);
            if frame != cur.last {
                cur.last = frame.clone();
                cur.idle = Duration::ZERO;
                if is_terminal(snapshot.status) {
                    cur.done = true;
                }
                return Some((Ok(frame), cur));
            }
            if cur.idle >= cur.keep_alive {
                cur.idle = Duration::ZERO;
                return Some((Ok(SSE_KEEP_ALIVE_FRAME.to_string()), cur));
            }
        }
    })
}

// ---------------------------------------------------------------------------
// Callback khi job kết thúc
// ---------------------------------------------------------------------------

/// URL callback đã kiểm tra: chỉ `http://localhost[:port][/path]` hoặc
/// `http://127.0.0.1[:port][/path]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallbackUrl {
    pub host: String,
    pub port: u16,
    /// Path (+ query) đã kiểm tra không chứa khoảng trắng/ký tự điều khiển.
    pub path: String,
}

/// Phân tích `callback_url`. Từ chối mọi host không phải localhost/127.0.0.1
/// (engine không bị dùng để gọi ra mạng trong hay Internet), https, và thông
/// tin đăng nhập trong URL.
pub fn parse_callback_url(raw: &str) -> Result<CallbackUrl, String> {
    const FORM: &str =
        "phải có dạng http://localhost[:cổng][/đường-dẫn] hoặc http://127.0.0.1[:cổng][/đường-dẫn]";
    let raw = raw.trim();
    if raw.is_empty() || raw.chars().any(|c| c.is_control() || c == ' ') {
        return Err(format!("callback_url {FORM}."));
    }
    let (scheme, rest) = raw
        .split_once("://")
        .ok_or_else(|| format!("callback_url {FORM}."))?;
    if !scheme.eq_ignore_ascii_case("http") {
        return Err("callback_url chỉ chấp nhận http:// (không https:// hay scheme khác).".to_string());
    }
    let (authority, path) = match rest.split_once('/') {
        Some((a, p)) => (a, format!("/{p}")),
        None => (rest, "/".to_string()),
    };
    if authority.contains('@') || authority.contains('?') || authority.contains('#') {
        return Err("callback_url không được chứa thông tin đăng nhập (`@`) hay query/fragment trên host.".to_string());
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (
            h,
            p.parse::<u16>()
                .ok()
                .filter(|p| *p > 0)
                .ok_or_else(|| "cổng của callback_url không hợp lệ (1–65535).".to_string())?,
        ),
        None => (authority, 80),
    };
    if !(host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1") {
        return Err(format!("callback_url chỉ nhận host localhost hoặc 127.0.0.1 (nhận \"{host}\")."));
    }
    Ok(CallbackUrl {
        host: host.to_ascii_lowercase(),
        port,
        path,
    })
}

/// Gửi callback: một lần đầu + tối đa [`CALLBACK_MAX_RETRIES`] lần thử lại,
/// chờ `retry_delay × 2^(lần thử - 1)` giữa các lần. Trả `Ok(số lần đã thử)`
/// khi bên nhận trả 2xx; `Err(số lần đã thử)` khi hết lượt.
pub async fn deliver_callback(url: &CallbackUrl, body: &str) -> Result<u32, u32> {
    deliver_callback_with(url, body, CALLBACK_RETRY_DELAY, CALLBACK_TIMEOUT).await
}

/// Như [`deliver_callback`] nhưng với thời gian chờ tuỳ ý (test dùng mili-giây).
pub async fn deliver_callback_with(
    url: &CallbackUrl,
    body: &str,
    retry_delay: Duration,
    timeout: Duration,
) -> Result<u32, u32> {
    let mut attempts = 0;
    for retry in 0..=CALLBACK_MAX_RETRIES {
        if retry > 0 {
            tokio::time::sleep(retry_delay * (1 << (retry - 1))).await;
        }
        attempts += 1;
        match post_once(url, body, timeout).await {
            Ok(status) if (200..300).contains(&status) => return Ok(attempts),
            Ok(status) => {
                tracing::warn!("Callback tới {}:{} trả HTTP {status} (lần {attempts})", url.host, url.port);
            }
            Err(e) => {
                tracing::warn!("Callback tới {}:{} lỗi: {e} (lần {attempts})", url.host, url.port);
            }
        }
    }
    Err(attempts)
}

/// Một lần POST HTTP/1.1 qua TCP thuần (không kéo thêm dependency): ghi
/// request, đóng chiều ghi, đọc hết phản hồi, lấy mã trạng thái.
async fn post_once(url: &CallbackUrl, body: &str, timeout: Duration) -> Result<u16, String> {
    let attempt = async {
        let mut stream = tokio::net::TcpStream::connect((url.host.as_str(), url.port))
            .await
            .map_err(|e| e.to_string())?;
        let request = format!(
            "POST {} HTTP/1.1\r\nHost: {}:{}\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\nConnection: close\r\nUser-Agent: radio-video-studio/{}\r\n\r\n{}",
            url.path,
            url.host,
            url.port,
            body.len(),
            env!("CARGO_PKG_VERSION"),
            body
        );
        stream.write_all(request.as_bytes()).await.map_err(|e| e.to_string())?;
        stream.shutdown().await.map_err(|e| e.to_string())?;
        let mut response = Vec::new();
        stream.read_to_end(&mut response).await.map_err(|e| e.to_string())?;
        http_status(&response).ok_or_else(|| "phản hồi không phải HTTP".to_string())
    };
    match tokio::time::timeout(timeout, attempt).await {
        Ok(result) => result,
        Err(_) => Err(format!("hết thời gian chờ ({} giây)", timeout.as_secs())),
    }
}

/// Mã trạng thái của dòng đầu `HTTP/1.x 200 OK`.
fn http_status(response: &[u8]) -> Option<u16> {
    let line = response.split(|b| *b == b'\n').next()?;
    let text = std::str::from_utf8(line).ok()?.trim_end_matches('\r');
    let mut parts = text.split(' ');
    if !parts.next()?.starts_with("HTTP/") {
        return None;
    }
    parts.next()?.parse().ok()
}

/// Theo dõi các job của một request và gửi callback đúng một lần khi mọi job
/// đã kết thúc (xong / lỗi / huỷ). Job bị xoá trước khi xong tính như đã huỷ.
pub fn spawn_callback(store: JobStore, url: CallbackUrl, job_id: Uuid, job_ids: Vec<Uuid>) {
    tokio::spawn(async move {
        let mut states: Vec<Option<JobStatusResponse>> = Vec::new();
        loop {
            states.clear();
            let mut pending = false;
            for id in &job_ids {
                match store.get_status(id).await {
                    Some(s) if is_terminal(s.status) => states.push(Some(s)),
                    Some(_) => {
                        pending = true;
                        break;
                    }
                    None => states.push(None),
                }
            }
            if !pending {
                break;
            }
            tokio::time::sleep(CALLBACK_POLL).await;
        }
        let payload = callback_payload(job_id, &job_ids, &states);
        match deliver_callback(&url, &payload.to_string()).await {
            Ok(n) => {
                tracing::info!("Đã gửi callback cho job {job_id} tới {}:{} (lần thứ {n})", url.host, url.port);
            }
            Err(n) => {
                tracing::warn!(
                    "Không gửi được callback cho job {job_id} tới {}:{} sau {n} lần.",
                    url.host,
                    url.port
                );
            }
        }
    });
}

/// Mã hoá một đoạn path cho URL trong payload (khoá preset có thể có dấu chấm).
fn urlencode_segment(seg: &str) -> String {
    let mut out = String::with_capacity(seg.len());
    for b in seg.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Nội dung callback: `{job_id, status, outputs[], jobs[], error?}`.
/// `status` = `error` nếu một job lỗi, nếu không `cancelled` nếu một job bị
/// huỷ (hoặc bị xoá), nếu không `done`.
fn callback_payload(job_id: Uuid, job_ids: &[Uuid], states: &[Option<JobStatusResponse>]) -> Value {
    let mut status = "done";
    let mut error: Option<String> = None;
    let mut jobs = Vec::new();
    let mut outputs = Vec::new();
    for (id, state) in job_ids.iter().zip(states) {
        let Some(s) = state else {
            jobs.push(json!({ "job_id": id.to_string(), "status": "deleted" }));
            if status == "done" {
                status = "cancelled";
            }
            continue;
        };
        jobs.push(json!({ "job_id": s.id, "status": s.status, "progress": s.progress }));
        match s.status {
            JobStatus::Error => {
                status = "error";
                if error.is_none() {
                    error = s.error.clone();
                }
            }
            JobStatus::Cancelled if status == "done" => status = "cancelled",
            _ => {}
        }
        for child in &s.children {
            if child.status == JobStatus::Done {
                if let Some(file) = &child.filename {
                    outputs.push(json!({
                        "job_id": s.id,
                        "preset": child.key,
                        "file": file,
                        "url": format!("/api/jobs/{}/download/{}", s.id, urlencode_segment(&child.key)),
                    }));
                }
            }
        }
    }
    let mut v = json!({
        "job_id": job_id.to_string(),
        "status": status,
        "outputs": outputs,
        "jobs": jobs,
    });
    if let Some(e) = error {
        v["error"] = json!(e);
    }
    v
}

// ---------------------------------------------------------------------------
// Test: tài liệu khớp route, SSE, callback
// ---------------------------------------------------------------------------

/// Đọc một chuỗi literal `"…"` ở đầu `s` → (nội dung, số byte đã dùng).
#[cfg(test)]
fn read_string_literal(s: &str) -> Option<(String, usize)> {
    let mut chars = s.char_indices();
    if chars.next()?.1 != '"' {
        return None;
    }
    let mut out = String::new();
    let mut escaped = false;
    for (i, c) in chars {
        if escaped {
            out.push(c);
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == '"' {
            return Some((out, i + 1));
        } else {
            out.push(c);
        }
    }
    None
}

/// Trong phần đối số của một lời gọi `.route(…)`: những method HTTP nào được
/// đăng ký (`get(handler)`, `.post(handler)`…), chữ thường như khoá operation
/// của OpenAPI.
#[cfg(test)]
fn call_methods(args: &str) -> Vec<String> {
    const METHODS: [&str; 5] = ["get", "post", "put", "delete", "patch"];
    let mut methods = Vec::new();
    let mut depth = 1usize;
    let mut ident = String::new();
    let mut chars = args.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                for d in chars.by_ref() {
                    if d == '"' {
                        break;
                    }
                }
            }
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            _ => {}
        }
        if c.is_ascii_alphanumeric() || c == '_' {
            ident.push(c);
        } else {
            if c == '(' && METHODS.contains(&ident.as_str()) {
                methods.push(ident.clone());
            }
            if !c.is_whitespace() {
                ident.clear();
            }
        }
    }
    methods
}

/// Liệt kê `(method, path)` của mọi `.route("…", get(..).post(..))` trong
/// nguồn `routes.rs` — test dùng để khẳng định tài liệu không bỏ sót route.
#[cfg(test)]
fn documented_routes(src: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = src;
    while let Some(pos) = rest.find(".route(") {
        rest = &rest[pos + ".route(".len()..];
        let trimmed = rest.trim_start();
        let Some((path, used)) = read_string_literal(trimmed) else {
            continue;
        };
        // `used` tính theo byte của chuỗi đã trim.
        let args = &trimmed[used..];
        for method in call_methods(args) {
            out.push((method, path.clone()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoder::VideoEncoder;
    use crate::jobs::{ChildJob, Job, JobErrorKind};
    use crate::naming::OutputNamePlan;
    use futures_util::StreamExt;

    // ----- tài liệu -------------------------------------------------------

    #[test]
    fn openapi_hop_le_va_khop_moi_route() {
        let doc: Value = serde_json::from_str(OPENAPI_JSON).expect("docs/openapi.json phải parse được");
        assert_eq!(doc["openapi"], "3.0.3");
        assert_eq!(doc["info"]["title"], crate::APP_TITLE);
        let paths = doc["paths"].as_object().expect("openapi.paths phải là object");

        let routes = documented_routes(include_str!("routes/mod.rs"));
        assert!(routes.len() >= 40, "quá ít route được quét: {}", routes.len());
        let mut missing = Vec::new();
        for (method, path) in &routes {
            let ops = paths.get(path).and_then(Value::as_object);
            let documented = match ops {
                Some(ops) => ops.contains_key(method),
                None => false,
            };
            if !documented {
                missing.push(format!("{} {path}", method.to_ascii_uppercase()));
            }
        }
        assert!(missing.is_empty(), "Thiếu trong docs/openapi.json: {missing:#?}");

        let methods = ["get", "post", "put", "delete", "patch", "head", "options"];
        for (path, item) in paths {
            for (method, op) in item.as_object().unwrap() {
                if !methods.contains(&method.as_str()) {
                    assert!(
                        method == "parameters" || method.starts_with("x-"),
                        "khoá lạ {method} ở {path}"
                    );
                    continue;
                }
                assert!(op["responses"].is_object(), "{method} {path} thiếu responses");
                assert!(op["summary"].is_string(), "{method} {path} thiếu summary");
            }
        }
        // Tài liệu không được khai route mà server không có.
        for path in paths.keys() {
            assert!(routes.iter().any(|(_, p)| p == path), "Tài liệu có route lạ: {path}");
        }
    }

    /// `/api/jobs/{id}/download/x` khớp mẫu `/api/jobs/{id}/download/{preset}`
    /// (mỗi đoạn `{tên}` của mẫu nhận mọi giá trị).
    fn path_matches(template: &str, path: &str) -> bool {
        let t: Vec<&str> = template.split('/').collect();
        let p: Vec<&str> = path.split('/').collect();
        t.len() == p.len()
            && t.iter().zip(&p).all(|(a, b)| (a.starts_with('{') && a.ends_with('}')) || a == b)
    }

    /// `README.md` (mục API — gộp từ docs/API.md từ bản 0.9.4) không được
    /// nhắc một route `/api/…` mà server không có, và phải nhắc tới mọi route
    /// của openapi.json (bảng endpoint cuối mục API). Quét toàn bộ file (kể cả
    /// khối lệnh) trừ URL đầy đủ kiểu `http://127.0.0.1:5173/api/…` — đó là
    /// địa chỉ của ứng dụng khác.
    #[test]
    fn api_md_chi_dan_route_co_that() {
        let doc: Value = serde_json::from_str(OPENAPI_JSON).expect("docs/openapi.json phải parse được");
        let paths: Vec<&str> = doc["paths"].as_object().expect("openapi.paths").keys().map(String::as_str).collect();
        let md = include_str!("../README.md");

        let mut mentioned = std::collections::BTreeSet::new();
        let mut rest = md;
        while let Some(at) = rest.find("/api/") {
            let path: String = rest[at..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || "{}/._-$".contains(*c))
                .collect();
            // Phần đứng ngay trước "/api/" không có khoảng trắng và chứa "://"
            // → cả cụm là một URL đầy đủ, không phải route của engine.
            let is_full_url = rest[..at]
                .split_whitespace()
                .next_back()
                .is_some_and(|head| head.contains("://"));
            // "/api/…", "/api/*", "/api/library/…" chỉ là cách nói chung
            // (bị cắt bởi dấu …), không phải một route.
            if !path.ends_with('/') && !is_full_url {
                mentioned.insert(path);
            }
            rest = &rest[at + 1..];
        }
        for path in &mentioned {
            assert!(
                paths.iter().any(|t| path_matches(t, path)),
                "README.md nhắc route không tồn tại: {path}"
            );
        }
        for path in &paths {
            assert!(md.contains(path), "README.md thiếu route {path}");
        }
        assert!(mentioned.len() >= 40, "README.md nhắc quá ít route: {}", mentioned.len());
    }

    #[test]
    fn quet_route_doc_dung() {
        let src = r#"
            .route("/a", get(h1))
            .route("/b/{x}", get(h2).put(h3).delete(h4))
            .route("/c", get(|| async { Html(S) }))
            .route("/d", get(get_x).post(post_x))
        "#;
        let routes = documented_routes(src);
        let got: Vec<(&str, &str)> = routes.iter().map(|(m, p)| (m.as_str(), p.as_str())).collect();
        assert_eq!(
            got,
            vec![
                ("get", "/a"),
                ("get", "/b/{x}"),
                ("put", "/b/{x}"),
                ("delete", "/b/{x}"),
                ("get", "/c"),
                ("get", "/d"),
                ("post", "/d"),
            ]
        );
    }

    // ----- capabilities ---------------------------------------------------

    #[test]
    fn gioi_han_trong_capabilities_khung_so_thuc() {
        let v = limits_json(&LibrarySettings::default(), 2, &[]);
        assert_eq!(v["max_audio_files"], crate::routes::MAX_AUDIO_FILES);
        assert_eq!(v["max_presets_per_job"], crate::routes::MAX_PRESETS);
        // K3: trần upload qua RVM_MAX_UPLOAD_GB (mặc định 8 GB, không còn hằng số).
        assert_eq!(v["max_body_bytes"], crate::routes::max_upload_bytes());
        assert_eq!(
            v["max_upload_gb"],
            (crate::routes::max_upload_bytes() / (1024 * 1024 * 1024)) as u64
        );
        // Số phần song song luôn trong 1..=4 (RVM_PART_PARALLEL).
        assert!((1..=4).contains(&v["part_parallel"].as_u64().unwrap_or(0)));
        assert_eq!(v["max_jobs_parallel"], 2);
        assert_eq!(v["max_projects"], crate::project::MAX_PROJECTS);
        assert_eq!(v["max_duration_sec"], json!([]));
        // Cận dưới của khoảng giới hạn = cận dưới thật của PUT /api/settings.
        assert_eq!(v["library_max_gb_range"], json!([crate::storage::MIN_GB, crate::storage::MAX_GB]));
        assert_eq!(v["library_max_files_range"], json!([crate::storage::MIN_FILES, crate::storage::MAX_FILES]));
        assert_eq!(v["library_max_files_range"][0], 10);
    }

    // ----- SSE ------------------------------------------------------------

    fn child(key: &str, status: JobStatus, filename: Option<&str>) -> ChildJob {
        ChildJob {
            key: key.to_string(),
            preset_id: key.to_string(),
            label: key.to_string(),
            status,
            progress: 0.0,
            error: None,
            filename: filename.map(str::to_string),
            part: None,
        }
    }

    fn job(id: Uuid, status: JobStatus, children: Vec<ChildJob>) -> Job {
        Job {
            id,
            status,
            progress: 0.0,
            error: None,
            asr: None,
            zip: None,
            done_count: 0,
            total_count: children.len(),
            children,
            cancel: None,
            name_plan: OutputNamePlan::default_plan("", false, ""),
            finalizing: false,
            notes: Vec::new(),
            encoder: VideoEncoder::Libx264,
            preview: false,
            seq: 0,
            label: "Xuất video".to_string(),
            retry: None,
            resume_skip: None,
            resume_outputs: None,
            error_kind: JobErrorKind::Render,
        }
    }

    async fn collect(stream: impl Stream<Item = Result<String, Infallible>>) -> Vec<String> {
        let mut out = Vec::new();
        let mut stream = std::pin::pin!(stream);
        while let Some(item) = tokio::time::timeout(Duration::from_secs(5), stream.next())
            .await
            .expect("stream SSE không kết thúc")
        {
            out.push(item.unwrap());
        }
        out
    }

    #[tokio::test]
    async fn sse_theo_doi_tien_do_va_dong_khi_xong() {
        let store = JobStore::new();
        let id = Uuid::new_v4();
        store
            .insert(job(id, JobStatus::Queued, vec![child("tiktok_9x16", JobStatus::Queued, None)]))
            .await;
        let writer = store.clone();
        tokio::spawn(async move {
            // Đợi đủ lâu TRƯỚC khi đổi trạng thái để keep-alive (40 ms) chắc chắn kịp phát
            // trên mọi nền tảng: độ phân giải timer của Windows (~15,6 ms) khiến mỗi vòng
            // poll 5 ms thực tế kéo dài hơn, idle chỉ cộng theo thời gian logic — 500 ms
            // cho idle có thời gian vượt ngưỡng keep-alive trước sự kiện đầu tiên.
            tokio::time::sleep(Duration::from_millis(500)).await;
            writer
                .update(&id, |j| {
                    j.status = JobStatus::Running;
                    j.progress = 40.0;
                })
                .await;
            tokio::time::sleep(Duration::from_millis(60)).await;
            writer
                .update(&id, |j| {
                    j.status = JobStatus::Done;
                    j.progress = 100.0;
                    j.children[0].status = JobStatus::Done;
                    j.children[0].progress = 100.0;
                    j.children[0].filename = Some("out.mp4".into());
                })
                .await;
        });
        let frames =
            collect(event_stream(store.clone(), id, Duration::from_millis(5), Duration::from_millis(40))).await;

        assert!(frames[0].starts_with("data: ") && frames[0].contains("\"status\":\"queued\""), "{}", frames[0]);
        assert!(frames.iter().any(|f| f == SSE_KEEP_ALIVE_FRAME), "thiếu keep-alive: {frames:?}");
        let events: Vec<Value> = frames
            .iter()
            .filter(|f| f.starts_with("data: "))
            .map(|f| serde_json::from_str(&f["data: ".len()..]).unwrap())
            .collect();
        let last = events.last().unwrap();
        assert_eq!(last["status"], "done");
        assert_eq!(last["children"][0]["filename"], "out.mp4");
        assert!(last.get("error").is_none());
        let progress: Vec<f64> = events.iter().map(|e| e["progress"].as_f64().unwrap()).collect();
        assert!(
            progress.windows(2).all(|w| w[0] <= w[1]),
            "tiến độ không được lùi: {progress:?}"
        );
        assert_eq!(progress.first(), Some(&0.0));
        assert_eq!(progress.last(), Some(&100.0));
        for e in &events {
            assert!(e["children"].is_array(), "mọi sự kiện có children[]");
        }
    }

    #[tokio::test]
    async fn sse_gui_loi_va_dong_khi_job_bi_xoa() {
        let store = JobStore::new();
        let id = Uuid::new_v4();
        let mut failing = job(id, JobStatus::Error, vec![child("tiktok_9x16", JobStatus::Error, None)]);
        failing.error = Some("ffmpeg thoát mã 1".into());
        store.insert(failing).await;
        let frames = collect(event_stream(store.clone(), id, Duration::from_millis(5), Duration::from_secs(1))).await;
        assert_eq!(frames.len(), 1, "job đã kết thúc: đúng một sự kiện rồi đóng: {frames:?}");
        assert!(frames[0].contains("\"status\":\"error\"") && frames[0].contains("ffmpeg thoát mã 1"));

        let id = Uuid::new_v4();
        store.insert(job(id, JobStatus::Running, vec![])).await;
        let stream = event_stream(store.clone(), id, Duration::from_millis(5), Duration::from_secs(1));
        let writer = store.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(30)).await;
            writer.remove(&id).await;
        });
        let frames = collect(stream).await;
        assert!(!frames.is_empty() && frames.iter().all(|f| f.starts_with("data: ")), "{frames:?}");
    }

    // ----- callback -------------------------------------------------------

    #[test]
    fn callback_url_chi_nhan_localhost() {
        let ok = parse_callback_url("http://localhost:9000/hooks").unwrap();
        assert_eq!(
            ok,
            CallbackUrl { host: "localhost".into(), port: 9000, path: "/hooks".into() }
        );
        assert_eq!(parse_callback_url(" http://127.0.0.1 ").unwrap().port, 80);
        assert_eq!(parse_callback_url("http://LOCALHOST:1/x?k=v").unwrap().path, "/x?k=v");
        assert_eq!(parse_callback_url("http://localhost").unwrap().path, "/");

        for bad in [
            "https://localhost:9000/x",
            "http://example.com/hook",
            "http://192.168.1.2/hook",
            "http://localhost.evil.com/hook",
            "http://127.0.0.2/hook",
            "http://user:pw@localhost/hook",
            "http://localhost:70000/hook",
            "http://localhost:abc/hook",
            "localhost:9000/hook",
            "http://",
            "  ",
            "http://localhost/a b",
        ] {
            assert!(parse_callback_url(bad).is_err(), "phải từ chối {bad:?}");
        }
    }

    /// Server nghe tạm: ghi lại (dòng đầu request, body) của mỗi kết nối, luôn
    /// trả `status`; dừng khi bên gọi drop kênh `Sender` trả về.
    async fn spawn_listener(
        status: &'static str,
    ) -> (
        CallbackUrl,
        tokio::sync::watch::Sender<bool>,
        tokio::task::JoinHandle<Vec<(String, String)>>,
    ) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (stop, mut stopped) = tokio::sync::watch::channel(false);
        let task = tokio::spawn(async move {
            let mut seen = Vec::new();
            loop {
                let (mut sock, _) = tokio::select! {
                    accepted = listener.accept() => match accepted {
                        Ok(pair) => pair,
                        Err(_) => break,
                    },
                    _ = stopped.changed() => break,
                };
                let mut buf = Vec::new();
                let _ = sock.read_to_end(&mut buf).await;
                let text = String::from_utf8_lossy(&buf).to_string();
                let (head, body) = text.split_once("\r\n\r\n").unwrap_or((text.as_str(), ""));
                seen.push((head.lines().next().unwrap_or_default().to_string(), body.to_string()));
                let response = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                let _ = sock.write_all(response.as_bytes()).await;
            }
            seen
        });
        (
            CallbackUrl {
                host: "127.0.0.1".into(),
                port,
                path: "/hook".into(),
            },
            stop,
            task,
        )
    }

    #[tokio::test]
    async fn gui_callback_thanh_cong_khong_gui_lai() {
        let (url, stop, listener) = spawn_listener("204 No Content").await;
        let attempts = deliver_callback_with(&url, "{\"a\":1}", Duration::from_millis(1), Duration::from_secs(2))
            .await
            .unwrap();
        // Chờ thêm để chắc chắn không có lần gửi thứ hai nào xuất hiện trễ.
        tokio::time::sleep(Duration::from_millis(50)).await;
        drop(stop);
        assert_eq!(attempts, 1);
        let seen = listener.await.unwrap();
        assert_eq!(seen.len(), 1, "chỉ POST một lần khi bên nhận trả 2xx");
        assert_eq!(seen[0].0, "POST /hook HTTP/1.1");
        assert_eq!(seen[0].1, "{\"a\":1}");
    }

    #[tokio::test]
    async fn gui_callback_thu_lai_toi_da_ba_lan() {
        let (url, stop, listener) = spawn_listener("500 Internal Server Error").await;
        let attempts = deliver_callback_with(&url, "{}", Duration::from_millis(1), Duration::from_secs(2))
            .await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        drop(stop);
        assert_eq!(attempts, Err(4), "1 lần đầu + 3 lần thử lại");
        let seen = listener.await.unwrap();
        assert_eq!(seen.len(), 4);
    }

    #[tokio::test]
    async fn gui_callback_het_thoi_gian_chay_va_khong_treo() {
        // Server nhận kết nối nhưng không trả lời gì.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let hold = tokio::spawn(async move {
            while let Ok((_sock, _)) = listener.accept().await {}
        });
        let url = CallbackUrl {
            host: "127.0.0.1".into(),
            port,
            path: "/".into(),
        };
        let started = std::time::Instant::now();
        let attempts = deliver_callback_with(&url, "{}", Duration::from_millis(1), Duration::from_millis(60)).await;
        assert_eq!(attempts, Err(4));
        assert!(started.elapsed() < Duration::from_secs(5));
        hold.abort();
    }

    #[test]
    fn payload_callback_theo_trang_thai_cac_job() {
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let done: JobStatusResponse = (&job(a, JobStatus::Done, vec![child("tiktok_9x16", JobStatus::Done, Some("a.mp4"))])).into();
        let mut failing = job(b, JobStatus::Error, vec![child("youtube_16x9", JobStatus::Error, None)]);
        failing.error = Some("ffmpeg thoát mã 1".into());
        let failed: JobStatusResponse = (&failing).into();

        let v = callback_payload(a, &[a, b], &[Some(done.clone()), Some(failed)]);
        assert_eq!(v["job_id"], a.to_string());
        assert_eq!(v["status"], "error");
        assert_eq!(v["error"], "ffmpeg thoát mã 1");
        assert_eq!(v["outputs"][0]["file"], "a.mp4");
        assert_eq!(v["outputs"][0]["preset"], "tiktok_9x16");
        assert_eq!(v["outputs"][0]["url"], format!("/api/jobs/{a}/download/tiktok_9x16"));
        assert_eq!(v["jobs"][1]["status"], "error");

        // Chỉ huỷ / bị xoá (không có lỗi) → cancelled.
        let cancelled: JobStatusResponse = (&job(b, JobStatus::Cancelled, vec![])).into();
        let v = callback_payload(a, &[a, b], &[Some(done.clone()), Some(cancelled)]);
        assert_eq!(v["status"], "cancelled");
        assert!(v.get("error").is_none());
        let v = callback_payload(a, &[a, b], &[Some(done), None]);
        assert_eq!(v["status"], "cancelled");
        assert_eq!(v["jobs"][1]["status"], "deleted");
        assert!(v.get("error").is_none());
    }

    #[test]
    fn doc_ma_trang_thai_http() {
        assert_eq!(http_status(b"HTTP/1.1 204 No Content\r\n\r\n"), Some(204));
        assert_eq!(http_status(b"HTTP/1.0 500 x\n"), Some(500));
        assert_eq!(http_status(b"garbage"), None);
        assert_eq!(http_status(b""), None);
    }

    #[test]
    fn ma_hoa_doan_url() {
        assert_eq!(urlencode_segment("tiktok_9x16.phan2"), "tiktok_9x16.phan2");
        assert_eq!(urlencode_segment("a b/c"), "a%20b%2Fc");
    }
}
