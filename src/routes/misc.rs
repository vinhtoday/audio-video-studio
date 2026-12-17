//! Phần còn lại của routes: tên output xem trước, API xem trước (kể cả xem
//! trước từng phần) và mã hoá URL.


use std::path::PathBuf;

use axum::extract::{Multipart, State};

use axum::{Json};
use serde_json::json;

use uuid::Uuid;

use crate::error::{AppError, AppResult};

use crate::jobs::{ChildJob, Job, JobOptions, JobStatus, Uploads, job_dir_abs};
use crate::presets::{Registry, RenderTarget};
use crate::preview;

use super::{
    AppState,
    MAX_AUDIO_FILES,
    Validated,
    cleanup_dir,
    read_multipart,
    resolve_encoder,
    stream_to_file,
    validate_job_options,
};

/// POST /api/output-names — A2/C2: xem trước tên file output sẽ nhận được.
/// Body: `{ output_name, strip, presets: [id…], pattern?, parts? }` — `pattern`
/// = mẫu `{ten}{preset}{ngay}{phan}` (C2), `parts` = số phần nếu chia phần.
/// Trả về `{ stem, fallback, pattern, files: [{preset_id, name, parts[]}], zip }`
/// — UI hiển thị trực tiếp, người dùng biết chính xác tên file cuối.
pub(super) async fn preview_output_names(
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
                // K3: truyền tổng số phần để _phanN/{phan} đệm số 0 đúng.
                match plan.render(p, multi, part, parts) {
                    Some(stem) => format!("{stem}.{ext}"),
                    None => default_output_name(&state.registry, p, part, parts),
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
fn default_output_name(registry: &Registry, preset_id: &str, part: Option<usize>, total: usize) -> String {
    let ext = if crate::presets::is_audio_only(preset_id) { "mp3" } else { "mp4" };
    let base = match registry.resolve_target(preset_id, None, None) {
        Ok(t) => match (t.width, t.height) {
            (Some(w), Some(h)) => format!("radio_{preset_id}_{w}x{h}.{ext}"),
            _ => format!("radio_{preset_id}.{ext}"),
        },
        Err(_) => format!("radio_{preset_id}.{ext}"),
    };
    match part {
        Some(n) => crate::naming::part_filename(&base, n, total),
        None => base,
    }
}

/// GET /api/name-tokens — C2: các thẻ hợp lệ của mẫu đặt tên.
pub(super) async fn name_tokens() -> Json<serde_json::Value> {
    Json(json!({
        "tokens": crate::naming::NAME_TOKENS.iter().map(|(t, d)| json!({"token": t, "desc": d})).collect::<Vec<_>>(),
        "default": crate::naming::DEFAULT_NAME_PATTERN,
    }))
}

/// `start_sec` của bản xem thử: rỗng → 0; phải là số hữu hạn ≥ 0. Thuần.
pub(super) fn parse_start_sec(raw: &str) -> AppResult<f64> {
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
pub(super) fn preview_target(registry: &Registry, options: &JobOptions, wanted: Option<&str>) -> AppResult<RenderTarget> {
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
        .resolve_with_limit(&choice.id, choice.custom_width, choice.custom_height, choice.max_duration_sec)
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
pub(super) async fn create_preview(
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

    tracing::info!(target: "radio_video_merger::routes", job = %job_id, preset = %target.preset_id, start_sec, "Tạo bản xem thử 10 giây");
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
        resume_skip: None,
        resume_outputs: None,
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
pub(super) async fn audio_silence(mut multipart: Multipart) -> AppResult<Json<serde_json::Value>> {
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
pub(super) async fn split_preview(mut multipart: Multipart) -> AppResult<Json<serde_json::Value>> {
    let tmp_dir = crate::datadir::data_dir().join("tmp").join(format!("splitprev_{}", Uuid::new_v4()));
    tokio::fs::create_dir_all(&tmp_dir)
        .await
        .map_err(|e| AppError::internal(format!("Không tạo được thư mục tạm: {e}")))?;
    let mut audio_paths: Vec<PathBuf> = Vec::new();
    let mut trims: Vec<crate::jobs::AudioTrim> = Vec::new();
    let mut max_sec: Option<f64> = None;
    // M3: SRT (tuỳ chọn) — trả kèm tiêu đề đề xuất của từng phần (câu phụ đề
    // đầu của phần, ≤ 60 ký tự) để UI điền sẵn bảng thẻ tiêu đề.
    let mut subtitle: Option<PathBuf> = None;
    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(crate::bodylimit::multipart_error)?
    {
        match field.name().unwrap_or_default() {
            "audio" => {
                // Cùng trần với POST /api/jobs (chống spam hàng nghìn field).
                if audio_paths.len() >= super::MAX_AUDIO_FILES {
                    cleanup_dir(&tmp_dir).await;
                    return Err(AppError::bad_request(format!(
                        "Tối đa {} file audio.",
                        super::MAX_AUDIO_FILES
                    )));
                }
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
            "subtitle" => {
                let path = tmp_dir.join("subtitle.srt");
                stream_to_file(&mut field, &path).await?;
                subtitle = Some(path);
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
        let silences = crate::split::detect_silences_cached(
            &audio_path,
            crate::split::SILENCE_FILTER,
            &tokio_util::sync::CancellationToken::new(),
        )
            .await
            .map_err(|e| AppError::bad_request(format!("Dò im lặng lỗi: {e:#}")))?;
        let plan = crate::split::plan_splits_detailed(info.duration, max_sec, &silences);
        Ok(Json(json!({
            "duration": info.duration,
            "max_duration_sec": max_sec,
            "cuts": plan.cuts,
            "silence_snapped": plan.silence_snapped,
            "parts": plan.parts.iter().map(|(s, e)| json!({"start": s, "end": e})).collect::<Vec<_>>(),
            // M3: tiêu đề đề xuất từng phần (câu phụ đề đầu, ≤ 60 ký tự) — có
            // khi request mang field `subtitle`; thiếu SRT/câu trong phần → null.
            "titles": plan.parts.iter().enumerate().map(|(i, (s, e))| {
                let title = subtitle.as_deref().and_then(|srt| {
                    std::fs::read_to_string(srt).ok().and_then(|text| {
                        crate::cues::cues_from_srt(&text).ok().and_then(|cues| {
                            cues.iter().find(|c| c.end > *s && c.start < *e)
                                .map(|c| crate::textover::cue_title(&c.text))
                        })
                    })
                }).filter(|x| !x.is_empty());
                json!({"index": i + 1, "title": title})
            }).collect::<Vec<_>>(),
        })))
    }
    .await;
    cleanup_dir(&tmp_dir).await;
    result
}

/// Percent-encode tối thiểu cho query string.
pub(super) fn urlencode(s: &str) -> String {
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
pub(super) fn urldecode(s: &str) -> String {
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
