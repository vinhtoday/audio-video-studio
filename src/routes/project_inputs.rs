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
    PROJECT_FILE,
    Project,
    ProjectInputs,
    clean_ext,
    inside_path,
    list_stored,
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
    PartImage(String),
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
    for (list, slot) in [("bgm", &inputs.bgm), ("subtitle", &inputs.subtitle), ("logo", &inputs.logo), ("font", &inputs.font), ("part_title_image", &inputs.part_title_image)] {
        if slot.as_ref().is_some_and(is_target) {
            return Some(RemoveMatch::File { list, index: None });
        }
    }
    inputs.part_images.iter()
        .find(|(key, file)| key.as_str() == target || is_target(file))
        .map(|(key, _)| RemoveMatch::PartImage(key.clone()))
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
        RemoveMatch::PartImage(key) => inputs.part_images.remove(&key).into_iter().collect(),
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
            ("part_title_image", None) => inputs.part_title_image.take().into_iter().collect(),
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
    // Sau khi gỡ một file ở giữa, độ dài danh sách không còn là số thứ
    // tự trống. Giữ nguyên tên file còn dùng và bỏ qua mọi số đã cấp.
    let occupied: std::collections::HashSet<usize> = existing.iter().filter_map(|file| {
        Path::new(&file.path).file_stem()?.to_str()?.to_ascii_lowercase()
            .strip_prefix(prefix)?.parse().ok()
    }).collect();
    let mut next = existing.len();
    let mut added = Vec::with_capacity(staged_tmp.len());
    for (tmp, label, ext) in staged_tmp {
        while occupied.contains(&next) {
            next += 1;
        }
        let name = media_name(prefix, next, &ext);
        next += 1;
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
    // Ảnh riêng được áp theo từng khoá trong apply_update, độc lập với ảnh chung.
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
        "part_title_image" => inputs.part_title_image.take().into_iter().collect(),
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
/// Chỉ còn dùng trong test — đường lưu thật đi qua [`commit_update`].
#[cfg(test)]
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

/// Tên file media do app sinh — chỉ các tên này mới bị coi là "mồ côi" khi
/// `project.json` không còn tham chiếu: `video_000.mp4`, `audio_001`,
/// `bgm.mp3`, `bgm-2.mp3`, `subtitle.srt`, `logo.png`, `font.ttf`,
/// `part_title_image.png`, `part_image_2.png`, `part_image_2-2.png`.
/// File người dùng tự chép vào `media/` với tên khác không bao giờ bị đụng tới.
pub(super) fn is_managed_media_name(name: &str) -> bool {
    let (stem, ext) = match name.split_once('.') {
        Some((s, e)) => (s, Some(e)),
        None => (name, None),
    };
    if ext.is_some_and(|e| e.is_empty() || !e.chars().all(|c| c.is_ascii_alphanumeric())) {
        return false;
    }
    // `bgm-2` → `bgm`; `part_image_2-2` → `part_image_2`.
    let base = match stem.rsplit_once('-') {
        Some((b, n)) if !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()) && n.parse::<u32>().is_ok() => b,
        _ => stem,
    };
    let numbered = |prefix: &str| {
        base.strip_prefix(prefix).is_some_and(|d| !d.is_empty() && d.bytes().all(|c| c.is_ascii_digit()))
    };
    numbered("video_")
        || numbered("audio_")
        || numbered("part_image_")
        || matches!(base, "bgm" | "subtitle" | "logo" | "font" | "part_title_image")
}

/// Mọi file trong `media/` mà `project.json` tham chiếu (tên file) — bộ "còn
/// dùng" của một dự án.
pub(super) fn referenced_media_names(dir: &Path, doc: &Project) -> std::collections::HashSet<String> {
    let mut names = std::collections::HashSet::new();
    let abs_media = dir.join(MEDIA_DIR);
    let mut push = |f: &InputFile| {
        // Đường dẫn tương đối trong `media/` (bình thường), hoặc tuyệt đối nhưng
        // trỏ THẲNG vào `media/` của chính dự án này (validate chỉ cảnh báo) — vẫn
        // là file của dự án, không được coi là mồ côi. Ngoài ra (tuyệt đối trỏ ra
        // nơi khác) không phải file của `media/`.
        let absolute_in_media = Path::new(&f.path).is_absolute() && Path::new(&f.path).parent() == Some(abs_media.as_path());
        if absolute_in_media || inside_path(&f.path).is_some_and(|rel| rel.starts_with(MEDIA_DIR)) {
            if let Some(n) = Path::new(&f.path).file_name().map(|n| n.to_string_lossy().into_owned()) {
                names.insert(n);
            }
        }
    };
    for f in doc.inputs.videos.iter().chain(&doc.inputs.audios) {
        push(f);
    }
    for f in [&doc.inputs.bgm, &doc.inputs.subtitle, &doc.inputs.logo, &doc.inputs.font, &doc.inputs.part_title_image]
        .into_iter()
        .flatten()
    {
        push(f);
    }
    for f in doc.inputs.part_images.values() {
        push(f);
    }
    names
}

