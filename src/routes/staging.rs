//! Đọc multipart vào thư mục job rồi xếp export vào hàng đợi và chạy nền.


use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{Multipart};

use axum::{Json};
use serde_json::json;
use tokio::io::AsyncWriteExt;

use uuid::Uuid;

use crate::error::{AppError, AppResult};

use crate::jobs::{Job, JobOptions, JobRequest, JobStatus, Uploads, job_dir_abs, run_job};

use super::{
    AppState,
    BGM_AUDIO_EXTS,
    ExportPlan,
    VariantPlan,
    check_disk_space,
    check_request,
    cleanup_dir,
    clone_inputs,
    estimate_export,
    plan_export,
    sanitize_filename,
};

/// Bước cuối: mỗi biến thể một job (job ĐẦU mang đúng `job_id`), đưa vào hàng
/// đợi rồi chạy nền qua `RVM_MAX_JOBS`. Trả về id các job theo thứ tự biến thể.
///
/// Job ĐẦU dùng file đã nằm sẵn trong thư mục của nó (file vừa upload qua
/// multipart); đầu vào nằm chỗ khác (thư mục `media/` của dự án, đường dẫn
/// trong project.json) được chép vào thư mục job trước ([`stage_request`]) —
/// job tự chứa đủ input nên xoá/sửa dự án lúc job chạy không làm hỏng job.
///
/// K5: `resume[i]` = phần đã xong hợp lệ của biến thể thứ `i` (CLI batch
/// `--resume`): job tạo sẵn với các job con đó ở trạng thái Done + tên file đã
/// xuất, pipeline bỏ qua render chúng; rỗng → job mới bình thường.
pub(crate) async fn spawn_export(
    state: &AppState,
    job_id: Uuid,
    req: &JobRequest,
    plan: ExportPlan,
    resume: &[crate::jobs::ResumeSeed],
) -> AppResult<(Vec<Uuid>, tokio::task::JoinSet<()>)> {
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
        // trỏ tới tên nội bộ trong thư mục của chính biến thể đó.
        let remap = |p: &PathBuf| -> PathBuf {
            dir.join(staged.get(p).unwrap_or(p).file_name().unwrap_or_default())
        };
        let vids: Vec<PathBuf> = v.videos.iter().map(&remap).collect();
        let auds: Vec<PathBuf> = v.audio.iter().map(&remap).collect();
        plans.push((id, ups, vids, auds, opts));
    }

    // HTTP tách các task sau khi xếp hàng. CLI chờ chúng thoát hẳn trước
    // khi dọn workspace, kể cả khi trạng thái job đã là Error/Cancelled.
    let mut tasks = tokio::task::JoinSet::new();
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
        let seed = resume.get(i).cloned().unwrap_or_default();
        let mut children = children.clone();
        for c in children.iter_mut() {
            if seed.skip.contains(&c.key) {
                c.status = JobStatus::Done;
                c.progress = 100.0;
                c.filename = seed
                    .outputs
                    .iter()
                    .find(|(k, _)| *k == c.key)
                    .and_then(|(_, p)| p.file_name().map(|n| n.to_string_lossy().into_owned()));
            }
        }
        let job = Job {
            id,
            status: JobStatus::Queued,
            progress: 0.0,
            error: None,
            zip: None,
            done_count: seed.skip.len(),
            total_count: total,
            children,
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
            resume_skip: (!seed.skip.is_empty()).then(|| Arc::new(seed.skip.clone())),
            resume_outputs: (!seed.outputs.is_empty()).then_some(seed.outputs),
            error_kind: crate::jobs::JobErrorKind::Render,
        };
        state.store.insert(job).await;
        ids.push(id);
        // Chạy nền qua HÀNG ĐỌI (tối đa RVM_MAX_JOBS job cùng lúc, mặc định 1).
        let store = state.store.clone();
        let registry = state.registry.clone();
        tasks.spawn(async move {
            if let Some(_permit) = store.acquire_job_slot(&id).await {
                run_job(store.clone(), registry, id, opts, ups, vids, auds).await;
            }
        });
    }
    Ok((ids, tasks))
}

