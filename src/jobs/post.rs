//! Sau khi render: nén `outputs.zip`, đọc output (có dự phòng từ kho),
//! sinh file đi kèm (ảnh bìa, caption, ghi công) và lưu vào kho/headless.


use std::path::PathBuf;

use uuid::Uuid;

use crate::naming::OutputNamePlan;
use crate::presets::{RenderTarget};

use super::{ChildPart, JobOptions, JobStore, RenderDone, Uploads, fail, library_dir};

/// Bước 5 của [run_job]: nén các output đã xong thành `outputs.zip` khi có từ
/// 2 file trở lên (thân hàm giữ nguyên văn từ `run_job`).
pub(super) async fn write_outputs_zip(done: RenderDone) -> Option<RenderDone> {
    let done_audio = done.audio_duration;
    let RenderDone {
        store,
        job_id,
        job_dir,
        intermediates,
        split_plans,
        targets,
        ok_outputs,
        audio_duration: _,
    } = done;

    // 5. Zip nếu >= 2 file done. Tên file zip tải về: "Tên sản phẩm".zip khi
    //    người dùng đặt tên (job.zip tên vật lý trên đĩa giữ nguyên — route
    //    download sẽ gắn Content-Disposition đúng).
    //    Entry trong zip đặt THẲNG tên file output (đã chứa preset khi nhiều
    //    preset) — không bọc thêm thư mục <preset>/ vì tên đã mang preset.
    //    B2: khi nhiều preset CÓ chia phần → gom vào thư mục con từng preset
    //    (`<preset>/<tên>_phan1.mp4`) cho dễ nhìn; entry xếp theo thứ tự job
    //    con (preset theo thứ tự chọn, phần theo thứ tự số).
    if ok_outputs.len() >= 2 && store.output_dir().is_none() {
        let zip_path = job_dir.join("outputs.zip");
        let has_parts = split_plans.values().any(|p| p.len() > 1);
        let use_folders = has_parts && targets.len() > 1;
        let order = store.child_keys(&job_id).await;
        let mut sorted = ok_outputs.clone();
        sorted.sort_by_key(|(key, _)| order.iter().position(|k| k == key).unwrap_or(usize::MAX));
        // (tên entry, khoá job con, đường dẫn, đọc-thường: file đi kèm không
        // dùng fallback theo tên video được.)
        let mut entries: Vec<(String, String, PathBuf, bool)> =
            Vec::with_capacity(sorted.len() * 2);
        for (key, p) in &sorted {
            let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let folder = if use_folders {
                Some(
                    store
                        .child(&job_id, key)
                        .await
                        .map(|c| c.preset_id)
                        .unwrap_or_else(|| {
                            key.split_once(".phan")
                                .map(|(b, _)| b.to_string())
                                .unwrap_or_else(|| key.clone())
                        }),
                )
            } else {
                None
            };
            let entry_name = |n: String| match &folder {
                Some(f) => format!("{f}/{n}"),
                None => n,
            };
            entries.push((entry_name(name), key.clone(), p.clone(), false));
            // F4: file đi kèm cùng stem video (ảnh bìa/caption/ghi công).
            if let Some(stem) = p.file_stem().map(|s| s.to_string_lossy().into_owned()) {
                for ext in ["jpg", "txt", "credits.txt"] {
                    let side = p.with_file_name(format!("{stem}.{ext}"));
                    if side.is_file() {
                        let sname =
                            side.file_name().unwrap_or_default().to_string_lossy().into_owned();
                        entries.push((entry_name(sname), key.clone(), side, true));
                    }
                }
            }
        }
        // K3: chặn entry TRÙNG TÊN trong zip (hai bản "tên (2)" cùng nội dung,
        // bug cũ của resume) — quy tắc đặt tên bình thường không bao giờ trùng,
        // còn nếu đổi công thức naming thì đây là lưới an toàn: đổi " (2)".
        {
            let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
            for e in &mut entries {
                if !seen.insert(e.0.clone()) {
                    let original = e.0.clone();
                    let mut n = 2;
                    let stem = std::path::Path::new(&original)
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| original.clone());
                    let ext = std::path::Path::new(&original)
                        .extension()
                        .map(|x| format!(".{}", x.to_string_lossy()))
                        .unwrap_or_default();
                    loop {
                        let cand = format!("{stem} ({n}){ext}");
                        if seen.insert(cand.clone()) {
                            tracing::warn!(target: "radio_video_merger::jobs", job = %job_id,
                                "Entry zip trùng tên \"{original}\" → đổi thành \"{cand}\"");
                            e.0 = cand;
                            break;
                        }
                        n += 1;
                    }
                }
            }
        }
        // K3: nén STREAM TỪ ĐĨA (không dựng từng file hay cả zip trong RAM),
        // hỗ trợ ZIP64 cho output lớn. Mở file + đo kích thước ở pha async;
        // toàn bộ ghi chạy trong spawn_blocking. File đang bị khoá / rỗng /
        // đã dời → đường cũ (thử lại + bản trong kho) đọc như trước.
        let mut streams: Vec<(String, std::fs::File)> = Vec::with_capacity(entries.len());
        let mut fallbacks: Vec<(String, Vec<u8>)> = Vec::new();
        for (name, key, path, plain) in &entries {
            let opened = match tokio::fs::File::open(path).await {
                Ok(f) => match f.metadata().await {
                    Ok(m) if m.len() > 0 => Some(f),
                    _ => None,
                },
                Err(_) => None,
            };
            match opened {
                Some(f) => streams.push((name.clone(), f.into_std().await)),
                None if *plain => {
                    tracing::warn!(target: "radio_video_merger::jobs", job = %job_id, "Bỏ qua file đi kèm {name}: không đọc được");
                }
                None => match read_output_bytes(&store, &job_id, key, path).await {
                    Ok(d) => fallbacks.push((name.clone(), d)),
                    Err(e) => {
                        fail(&store, &job_id, &format!("Không nén được {name}: {e}")).await;
                        return None;
                    }
                },
            }
        }
        let zip_for_task = zip_path.clone();
        let zipped = tokio::task::spawn_blocking(move || -> std::io::Result<()> {
            let mut writer = crate::zipwriter::ZipWriter::new(std::io::BufWriter::new(
                std::fs::File::create(&zip_for_task)?,
            ));
            for (name, mut f) in streams {
                let size = f.metadata()?.len();
                writer.add_stream(&name, size, &mut f)?;
            }
            for (name, data) in &fallbacks {
                writer.add_bytes(name, data)?;
            }
            use std::io::Write as _;
            writer.finish()?.flush()
        })
        .await;
        match zipped {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                fail(&store, &job_id, &format!("Không nén được outputs.zip: {e}")).await;
                return None;
            }
            Err(e) => {
                fail(&store, &job_id, &format!("Task nén zip lỗi: {e}")).await;
                return None;
            }
        }
        store.update(&job_id, |j| j.zip = Some(zip_path)).await;
    }

    Some(RenderDone {
        store,
        job_id,
        job_dir,
        intermediates,
        split_plans,
        targets,
        ok_outputs,
        audio_duration: done_audio,
    })
}