/// Bước của một lần lưu dự án — điểm chèn lỗi trong test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CommitStep {
    /// Chuyển file mới thứ `k` (0-based) từ thư mục tạm vào `media/`.
    Move(usize),
    /// Ghi `project.json` bản mới.
    Metadata,
    /// Xoá file cũ thứ `k` sau khi `project.json` đã đổi.
    Purge(usize),
}

/// Lỗi giả lập "tiến trình bị tắt đột ngột": commit dừng NGAY mà không lăn
/// ngược, để lại đúng trạng thái đĩa như lúc bị tắt — test khởi động lại.
#[derive(Debug)]
pub(super) struct SimulatedCrash;

impl std::fmt::Display for SimulatedCrash {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("tắt đột ngột (giả lập)")
    }
}

impl std::error::Error for SimulatedCrash {}

#[cfg(test)]
pub(super) fn simulated_crash() -> std::io::Error {
    std::io::Error::other(SimulatedCrash)
}

fn is_simulated_crash(e: &std::io::Error) -> bool {
    e.get_ref().is_some_and(|r| r.is::<SimulatedCrash>())
}

/// Lỗi lưu dự án: thông điệp hiển thị được + lỗi đĩa gốc (để map sang 507 khi
/// hết dung lượng).
#[derive(Debug)]
pub(super) struct CommitError {
    pub message: String,
    io: Option<std::io::Error>,
}

impl CommitError {
    fn io(message: impl Into<String>, e: std::io::Error) -> Self {
        Self { message: format!("{}: {e}", message.into()), io: Some(e) }
    }

    /// Hết chỗ ghi: ENOSPC / EDQUOT của từng hệ điều hành, hoặc lỗi ghi được
    /// một phần (write trả 0 byte).
    pub(super) fn is_disk_full(&self) -> bool {
        self.io.as_ref().is_some_and(|e| {
            if e.kind() == std::io::ErrorKind::WriteZero {
                return true;
            }
            // ENOSPC: Linux/macOS 28, Windows ERROR_DISK_FULL 112 / ERROR_HANDLE_DISK_FULL 39;
            // EDQUOT: Linux 122, macOS 69, Windows ERROR_NOT_ENOUGH_QUOTA 1816.
            matches!(e.raw_os_error(), Some(28 | 112 | 39 | 122 | 69 | 1816))
        })
    }
}

/// Tên file mới không đè bất kỳ file nào đang có trong `media/` (kể cả file cũ
/// của dự án) và không trùng file mới khác của lần lưu: `bgm.mp3` đang có →
/// `bgm-2.mp3`, rồi `-3`… Đuôi file giữ nguyên.
pub(super) fn free_media_name(media: &Path, taken: &mut std::collections::HashSet<String>, name: &str) -> String {
    let (stem, ext) = match name.split_once('.') {
        Some((s, e)) => (s.to_string(), format!(".{e}")),
        None => (name.to_string(), String::new()),
    };
    let candidate = |k: u32| if k == 1 { format!("{stem}{ext}") } else { format!("{stem}-{k}{ext}") };
    let mut k = 1;
    let mut name = candidate(k);
    while taken.contains(&name) || media.join(&name).exists() {
        k += 1;
        name = candidate(k);
    }
    taken.insert(name.clone());
    name
}

/// Đổi đường dẫn một file trong inputs (mọi vai trò) sang tên mới trong `media/`.
fn relocate(doc: &mut Project, from: &str, to: &str) {
    let patch = |f: &mut InputFile| {
        if f.path == from {
            f.path = to.to_string();
        }
    };
    for f in doc.inputs.videos.iter_mut().chain(doc.inputs.audios.iter_mut()) {
        patch(f);
    }
    for f in [&mut doc.inputs.bgm, &mut doc.inputs.subtitle, &mut doc.inputs.logo, &mut doc.inputs.font, &mut doc.inputs.part_title_image]
        .into_iter()
        .flatten()
    {
        patch(f);
    }
    for f in doc.inputs.part_images.values_mut() {
        patch(f);
    }
}

