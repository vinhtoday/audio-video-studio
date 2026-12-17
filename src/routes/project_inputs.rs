//! Đọc và sửa danh sách file đầu vào của dự án: nhận multipart vào thư mục
//! tạm, đổi tên theo vai trò, thêm/xoá file rồi chép vào `media/`
//! (nguyên văn từ `project.rs`).


use std::path::{Path, PathBuf};

use crate::jobs::{JobOptions, JobRequest};

use axum::extract::{Multipart};

use crate::error::{AppError, AppResult};

use crate::project::{
    INPUT_ROLES,
    InputFile,
    MEDIA_DIR,
    Project,
    ProjectInputs,
    clean_ext,
    inside_path,
    media_name,
    write_stored,
};

use super::{Validated, read_multipart};

/// Request sau khi đọc multipart của API dự án: file mới đã nằm trong thư mục
/// tạm với tên theo vai trò, sẵn sàng chuyển vào `media/`.
pub(super) struct Incoming {
    /// Chỉ gồm các vai trò có file mới; `path` tương đối `media/<tên>`.
    pub(super) inputs: ProjectInputs,
    /// Cùng các file đó nhưng bằng đường dẫn tuyệt đối trong thư mục tạm —
    /// dùng để kiểm tra (ffprobe) và để chuyển vào `media/`.
    pub(super) req: JobRequest,
    /// Field text `name` (tên dự án).
    pub(super) name: Option<String>,
    /// Các mục cần gỡ (field text `remove`, cách nhau bởi dấu phẩy): tên vai
    /// trò hoặc đường dẫn/tên file trong `media/`.
    pub(super) remove: Vec<String>,
    /// Field `options` (JSON) nếu có.
    pub(super) options: Option<JobOptions>,
}

/// Giá trị đầu tiên khác rỗng của một field text phụ trong multipart.
pub(super) fn extra_text<'a>(extra: &'a [(String, String)], key: &str) -> Option<&'a str> {
    extra.iter().find(|(k, v)| k == key && !v.is_empty()).map(|(_, v)| v.as_str())
}