/// Đọc bytes một output để nén zip. File trong workspace có thể bị chương
/// trình bên ngoài (phần mềm diệt virus, công cụ đồng bộ hoá thư mục) khoá
/// hoặc dời đi trong giây lát → thử lại vài lần; vẫn lỗi thì lấy bản đã copy
/// vào kho khi job con xong (kho là nơi lưu lâu dài, workspace chỉ là tạm).
async fn read_output_bytes(
    store: &JobStore,
    job_id: &Uuid,
    key: &str,
    path: &std::path::Path,
) -> std::io::Result<Vec<u8>> {
    let fallback = store
        .child(job_id, key)
        .await
        .and_then(|c| {
            c.filename
                .map(|f| library_dir().join(job_id.to_string()).join(format!("{}__{f}", c.preset_id)))
        });
    read_with_fallback(path, fallback.as_deref()).await
}

/// Bản thuần của [read_output_bytes]: `fallback` = bản trong kho (nếu có).
pub(super) async fn read_with_fallback(
    path: &std::path::Path,
    fallback: Option<&std::path::Path>,
) -> std::io::Result<Vec<u8>> {
    const ATTEMPTS: usize = 6;
    let use_fallback = |why: String| async move {
        match fallback {
            Some(f) => match tokio::fs::read(f).await {
                Ok(data) => {
                    tracing::warn!(target: "radio_video_merger::jobs", 
                        "File output trong workspace không đọc được ({why}) — nén từ bản trong kho."
                    );
                    Some(data)
                }
                Err(e) => {
                    tracing::warn!(target: "radio_video_merger::jobs", "Không đọc được {} để nén thay thế: {e}", f.display());
                    None
                }
            },
            None => None,
        }
    };
    let mut last: Option<std::io::Error> = None;
    for _ in 0..ATTEMPTS {
        match tokio::fs::read(path).await {
            Ok(data) if !data.is_empty() => return Ok(data),
            Ok(_) => {
                // File 0 byte: ffmpeg có thể còn ghi nốt (moov) — chờ thêm.
                last = Some(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    format!("{} rỗng (0 byte)", path.display()),
                ));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                // File không còn trong workspace mà kho đã có bản → dùng luôn.
                let why = format!("{}: {e}", path.display());
                if let Some(data) = use_fallback(why).await {
                    return Ok(data);
                }
                last = Some(e);
            }
            Err(e) => last = Some(e),
        }
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }
    let err = last.unwrap_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::NotFound, format!("không đọc được {}", path.display()))
    });
    if let Some(data) = use_fallback(format!("{}: {err}", path.display())).await {
        return Ok(data);
    }
    Err(err)
}