/// K3: ước tính số phần + dung lượng/thời gian của lần xuất (theo tốc độ
/// render đã đo từ các job trước) và TỪ CHỐI khi đĩa trống < 1.3 × ước tính
/// dung lượng output (đề bài). Chưa đo tốc độ thì không chặn theo ước tính —
/// hộp ước tính ở UI sẽ báo "chưa đo"; check_disk_space (ước lượng đĩa) vẫn bảo
/// vệ như trước. Chiến lược "none" / không chia → không cần ước tính.
async fn k3_output_estimate_check(
    state: &AppState,
    req: &JobRequest,
    plan: &ExportPlan,
) -> AppResult<Option<crate::renderstats::ExportEstimate>> {
    let options = &plan.options;
    if !options.split.enabled() || options.split.strategy_none() {
        return Ok(None);
    }
    // Tổng độ dài audio sau trim (cùng quy tắc với check_disk_space).
    let mut audio_sec = 0.0_f64;
    for (i, p) in req.audio_paths.iter().enumerate() {
        if let Ok(info) = crate::ffmpeg::probe(p).await {
            audio_sec += crate::ffmpeg::trimmed_len(&options.audio_trim, i, info.duration);
        }
    }
    if audio_sec <= 0.0 {
        return Ok(None);
    }
    let mut parts: u64 = 0;
    for c in &plan.children {
        if crate::presets::is_audio_only(&c.preset_id) {
            continue;
        }
        let choice = options
            .presets
            .iter()
            .find(|x| x.id == c.preset_id || c.preset_id.starts_with(&format!("{}_", x.id)));
        let rec = choice.and_then(|x| x.recommended_sec);
        let max = choice
            .and_then(|x| x.max_duration_sec)
            .or_else(|| state.registry.get(&c.preset_id).and_then(|p| p.max_duration_sec));
        parts += crate::renderstats::parts_of(audio_sec, options.split.plan_limit_sec(rec, max));
    }
    if parts <= 1 {
        return Ok(None);
    }
    let stats = crate::renderstats::RenderStats::load().unwrap_or_default();
    // Mỗi preset VIDEO tạo một bộ output phủ kín audio (kể cả khi chia phần)
    // → tổng dung lượng/thời gian tỷ lệ với số preset video. Preset MP3 nhỏ
    // hơn hàng trăm lần — tính vào streams sẽ chặn oan job có MP3.
    let streams = plan
        .children
        .iter()
        .filter(|c| !crate::presets::is_audio_only(&c.preset_id))
        .count() as u32;
    if streams == 0 {
        return Ok(None); // chỉ MP3 — ước tính đĩa không có ý nghĩa chặn
    }
    let est = crate::renderstats::estimate_export(parts, audio_sec, streams, &stats);
    let free = crate::storage::disk_free_bytes(std::path::Path::new(".")).unwrap_or(0);
    if let Some(msg) = crate::renderstats::disk_refusal(free, &est) {
        return Err(AppError::disk_full(msg));
    }
    Ok(Some(est))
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
    // Đo ổ của THƯ MỤC DỮ LIỆU (workspace/ + library/ + zip nằm ở đó), không phải ổ của thư mục chạy.
    check_disk_space(req, &checked.options, &state.registry, &crate::datadir::data_dir(), true).await?;
    let plan = plan_export(&state.registry, checked, req)?;
    // K3: ước tính số phần (chiến lược chia đã áp) + dung lượng theo tốc độ
    // đã đo; đĩa trống < 1.3 × ước tính → từ chối với thông báo rõ.
    let est_k3 = k3_output_estimate_check(state, req, &plan).await?;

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
    let (ids, mut tasks) = spawn_export(state, job_id, req, plan, &[]).await?;
    tasks.detach_all();

    // K3: cảnh báo "nhiều phần / ước tính lâu" cho UI toast + hộp ước tính.
    let estimate_warning = est_k3.as_ref().map(crate::renderstats::warn_message).unwrap_or_default();
    let mut resp = json!({
        "job_id": job_id.to_string(),
        "estimate_warning": estimate_warning,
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
/// job. Tên nội bộ độc lập với tên nguồn, tên hiển thị ở lại trong request.
async fn stage_request(
    req: &JobRequest,
    dir: &std::path::Path,
) -> Result<(JobRequest, std::collections::HashMap<PathBuf, PathBuf>), String> {
    tokio::fs::create_dir_all(dir)
        .await
        .map_err(|e| format!("tạo thư mục job: {e}"))?;
    let mut map = std::collections::HashMap::new();
    let mut out = req.clone();
    for path in out.video_paths.iter_mut().chain(&mut out.audio_paths).chain(out.uploads.paths_mut()) {
        *path = stage_file(path, dir, &mut map).await?;
    }
    Ok((out, map))
}

/// Chép một file vào thư mục job. `map` nhớ đường dẫn gốc → bản chép để các
/// biến thể khớp lại đúng file khi lập job (một file gốc dùng hai lần thì
/// chỉ chép một lần).
async fn stage_file(
    src: &std::path::Path,
    dir: &std::path::Path,
    map: &mut std::collections::HashMap<PathBuf, PathBuf>,
) -> Result<PathBuf, String> {
    if let Some(done) = map.get(src) {
        return Ok(done.clone());
    }
    // Không dùng basename của nguồn cho hard link. Các tên như audio_mix.wav
    // hay tên output sẽ bị ffmpeg -y ghi đè hoặc bị nhận nhầm là cache.
    let mut dst = dir.join(format!("input_{}", Uuid::new_v4().simple()));
    if let Some(ext) = src.extension().and_then(|s| s.to_str())
        .filter(|s| s.len() <= 16 && s.bytes().all(|c| c.is_ascii_alphanumeric()))
    {
        dst.set_extension(ext);
    }
    if tokio::fs::hard_link(src, &dst).await.is_err() {
        let mut input = tokio::fs::File::open(src).await.map_err(|e| format!("{}: {e}", src.display()))?;
        let mut output = tokio::fs::OpenOptions::new().write(true).create_new(true)
            .open(&dst).await.map_err(|e| format!("{}: {e}", dst.display()))?;
        tokio::io::copy(&mut input, &mut output).await.map_err(|e| format!("copy {}: {e}", src.display()))?;
        output.flush().await.map_err(|e| format!("{}: {e}", dst.display()))?;
    }
    map.insert(src.to_path_buf(), dst.clone());
    Ok(dst)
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
            // M3: ảnh nền thẻ tiêu đề dùng chung (PNG/JPG/WEBP ≤ 10 MB —
            // kích thước + định dạng kiểm ở validate_job_options bằng ffprobe).
            "part_title_image" => {
                let orig = field
                    .file_name()
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "part_title.png".to_string());
                let ext = orig
                    .rsplit('.')
                    .next()
                    .map(|e| e.to_ascii_lowercase())
                    .filter(|e| ["png", "jpg", "jpeg", "webp"].contains(&e.as_str()))
                    .ok_or_else(|| AppError::bad_request("Ảnh thẻ tiêu đề chỉ nhận PNG/JPG/WEBP."))?;
                let path = job_dir.join(format!("input_part_title.{ext}"));
                stream_to_file(&mut field, &path).await?;
                uploads.part_title_image = Some(path);
                extra.push(("part_title_image_name".to_string(), orig));
            }
            // M3: ảnh thẻ riêng từng phần — field "part_image_<index>".
            other if other.starts_with("part_image_") => {
                let index: usize = other["part_image_".len()..]
                    .parse()
                    .map_err(|_| AppError::bad_request(format!("Field {other} đúng dạng part_image_<số phần>.")))?;
                if index == 0 {
                    return Err(AppError::bad_request("Số phần của ảnh thẻ phải từ 1 trở lên.".to_string()));
                }
                if uploads.part_images.contains_key(&index) {
                    return Err(AppError::bad_request(format!("Chỉ được upload 1 ảnh thẻ cho phần {index}.")));
                }
                let orig = field
                    .file_name()
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| format!("part_image_{index}.png"));
                let ext = orig
                    .rsplit('.')
                    .next()
                    .map(|e| e.to_ascii_lowercase())
                    .filter(|e| ["png", "jpg", "jpeg", "webp"].contains(&e.as_str()))
                    .ok_or_else(|| AppError::bad_request("Ảnh thẻ phần chỉ nhận PNG/JPG/WEBP."))?;
                let path = job_dir.join(format!("input_part_{index}.{ext}"));
                stream_to_file(&mut field, &path).await?;
                uploads.part_images.insert(index, path);
                extra.push((format!("part_image_{index}_name"), orig));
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
                tracing::debug!(target: "radio_video_merger::routes", "Bỏ qua field multipart lạ: {other}");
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn stage_isolates_source_names_and_remaps_every_attachment() {
        let root = std::env::temp_dir().join(format!("stage-{}", Uuid::new_v4()));
        let job = root.join("job");
        let sibling = root.join("sibling");
        std::fs::create_dir_all(&root).unwrap();
        let radio = root.join("audio_mix.wav");
        let card = root.join("ảnh.png");
        std::fs::write(&radio, b"source").unwrap();
        std::fs::write(&card, b"card").unwrap();
        let req = JobRequest {
            audio_paths: vec![radio.clone(), radio.clone()],
            uploads: Uploads {
                part_title_image: Some(card.clone()),
                part_images: [(2, card)].into(),
                ..Default::default()
            },
            ..Default::default()
        };
        let (staged, map) = stage_request(&req, &job).await.unwrap();
        assert_eq!(map.len(), 2);
        assert_eq!(staged.input_paths().len(), 4);
        assert!(request_in_dir(&staged, &job));
        assert!(!job.join("audio_mix.wav").exists());
        std::fs::write(job.join("audio_mix.wav"), b"mix").unwrap();
        assert_eq!(std::fs::read(radio).unwrap(), b"source");
        let mut copies = clone_inputs(&job, &sibling, &staged.uploads).await.unwrap();
        std::fs::remove_dir_all(&job).unwrap();
        for path in copies.paths_mut() {
            assert!(path.starts_with(&sibling));
            assert_eq!(std::fs::read(path).unwrap(), b"card");
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