/// Mục `remove` trỏ tới file nào của dự án: cả vai trò, hoặc đúng một file.
#[derive(Debug, PartialEq, Eq)]
enum RemoveMatch {
    /// Cả vai trò (`videos`, `bgm`…).
    Role(&'static str),
    /// Một file trong vai trò danh sách; `Some(i)` = vị trí trong danh sách
    /// (cần để sửa chỉ số của `audio_trim` khi gỡ audio).
    File { list: &'static str, index: Option<usize> },
}

/// Đối chiếu một mục của field `remove` với inputs: tên vai trò, hoặc đường
/// dẫn/tên file trong `media/` (vd `media/audio_001.wav`, `audio_001.wav`).
fn find_remove_target(inputs: &ProjectInputs, target: &str) -> Option<RemoveMatch> {
    if let Some(role) = INPUT_ROLES.iter().copied().find(|r| *r == target) {
        return Some(RemoveMatch::Role(role));
    }
    let is_target = |f: &InputFile| {
        f.path == target || Path::new(&f.path).file_name().map(|n| n == target).unwrap_or(false)
    };
    for (list, files) in [("videos", &inputs.videos), ("audios", &inputs.audios)] {
        if let Some(index) = files.iter().position(is_target) {
            return Some(RemoveMatch::File { list, index: Some(index) });
        }
    }
    for (list, slot) in [("bgm", &inputs.bgm), ("subtitle", &inputs.subtitle), ("logo", &inputs.logo), ("font", &inputs.font)] {
        if slot.as_ref().is_some_and(is_target) {
            return Some(RemoveMatch::File { list, index: None });
        }
    }
    // M3: gỡ ảnh thẻ riêng theo đúng khoá "part_image_<n>".
    if let Some(f) = inputs.part_images.get(target) {
        if is_target(f) {
            return Some(RemoveMatch::File { list: "part_image", index: None });
        }
    }
    None
}

/// Gỡ mục `remove` khỏi inputs (chưa xoá file trên đĩa — caller gom lại để
/// xoá sau khi mọi kiểm tra qua). Gỡ một audio thì `audio_trim` của file đó
/// bị bỏ và các mục phía sau lùi một chỉ số. Lỗi khi mục không có trong dự án.
pub(super) fn remove_target(inputs: &mut ProjectInputs, options: &mut JobOptions, target: &str) -> Result<Vec<InputFile>, String> {
    let matched = find_remove_target(inputs, target).ok_or_else(|| {
        format!(
            "\"{target}\" không có trong dự án nên không gỡ được (nhập tên vai trò — videos, audios, bgm, subtitle, logo, font — \
             hoặc đường dẫn/tên file trong media/, vd media/audio_001.wav)."
        )
    })?;
    Ok(match matched {
        RemoveMatch::Role(role) => {
            if role == "audios" {
                options.audio_trim.clear();
            }
            take_role(inputs, role)
        }
        RemoveMatch::File { list, index } => match (list, index) {
            ("videos", Some(i)) => vec![inputs.videos.remove(i)],
            ("audios", Some(i)) => {
                options.audio_trim.retain(|t| t.index != i);
                for t in &mut options.audio_trim {
                    if t.index > i {
                        t.index -= 1;
                    }
                }
                vec![inputs.audios.remove(i)]
            }
            ("part_image", None) => {
                // Gỡ đúng ảnh của phần được nêu trong tên mục.
                let key = Path::new(target).file_name().and_then(|n| n.to_str()).unwrap_or(target);
                inputs.part_images.remove(key).into_iter().collect()
            }
            ("bgm", None) => inputs.bgm.take().into_iter().collect(),
            ("subtitle", None) => inputs.subtitle.take().into_iter().collect(),
            ("logo", None) => inputs.logo.take().into_iter().collect(),
            ("font", None) => inputs.font.take().into_iter().collect(),
            _ => Vec::new(),
        },
    })
}

/// Tách field `remove` (`"bgm,media/audio_001.wav"`, có thể lặp lại) thành
/// danh sách mục cần gỡ — tên vai trò, hoặc đường dẫn/tên file trong `media/`
/// — bỏ mục rỗng và trùng. Mục không có trong dự án → lỗi rõ ràng lúc áp dụng
/// ([`remove_target`]), không âm thầm bỏ qua.
pub(super) fn parse_remove(extra: &[(String, String)]) -> Vec<String> {
    let mut targets: Vec<String> = Vec::new();
    for (_, raw) in extra.iter().filter(|(k, _)| k == "remove") {
        for target in raw.split(',') {
            let target = target.trim();
            if !target.is_empty() && !targets.iter().any(|t| t == target) {
                targets.push(target.to_string());
            }
        }
    }
    targets
}

/// Thêm file mới của một vai trò danh sách (videos/audios) vào SAU file cũ,
/// đánh số tiếp tên file (`audio_002.wav`…) để không đè file đang có. Thứ tự
/// file cũ giữ nguyên nên `audio_trim` theo `index` vẫn trúng file.
pub(super) fn append_list(
    media: &Path,
    existing: &mut Vec<InputFile>,
    files: Vec<InputFile>,
    prefix: &str,
) -> Result<Vec<InputFile>, String> {
    // Bước 1 — mọi file mới chuyển sang tên tạm riêng (`.incoming-<k>`): tên
    // đích của một file (đánh số tiếp file cũ) có thể đang là tên tạm của một
    // file mới khác chưa xử lý (vd cũ 1 file, mới 2 file: `audio_000` →
    // `audio_001` đè lên file thứ hai nếu đổi tên trực tiếp).
    let mut staged_tmp: Vec<(PathBuf, Option<String>, String)> = Vec::with_capacity(files.len());
    for (k, f) in files.into_iter().enumerate() {
        let staged = Path::new(&f.path).file_name().map(|n| media.join(n)).unwrap_or_default();
        let ext = clean_ext(&f.path);
        let tmp = media.join(format!(".incoming-{k}"));
        std::fs::rename(&staged, &tmp).map_err(|e| format!("Đổi tên {}: {e}", staged.display()))?;
        staged_tmp.push((tmp, f.label, ext));
    }
    // Bước 2 — đặt tên cuối cùng, đánh số tiếp sau file cũ.
    let mut added = Vec::with_capacity(staged_tmp.len());
    for (k, (tmp, label, ext)) in staged_tmp.into_iter().enumerate() {
        let name = media_name(prefix, existing.len() + k, &ext);
        std::fs::rename(&tmp, media.join(&name)).map_err(|e| format!("Đổi tên {}: {e}", tmp.display()))?;
        added.push(InputFile { path: format!("{MEDIA_DIR}/{name}"), label });
    }
    existing.extend(added.iter().cloned());
    Ok(added)
}

/// Đổi tên danh sách file cùng một vai trò thành `<prefix>_000.<ext>`… ngay
/// trong `media`; trả về các mục input tương ứng.
pub(super) fn rename_list(
    media: &Path,
    paths: &mut [PathBuf],
    names: &[String],
    prefix: &str,
) -> Result<Vec<InputFile>, String> {
    let mut out = Vec::with_capacity(paths.len());
    for (i, (p, name)) in paths.iter_mut().zip(names.iter()).enumerate() {
        let new_name = media_name(prefix, i, &clean_ext(name));
        let dst = media.join(&new_name);
        std::fs::rename(&*p, &dst).map_err(|e| format!("Đổi tên {}: {e}", p.display()))?;
        *p = dst.clone();
        out.push(InputFile {
            path: format!("{MEDIA_DIR}/{new_name}"),
            // Tên rỗng (trình duyệt không gửi filename) → để trống, hiển thị lấy tên file.
            label: (!name.trim().is_empty()).then(|| name.clone()),
        });
    }
    Ok(out)
}

/// Như [`rename_list`] cho vai trò đúng một file (`bgm.mp3`, `subtitle.srt`…).
/// `label` là tên hiển thị; đuôi file lấy từ `label`, thiếu thì lấy từ tên file tạm.
pub(super) fn rename_one(
    media: &Path,
    slot: &mut Option<PathBuf>,
    label: &str,
    base: &str,
) -> Result<Option<InputFile>, String> {
    let Some(p) = slot.as_mut() else {
        return Ok(None);
    };
    let ext = clean_ext(label);
    let ext = if ext.is_empty() { clean_ext(&p.to_string_lossy()) } else { ext };
    let new_name = if ext.is_empty() { base.to_string() } else { format!("{base}.{ext}") };
    let dst = media.join(&new_name);
    std::fs::rename(&*p, &dst).map_err(|e| format!("Đổi tên {}: {e}", p.display()))?;
    *p = dst.clone();
    Ok(Some(InputFile {
        path: format!("{MEDIA_DIR}/{new_name}"),
        label: (!label.trim().is_empty()).then(|| label.to_string()),
    }))
}

/// Đọc multipart của API dự án vào `media` (thư mục tạm) bằng đúng bộ quy tắc
/// nhận file của `POST /api/jobs`, rồi đổi tên file theo vai trò.
pub(super) async fn read_incoming(multipart: &mut Multipart, media: &Path) -> AppResult<Incoming> {
    tokio::fs::create_dir_all(media)
        .await
        .map_err(|e| AppError::internal(format!("Không tạo được thư mục tạm: {e}")))?;
    let mut req = JobRequest::default();
    let mut options: Option<JobOptions> = None;
    let mut extra: Vec<(String, String)> = Vec::new();
    read_multipart(
        multipart,
        media,
        &mut req.video_paths,
        &mut req.video_names,
        &mut req.audio_paths,
        &mut req.audio_names,
        &mut options,
        &mut req.uploads,
        &mut extra,
    )
    .await?;

    let mut inputs = ProjectInputs {
        videos: rename_list(media, &mut req.video_paths, &req.video_names, "video_").map_err(AppError::internal)?,
        audios: rename_list(media, &mut req.audio_paths, &req.audio_names, "audio_").map_err(AppError::internal)?,
        ..ProjectInputs::default()
    };
    inputs.bgm = rename_one(media, &mut req.uploads.bgm, extra_text(&extra, "bgm_name").unwrap_or_default(), "bgm")
        .map_err(AppError::internal)?;
    inputs.subtitle = rename_one(
        media,
        &mut req.uploads.subtitle,
        extra_text(&extra, "subtitle_name").unwrap_or("subtitle.srt"),
        "subtitle",
    )
    .map_err(AppError::internal)?;
    inputs.logo = rename_one(media, &mut req.uploads.logo, extra_text(&extra, "logo_name").unwrap_or("logo.png"), "logo")
        .map_err(AppError::internal)?;
    // M3: ảnh thẻ tiêu đề — dùng chung 1 file, riêng từng phần theo khoá
    // "part_image_<index>" (tham chiếu tương đối trong media/).
    inputs.part_title_image = rename_one(
        media,
        &mut req.uploads.part_title_image,
        extra_text(&extra, "part_title_image_name").unwrap_or("part_title.png"),
        "part_title_image",
    )
    .map_err(AppError::internal)?;
    let mut part_images = std::collections::BTreeMap::new();
    for (i, pth) in req.uploads.part_images.iter_mut() {
        let orig = extra_text(&extra, &format!("part_image_{i}_name"))
            .unwrap_or(&format!("part_image_{i}.png"))
            .to_string();
        let ext = clean_ext(&orig);
        let base = if ext.is_empty() { format!("part_image_{i}") } else { format!("part_image_{i}.{ext}") };
        let dst = media.join(&base);
        std::fs::rename(&*pth, &dst).map_err(|e| AppError::internal(format!("Đổi tên ảnh thẻ phần {i}: {e}")))?;
        *pth = dst;
        part_images.insert(format!("part_image_{i}"), InputFile { path: format!("{MEDIA_DIR}/{base}"), label: Some(orig) });
    }
    inputs.part_images = part_images;
    // Font: `read_multipart` đã đặt tên `font_<id đã làm sạch>`; dự án chỉ lưu
    // một file font — id (khóa của `uploads.fonts`) giữ nguyên để khớp với
    // `options.text.font`.
    if req.uploads.fonts.len() > 1 {
        return Err(AppError::bad_request("Dự án chỉ lưu được 1 file font."));
    }
    if let Some((id, path)) = req.uploads.fonts.iter_mut().next() {
        let ext = clean_ext(id);
        let new_name = if ext.is_empty() { "font".to_string() } else { format!("font.{ext}") };
        let dst = media.join(&new_name);
        std::fs::rename(&*path, &dst).map_err(|e| AppError::internal(format!("Đổi tên font: {e}")))?;
        *path = dst.clone();
        inputs.font = Some(InputFile {
            path: format!("{MEDIA_DIR}/{new_name}"),
            label: (!id.trim().is_empty()).then(|| id.clone()),
        });
    }
    Ok(Incoming { inputs, req, name: extra_text(&extra, "name").map(str::to_string), remove: parse_remove(&extra), options })
}

/// Kiểm tra file + options của một lần lưu dự án theo đúng quy tắc của
/// `POST /api/jobs`: audio bắt buộc (≤ 16 file), video trừ khi chỉ tách âm
/// thanh, tham số trong khoảng, trim đo được, phụ đề/logo có file… Trả về
/// options đã chuẩn hoá để ghi vào project.json (encoder giữ nguyên lựa chọn
/// của người dùng — chọn encoder theo máy là việc của lúc render).
pub(super) async fn check_incoming(req: &JobRequest, options: JobOptions) -> AppResult<JobOptions> {
    crate::routes::check_inputs(req)?;
    let Validated { options, .. } = crate::routes::validate_job_options(&req.audio_paths, options, &req.uploads).await?;
    Ok(options)
}

/// Các vai trò có file mới trong request, kèm file của vai trò đó.
pub(super) fn new_roles(inputs: &ProjectInputs) -> Vec<(&'static str, Vec<InputFile>)> {
    let mut roles = Vec::new();
    if !inputs.videos.is_empty() {
        roles.push(("videos", inputs.videos.clone()));
    }
    if !inputs.audios.is_empty() {
        roles.push(("audios", inputs.audios.clone()));
    }
    for (role, file) in [
        ("bgm", &inputs.bgm),
        ("subtitle", &inputs.subtitle),
        ("logo", &inputs.logo),
        ("font", &inputs.font),
        ("part_title_image", &inputs.part_title_image),
    ] {
        if let Some(f) = file {
            roles.push((role, vec![f.clone()]));
        }
    }
    if !inputs.part_images.is_empty() {
        // Ảnh thẻ từng phần đi theo "part_image_<index>" — coi như file mới
        // của vai trò dùng chung để API dự án copy đủ media.
        roles.push(("part_title_image", inputs.part_images.values().cloned().collect()));
    }
    roles
}

/// Gỡ hẳn một vai trò khỏi inputs; trả về các mục bị gỡ.
pub(super) fn take_role(inputs: &mut ProjectInputs, role: &str) -> Vec<InputFile> {
    match role {
        "videos" => std::mem::take(&mut inputs.videos),
        "audios" => std::mem::take(&mut inputs.audios),
        "bgm" => inputs.bgm.take().into_iter().collect(),
        "subtitle" => inputs.subtitle.take().into_iter().collect(),
        "logo" => inputs.logo.take().into_iter().collect(),
        "font" => inputs.font.take().into_iter().collect(),
        "part_title_image" => {
            let mut out = inputs.part_title_image.take().into_iter().collect::<Vec<_>>();
            out.extend(std::mem::take(&mut inputs.part_images).into_values());
            out
        }
        _ => Vec::new(),
    }
}

/// Gán file mới cho một vai trò (vai trò một file chỉ nhận mục đầu tiên).
pub(super) fn set_role(inputs: &mut ProjectInputs, role: &str, files: Vec<InputFile>) {
    match role {
        "videos" => inputs.videos = files,
        "audios" => inputs.audios = files,
        "bgm" => inputs.bgm = files.into_iter().next(),
        "subtitle" => inputs.subtitle = files.into_iter().next(),
        "logo" => inputs.logo = files.into_iter().next(),
        "font" => inputs.font = files.into_iter().next(),
        "part_title_image" => inputs.part_title_image = files.into_iter().next(),
        _ => {}
    }
}

/// File trong `media/` của một mục input (chỉ khi `path` là đường dẫn tương
/// đối an toàn nằm trong `media/`); đường dẫn tuyệt đối hoặc trỏ ra ngoài
/// dự án không bao giờ bị đụng tới.
pub(super) fn media_file_of(dir: &Path, f: &InputFile) -> Option<PathBuf> {
    let rel = inside_path(&f.path)?;
    rel.starts_with(MEDIA_DIR).then(|| dir.join(rel))
}

/// Tổng dung lượng các file sẽ bị gỡ (chưa xoá — dùng để kiểm tra giới hạn).
pub(super) fn media_bytes(dir: &Path, files: &[InputFile]) -> u64 {
    files
        .iter()
        .filter_map(|f| media_file_of(dir, f))
        .filter_map(|p| std::fs::symlink_metadata(&p).ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

/// Xoá file trong `media/` của các mục bị gỡ khỏi dự án. File đang được một
/// job render dùng không bị ảnh hưởng (job làm việc trên bản chép riêng).
pub(super) fn remove_media_files(dir: &Path, files: &[InputFile]) {
    for f in files {
        if let Some(p) = media_file_of(dir, f) {
            match std::fs::symlink_metadata(&p) {
                Ok(m) if m.is_file() => {
                    let _ = std::fs::remove_file(&p);
                }
                _ => {}
            }
        }
    }
}

/// Dọn thư mục tạm; không còn nữa thì coi như đã dọn xong.
pub(super) async fn remove_dir_quiet(dir: &Path) {
    if let Err(e) = tokio::fs::remove_dir_all(dir).await {
        if e.kind() != std::io::ErrorKind::NotFound {
            tracing::warn!(target: "radio_video_merger::project", "Không xoá được thư mục tạm {dir:?}: {e}");
        }
    }
}

/// Chuyển các file mới của lần PUT (`fresh`, đang trong thư mục tạm) vào
/// `media/` của dự án rồi ghi `project.json` (caller đã kiểm tra giới hạn xong).
pub(super) fn commit_update(
    root: &Path,
    slug: &str,
    staging: &Path,
    dir: &Path,
    doc: &Project,
    old_files: &[InputFile],
    fresh: &[InputFile],
) -> Result<(), String> {
    remove_media_files(dir, old_files);
    let media = dir.join(MEDIA_DIR);
    std::fs::create_dir_all(&media).map_err(|e| format!("Không tạo được thư mục media: {e}"))?;
    for f in fresh {
        let name = Path::new(&f.path).file_name().unwrap_or_default();
        let src = staging.join(MEDIA_DIR).join(name);
        std::fs::rename(&src, media.join(name)).map_err(|e| format!("Không chuyển được file vào media: {e}"))?;
    }
    write_stored(root, slug, doc)
}