/// F4: sinh các file đi kèm cạnh output — `<tên>.jpg` (ảnh bìa), `<tên>.txt`
/// (caption + hashtag), `<tên>.credits.txt` (ghi công nguồn audio thực sự
/// dùng sau trim/chia phần). Gọi SAU khi render xong, TRƯỚC khi drain đổi
/// tên trùng (drain tự đổi tên file kèm cùng stem). Lỗi không làm hỏng job.
#[allow(clippy::too_many_arguments)]
pub(super) async fn generate_side_files(
    store: &JobStore,
    job_id: &Uuid,
    options: &JobOptions,
    uploads: &Uploads,
    target: &RenderTarget,
    part: Option<&ChildPart>,
    name_plan: &OutputNamePlan,
    usage: &crate::caption::AudioUsage,
    out_path: &std::path::Path,
    // M3: danh sách "Phần n/N — tiêu đề" của các phần của preset này (rỗng khi
    // không chia) — cho biến {danh_sach_phan} của caption.
    danh_sach: &str,
) {
    let stem = out_path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let dir = out_path
        .parent()
        .map(std::path::Path::to_path_buf)
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    // MP3 (preset tách âm thanh) không có khung hình → không ảnh bìa.
    let is_video = out_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e != "mp3")
        .unwrap_or(true);

    // 1. Ảnh bìa: tự chọn khung nét nhất (hoặc đúng giây chỉ định). M3:
    //    `thumbnail.per_part` + thẻ tiêu đề bật → lấy khung GIỮA thẻ của phần
    //    (thẻ đã burn vào video) — ảnh bìa đúng thiết kế thẻ (ảnh + chữ).
    if options.thumbnail.active() && is_video {
        let jpg = dir.join(format!("{stem}.jpg"));
        let font = options.thumbnail.font.resolve(&uploads.fonts);
        let cancel = store.get_cancel_token(job_id).await.unwrap_or_default();
        let mut topts = options.thumbnail.clone();
        if let Some(pp) = part.filter(|p| options.thumbnail.per_part && options.part_title.active(p.total)) {
            let mid = (options.part_title.seconds / 2.0)
                .min((pp.end - pp.start).max(0.0) / 2.0)
                .max(0.0);
            topts.at_sec = Some(mid);
        }
        match crate::thumb::generate_thumbnail(
            out_path,
            &jpg,
            &topts,
            &font,
            &cancel,
        )
        .await
        {
            Ok(()) => tracing::info!(target: "radio_video_merger::jobs", job = %job_id, thumb = %jpg.display(), "Đã sinh ảnh bìa"),
            Err(e) => {
                tracing::warn!(target: "radio_video_merger::jobs", job = %job_id, "Ảnh bìa lỗi (không ảnh hưởng video): {e}");
                store
                    .update(job_id, |j| j.notes.push(format!("Ảnh bìa lỗi: {e}")))
                    .await;
            }
        }
    }

    // 2. Caption + ghi công.
    let need_credits = !options.credits.is_empty();
    if !options.caption.active() && !need_credits {
        return;
    }
    let (window, phan, total) = match part {
        Some(p) => (Some((p.start, p.end)), Some(p.index), Some(p.total)),
        None => (None, None, None),
    };
    let used = crate::caption::credits_for(&options.credits, usage, window);
    if need_credits {
        // Cảnh báo giấy phép → ghi chú job (KHÔNG chặn xuất).
        for w in crate::caption::license_warnings(&options.credits) {
            store.update(job_id, |j| j.notes.push(format!("Ghi công: {w}"))).await;
        }
    }
    let credits_block = crate::caption::credits_block(&used);
    if options.caption.active() {
        let pnum = |n: usize| crate::naming::part_num(n, total.unwrap_or(n));
        // 0.10: {tieu_de_phan} LUÔN có giá trị — 3 mức ưu tiên (tiêu đề riêng
        // → first_cue → mẫu thẻ đã thay biến) xem part_title_full.
        let tieu_de = part.map(|p| crate::jobs::part_title_full(options, uploads, p)).unwrap_or_default();
        let vars = crate::caption::CaptionVars {
            ten: name_plan.stem.clone().unwrap_or_else(|| stem.clone()),
            kenh: options.watermark.channel_name.clone(),
            ngay: name_plan.date.clone(),
            preset: target.preset_id.clone(),
            phan,
            tong_phan: total,
            tieu_de_phan: tieu_de,
            phan_truoc: phan.filter(|n| *n > 1).map(|n| pnum(n - 1)).unwrap_or_default(),
            phan_sau: phan
                .zip(total)
                .filter(|(n, tt)| n < tt)
                .map(|(n, _)| pnum(n + 1))
                .unwrap_or_default(),
            danh_sach_phan: danh_sach.to_string(),
        };
        let (text, warns) = crate::caption::caption_text(&options.caption, &vars, &credits_block);
        for w in warns {
            store.update(job_id, |j| j.notes.push(format!("Caption: {w}"))).await;
        }
        let txt = dir.join(format!("{stem}.txt"));
        if let Err(e) = tokio::fs::write(&txt, text).await {
            tracing::warn!(target: "radio_video_merger::jobs", job = %job_id, "Không ghi được caption: {e}");
        }
    }
    if !used.is_empty() {
        let txt = dir.join(format!("{stem}.credits.txt"));
        if let Err(e) = tokio::fs::write(&txt, crate::caption::credits_text(&used)).await {
            tracing::warn!(target: "radio_video_merger::jobs", job = %job_id, "Không ghi được ghi công: {e}");
        }
    }
}