/// Xoá file mồ côi trong `media/`: file do app sinh ([`is_managed_media_name`])
/// mà `project.json` không tham chiếu — tàn dư của lần lưu bị tắt đột ngột
/// (file mới đã chuyển vào nhưng chưa kịp ghi JSON, hoặc file cũ sau khi JSON
/// đã đổi nhưng chưa kịp dọn). Không bao giờ đụng file khác. Trả về số file đã
/// xoá. Chạy dưới `PROJECTS_LOCK` (lúc lưu) hoặc lúc khởi động (chưa có request).
pub(super) fn sweep_orphan_media(dir: &Path, doc: &Project) -> usize {
    let media = dir.join(MEDIA_DIR);
    let kept = referenced_media_names(dir, doc);
    let Ok(entries) = std::fs::read_dir(&media) else { return 0 };
    let mut removed = 0;
    for e in entries.flatten() {
        let Ok(name) = e.file_name().into_string() else { continue };
        if kept.contains(&name) || !is_managed_media_name(&name) {
            continue;
        }
        // Chỉ file thường (symlink trong media không phải của app — để yên).
        if !e.file_type().map(|t| t.is_file()).unwrap_or(false) {
            continue;
        }
        match std::fs::remove_file(e.path()) {
            Ok(()) => removed += 1,
            Err(err) => tracing::warn!(
                target: "radio_video_merger::project",
                "Không xoá được file mồ côi {}: {err}",
                e.path().display()
            ),
        }
    }
    if removed > 0 {
        tracing::info!(target: "radio_video_merger::project", "Đã dọn {removed} file mồ côi khỏi {}", media.display());
    }
    removed
}

/// Xoá mọi thư mục tạm `.incoming-*` còn sót trong kho dự án (bị tắt đột ngột
/// giữa lúc nhận file, hoặc lỗi không dọn được ở bản cũ) — gọi lúc khởi động,
/// khi chưa có request nào đang nhận file.
pub(crate) fn sweep_staging_dirs(root: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(root) else { return 0 };
    let mut removed = 0;
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with(".incoming-") && e.path().is_dir() {
            match std::fs::remove_dir_all(e.path()) {
                Ok(()) => removed += 1,
                Err(err) => tracing::warn!(target: "radio_video_merger::project", "Không xoá được thư mục tạm {}: {err}", e.path().display()),
            }
        }
    }
    if removed > 0 {
        tracing::info!(target: "radio_video_merger::project", "Đã xoá {removed} thư mục tạm còn sót khỏi {}", root.display());
    }
    removed
}

/// Dọn file mồ côi của mọi dự án trong kho — gọi lúc khởi động.
pub(crate) fn sweep_all_projects(root: &Path) -> usize {
    let (items, _) = list_stored(root);
    items.iter().map(|p| sweep_orphan_media(&root.join(&p.slug), &p.doc)).sum()
}

/// Chuyển các file mới của lần PUT (`fresh`, đang trong thư mục tạm) vào
/// `media/` rồi ghi `project.json` — **điểm commit là lượt ghi JSON**:
///
/// 1. Mỗi file mới nhận tên không đè file cũ ([`free_media_name`]) rồi chuyển
///    vào `media/` (rename cùng ổ — không tốn thêm chỗ). Lỗi ở bước nào → xoá
///    các file mới đã chuyển; bộ cũ + `project.json` cũ còn nguyên.
/// 2. Ghi `project.json` (file tạm + fsync + rename). Lỗi (kể cả hết đĩa) →
///    lăn ngược như trên.
/// 3. Chỉ sau khi JSON mới đã xuống đĩa mới xoá file cũ (`old_files`) và dọn
///    file mồ côi. Bị tắt đột ngột ở giữa: trước bước 2 → bộ cũ; sau bước 2 →
///    bộ mới — hai bộ đều đầy đủ, file thừa được dọn ở lần lưu sau hoặc lúc
///    khởi động.
///
/// `hook` nhận từng bước (test chèn lỗi); `doc` nhận tên file cuối cùng.
pub(super) fn commit_update(
    root: &Path,
    slug: &str,
    staging: &Path,
    dir: &Path,
    doc: &mut Project,
    old_files: &[InputFile],
    fresh: &[InputFile],
) -> Result<(), CommitError> {
    commit_update_with(root, slug, staging, dir, doc, old_files, fresh, &|_| Ok(()))
}