/// F3: tuỳ chọn ASR cho job xuất (lấy từ SubtitleOptions của request).
pub(crate) struct AsrRenderOpts {
    pub engine: String,
    pub model: String,
    pub language: String,
}

/// A2: mọi tên hiển thị (phần sau `__`) đang có trong kho library/ — dùng để
/// né ghi đè khi output mới trùng tên. File vật lý dạng `<preset_id>__<tên>`;
/// tên hiển thị mới do `unique_display_name` sinh cũng là tên tải về.
pub(super) fn library_taken_display_names() -> Vec<String> {
    let mut names = Vec::new();
    let lib = library_dir();
    let Ok(job_dirs) = std::fs::read_dir(&lib) else {
        return names;
    };
    for jd in job_dirs.flatten() {
        let Ok(files) = std::fs::read_dir(jd.path()) else {
            continue;
        };
        for f in files.flatten() {
            if f.path().is_file() {
                let name = f.file_name().to_string_lossy().into_owned();
                names.push(match name.split_once("__") {
                    Some((_, display)) => display.to_string(),
                    None => name,
                });
            }
        }
    }
    names
}

/// Tạo đích độc quyền, kể cả khi một CLI khác cùng xuất vào thư mục này.
/// Workspace ở cùng ổ với --out. Hard link công bố tệp hoàn chỉnh ngay,
/// bản trong workspace sẽ được dọn ở bước cuối. FAT/exFAT dùng create_new.
fn publish_new(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    use std::io::Write;
    match std::fs::hard_link(src, dst) {
        Ok(()) => return Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Err(e),
        Err(_) => {}
    }
    let mut input = std::fs::File::open(src)?;
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(dst)?;
    let result = std::io::copy(&mut input, &mut file).and_then(|_| file.flush());
    if result.is_err() {
        drop(file);
        let _ = std::fs::remove_file(dst);
    }
    result
}