#[allow(clippy::too_many_arguments)] // tham số kiểm thử `hook` thêm vào đúng một vai trò
pub(super) fn commit_update_with(
    root: &Path,
    slug: &str,
    staging: &Path,
    dir: &Path,
    doc: &mut Project,
    old_files: &[InputFile],
    fresh: &[InputFile],
    hook: &dyn Fn(CommitStep) -> std::io::Result<()>,
) -> Result<(), CommitError> {
    let media = dir.join(MEDIA_DIR);
    std::fs::create_dir_all(&media).map_err(|e| CommitError::io("Không tạo được thư mục media", e))?;
    // Tên cuối cùng của từng file mới — không đè gì có sẵn, không trùng nhau.
    let mut taken: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut plan: Vec<(PathBuf, String)> = Vec::with_capacity(fresh.len());
    for f in fresh {
        let name = Path::new(&f.path).file_name().unwrap_or_default().to_string_lossy().into_owned();
        let final_name = free_media_name(&media, &mut taken, &name);
        plan.push((staging.join(MEDIA_DIR).join(&name), final_name));
    }
    // project.json bản mới trỏ tên cuối cùng ngay từ trước khi ghi.
    for (f, (_, final_name)) in fresh.iter().zip(&plan) {
        relocate(doc, &f.path, &format!("{MEDIA_DIR}/{final_name}"));
    }

    // 1. Chuyển file mới vào media/. Lỗi → xoá file đã chuyển, bộ cũ nguyên vẹn.
    let mut moved: Vec<PathBuf> = Vec::with_capacity(plan.len());
    // Lăn ngược: xoá mọi file mới đã chuyển vào (chưa được project.json nào tham
    // chiếu) rồi trả lỗi kèm nguyên lỗi đĩa gốc.
    let rollback = |moved: Vec<PathBuf>, message: String, io: Option<std::io::Error>| {
        for p in &moved {
            let _ = std::fs::remove_file(p);
        }
        Err(CommitError { message, io })
    };
    for (k, (src, final_name)) in plan.iter().enumerate() {
        if let Err(e) = hook(CommitStep::Move(k)) {
            if is_simulated_crash(&e) {
                return Err(CommitError::io("Bị tắt đột ngột khi chuyển file mới vào media", e));
            }
            return rollback(moved, format!("Không chuyển được file vào media: {e}"), Some(e));
        }
        let dst = media.join(final_name);
        if let Err(e) = std::fs::rename(src, &dst) {
            return rollback(moved, format!("Không chuyển được file vào media: {e}"), Some(e));
        }
        moved.push(dst);
    }

    // 2. Điểm commit: ghi project.json bản mới.
    if let Err(e) = hook(CommitStep::Metadata) {
        if is_simulated_crash(&e) {
            return Err(CommitError::io("Bị tắt đột ngột trước khi ghi project.json", e));
        }
        return rollback(moved, format!("Không ghi được {PROJECT_FILE}: {e}"), Some(e));
    }
    if let Err(e) = write_stored(root, slug, doc) {
        return rollback(moved, format!("Không ghi được {PROJECT_FILE}: {e}"), Some(e));
    }

    // 3. JSON mới đã xuống đĩa → mới dọn file cũ (chỉ file không còn được tham
    //    chiếu) rồi quét file mồ côi. Hai bước này là "best effort": lỗi chỉ
    //    được ghi log, lần quét sau (lưu tiếp theo / khởi động) sẽ dọn nốt.
    let kept = referenced_media_names(dir, doc);
    let stale: Vec<PathBuf> = old_files
        .iter()
        .filter_map(|f| media_file_of(dir, f))
        .filter(|p| !p.file_name().map(|n| kept.contains(n.to_string_lossy().as_ref())).unwrap_or(false))
        .collect();
    for (k, p) in stale.iter().enumerate() {
        if let Err(e) = hook(CommitStep::Purge(k)) {
            if is_simulated_crash(&e) {
                return Err(CommitError::io("Bị tắt đột ngột khi dọn file cũ", e));
            }
            continue;
        }
        match std::fs::remove_file(p) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => tracing::warn!(target: "radio_video_merger::project", "Không xoá được file cũ {}: {e}", p.display()),
        }
    }
    sweep_orphan_media(dir, doc);
    Ok(())
}