/// Giữ cùng hậu tố cho media, ảnh, caption và ghi công. Chỉ công bố media
/// sau các tệp đi kèm, thu hồi đúng những tệp vừa tạo nếu phải thử tên khác.
pub(super) fn headless_save(dir: &std::path::Path, output: &std::path::Path) -> std::io::Result<PathBuf> {
    let stem = output.file_stem().unwrap_or_default().to_string_lossy();
    let ext = output.extension().unwrap_or_default().to_string_lossy();
    let mut files = Vec::new();
    for suffix in ["jpg", "txt", "credits.txt"] {
        let side = output.with_file_name(format!("{stem}.{suffix}"));
        if side.try_exists()? {
            files.push((side, suffix));
        }
    }
    files.push((output.to_owned(), &ext));
    for n in 1u64.. {
        let name = if n == 1 { stem.to_string() } else { format!("{stem} ({n})") };
        let mut created = Vec::new();
        let mut collision = false;
        for (src, suffix) in &files {
            let dest = dir.join(format!("{name}.{suffix}"));
            if let Err(e) = publish_new(src, &dest) {
                for path in created.drain(..) {
                    std::fs::remove_file(path)?;
                }
                if e.kind() != std::io::ErrorKind::AlreadyExists {
                    return Err(e);
                }
                collision = true;
                break;
            }
            created.push(dest);
        }
        if !collision {
            return Ok(dir.join(format!("{name}.{ext}")));
        }
    }
    unreachable!()
}

/// Copy output vào kho lưu trữ: ./library/<job_id>/<preset_id>__<filename>.
pub(super) fn library_save(job_id: &Uuid, preset_id: &str, out_path: &std::path::Path) -> Result<(), String> {
    let dir = library_dir().join(job_id.to_string());
    std::fs::create_dir_all(&dir).map_err(|e| format!("tạo thư mục kho: {e}"))?;
    let filename = out_path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let dest = dir.join(format!("{preset_id}__{filename}"));
    std::fs::copy(out_path, dest).map(|_| ()).map_err(|e| format!("copy: {e}"))
}
