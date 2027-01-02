//! Test API dự án: sửa file theo vai trò, thêm/xoá file, MIME an toàn
//! (nguyên văn từ module `api_tests` của `project.rs`).


use super::*;

use std::path::{PathBuf};

use crate::jobs::{JobOptions};

use crate::project::{InputFile, MEDIA_DIR, Project, ProjectInputs};
use crate::jobs::{AudioTrim};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rvm-project-{tag}-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn doi_ten_file_theo_vai_tro() {
    let media = temp_dir("relabel");
    let mut videos = vec![media.join("input_video_000"), media.join("input_video_001")];
    let names = vec!["Đêm Radio.MP4".to_string(), "clip".to_string()];
    std::fs::write(&videos[0], b"a").unwrap();
    std::fs::write(&videos[1], b"b").unwrap();
    let files = rename_list(&media, &mut videos, &names, "video_").unwrap();
    assert_eq!(files[0].path, "media/video_000.mp4");
    assert_eq!(files[0].label.as_deref(), Some("Đêm Radio.MP4"));
    // File không có đuôi hợp lệ → giữ tên không đuôi (ffmpeg sniff nội dung).
    assert_eq!(files[1].path, "media/video_001");
    assert!(media.join("video_000.mp4").is_file());
    assert!(!media.join("input_video_000").exists());

    std::fs::write(media.join("input_bgm.mp3"), b"c").unwrap();
    let mut slot = Some(media.join("input_bgm.mp3"));
    let f = rename_one(&media, &mut slot, "", "bgm").unwrap().unwrap();
    assert_eq!(f.path, "media/bgm.mp3");
    assert!(f.label.is_none());
    std::fs::write(media.join("input_subtitle.srt"), b"1").unwrap();
    let mut srt = Some(media.join("input_subtitle.srt"));
    let f = rename_one(&media, &mut srt, "Tập 1.srt", "subtitle").unwrap().unwrap();
    assert_eq!((f.path.as_str(), f.label.as_deref()), ("media/subtitle.srt", Some("Tập 1.srt")));
    let mut none: Option<PathBuf> = None;
    assert!(rename_one(&media, &mut none, "x", "logo").unwrap().is_none());
    std::fs::remove_dir_all(&media).unwrap();
}

#[test]
fn remove_chi_nhan_muc_hop_le() {
    let extra = vec![
        ("remove".to_string(), "bgm, media/audio_001.wav".to_string()),
        ("remove".to_string(), "bgm".to_string()),
        ("name".to_string(), "Dự án".to_string()),
    ];
    assert_eq!(parse_remove(&extra), vec!["bgm", "media/audio_001.wav"]);
    assert_eq!(parse_remove(&[("remove".to_string(), " , ,".to_string())]), Vec::<String>::new());
    assert_eq!(extra_text(&extra, "name"), Some("Dự án"));
    assert_eq!(extra_text(&extra, "missing"), None);
}

#[test]
fn go_mot_file_audio_sua_chi_so_trim() {
    let mut inputs = ProjectInputs {
        audios: vec![
            InputFile::new(format!("{MEDIA_DIR}/audio_000.wav")),
            InputFile::new(format!("{MEDIA_DIR}/audio_001.mp3")),
            InputFile::new(format!("{MEDIA_DIR}/audio_002.m4a")),
        ],
        bgm: Some(InputFile::new(format!("{MEDIA_DIR}/bgm.mp3"))),
        ..ProjectInputs::default()
    };
    let mut options = JobOptions::default();
    options.audio_trim = vec![
        AudioTrim { index: 0, start: 0.0, end: 3.0 },
        AudioTrim { index: 1, start: 1.0, end: 2.0 },
        AudioTrim { index: 2, start: 0.5, end: 9.0 },
    ];
    // Gỡ theo tên file trần, theo đường dẫn, theo vai trò một file.
    let gone = remove_target(&mut inputs, &mut options, "audio_001.mp3").unwrap();
    assert_eq!(gone[0].path, format!("{MEDIA_DIR}/audio_001.mp3"));
    assert_eq!(inputs.audios.len(), 2);
    assert_eq!(inputs.audios[1].path, format!("{MEDIA_DIR}/audio_002.m4a"));
    let trims: Vec<(usize, f64, f64)> = options.audio_trim.iter().map(|t| (t.index, t.start, t.end)).collect();
    assert_eq!(trims, vec![(0, 0.0, 3.0), (1, 0.5, 9.0)], "trim của file bị gỡ biến mất, mục sau lùi 1 chỉ số");

    let gone = remove_target(&mut inputs, &mut options, "media/audio_000.wav").unwrap();
    assert_eq!(gone.len(), 1);
    assert_eq!(options.audio_trim[0].index, 0, "trim của audio_002 (giờ đứng đầu) về chỉ số 0");
    assert_eq!(remove_target(&mut inputs, &mut options, "bgm").unwrap().len(), 1);
    assert!(inputs.bgm.is_none());
    // Gỡ cả vai trò audios → mọi trim đi theo.
    assert_eq!(remove_target(&mut inputs, &mut options, "audios").unwrap().len(), 1);
    assert!(inputs.audios.is_empty() && options.audio_trim.is_empty());

    let err = remove_target(&mut inputs, &mut options, "audio_009.wav").unwrap_err();
    assert!(err.contains("audio_009.wav") && err.contains("không có trong dự án"), "{err}");
    let err = remove_target(&mut inputs, &mut options, "vai-tro-la").unwrap_err();
    assert!(err.contains("videos, audios, bgm"), "{err}");
}

#[test]
fn them_file_danh_sach_danh_so_tiep() {
    let media = temp_dir("append");
    // File mới sau `read_incoming`: đánh số từ 0 trong thư mục tạm.
    std::fs::write(media.join("audio_000.mp3"), b"a").unwrap();
    std::fs::write(media.join("audio_001"), b"b").unwrap();
    let mut existing = vec![InputFile::new(format!("{MEDIA_DIR}/audio_000.wav"))];
    let added = append_list(
        &media,
        &mut existing,
        vec![InputFile::new(format!("{MEDIA_DIR}/audio_000.mp3")), InputFile::new(format!("{MEDIA_DIR}/audio_001"))],
        "audio_",
    )
    .unwrap();
    let expected = [
        format!("{MEDIA_DIR}/audio_000.wav"),
        format!("{MEDIA_DIR}/audio_001.mp3"),
        format!("{MEDIA_DIR}/audio_002"),
    ];
    assert_eq!(existing.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), expected);
    assert_eq!(added.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), &expected[1..]);
    // Tên đích `audio_001.mp3` không đè lên file mới thứ hai; nội dung đúng file.
    assert_eq!(std::fs::read(media.join("audio_001.mp3")).unwrap(), b"a");
    assert_eq!(std::fs::read(media.join("audio_002")).unwrap(), b"b");
    assert!(!media.join("audio_000.mp3").exists() && !media.join("audio_001").exists());
    std::fs::remove_dir_all(&media).unwrap();
}

#[test]
fn them_nhieu_file_khi_tên_đích_trùng_tên_tạm() {
    // Cũ 1 file, mới 3 file: đích của file 0 là `video_001.mp4` — tên tạm của file 1.
    let media = temp_dir("append-many");
    // Thư mục tạm chỉ có 3 file mới (`video_000..002`); file cũ nằm ở media/ của dự án.
    for (k, data) in [b"0".as_slice(), b"1", b"2"].iter().enumerate() {
        std::fs::write(media.join(format!("video_{k:03}.mp4")), data).unwrap();
    }
    let mut existing = vec![InputFile::new(format!("{MEDIA_DIR}/video_000.mp4"))];
    let files: Vec<InputFile> = (0..3).map(|k| InputFile::new(format!("{MEDIA_DIR}/video_{k:03}.mp4"))).collect();
    append_list(&media, &mut existing, files, "video_").unwrap();
    assert_eq!(existing.len(), 4);
    assert_eq!(existing[0].path, format!("{MEDIA_DIR}/video_000.mp4"));
    for (k, data) in [b"0".as_slice(), b"1", b"2"].iter().enumerate() {
        assert_eq!(std::fs::read(media.join(format!("video_{:03}.mp4", k + 1))).unwrap(), *data, "file mới thứ {k}");
        assert_eq!(existing[k + 1].path, format!("{MEDIA_DIR}/video_{:03}.mp4", k + 1));
    }
    assert_eq!(std::fs::read_dir(&media).unwrap().count(), 3, "không còn tên tạm `.incoming-*`");
    std::fs::remove_dir_all(&media).unwrap();
}

#[test]
fn go_vai_tro_khong_dung_file_ngoai_du_an() {
    let dir = temp_dir("roles");
    std::fs::create_dir_all(dir.join(MEDIA_DIR)).unwrap();
    std::fs::write(dir.join(MEDIA_DIR).join("video_000.mp4"), b"x").unwrap();
    let ext = temp_dir("ext").join("ngoai.mp4");
    std::fs::write(&ext, b"x").unwrap();

    let mut inputs = ProjectInputs {
        videos: vec![InputFile::new(format!("{MEDIA_DIR}/video_000.mp4")), InputFile::new(ext.to_string_lossy())],
        bgm: Some(InputFile::new(format!("{MEDIA_DIR}/bgm.mp3"))),
        ..ProjectInputs::default()
    };
    let taken = take_role(&mut inputs, "videos");
    assert_eq!(taken.len(), 2);
    assert!(inputs.videos.is_empty());
    remove_media_files(&dir, &taken);
    assert!(!dir.join(MEDIA_DIR).join("video_000.mp4").exists());
    assert!(ext.exists());
    assert!(take_role(&mut inputs, "bgm").len() == 1);
    assert!(inputs.bgm.is_none());

    // Chỉ file trong media/ mới bị đụng tới; `..` và file ngoài media → không.
    assert!(media_file_of(&dir, &InputFile::new(format!("{MEDIA_DIR}/../project.json"))).is_none());
    assert!(media_file_of(&dir, &InputFile::new("project.json")).is_none());
    assert_eq!(
        media_file_of(&dir, &InputFile::new(format!("{MEDIA_DIR}/a.mp4"))),
        Some(dir.join(MEDIA_DIR).join("a.mp4"))
    );
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::remove_dir_all(ext.parent().unwrap()).unwrap();
}

#[test]
fn vai_tro_mot_file_thay_file_cu_danh_sach_them_vao_sau() {
    // File mới sau `read_incoming`: danh sách đánh số từ 0 trong thư mục tạm,
    // vai trò một file mang đúng tên vai trò.
    let media = temp_dir("roles-new");
    std::fs::write(media.join("video_000.mp4"), b"v").unwrap();
    std::fs::write(media.join("logo.png"), b"x").unwrap();
    let mut inputs = ProjectInputs {
        videos: vec![InputFile::new(format!("{MEDIA_DIR}/video_000.mp4"))],
        logo: Some(InputFile::new(format!("{MEDIA_DIR}/logo.png"))),
        ..ProjectInputs::default()
    };
    let inc = ProjectInputs {
        videos: vec![InputFile::new(format!("{MEDIA_DIR}/video_000.mp4"))],
        logo: Some(InputFile::new(format!("{MEDIA_DIR}/logo.png"))),
        ..ProjectInputs::default()
    };
    let roles = new_roles(&inc);
    assert_eq!(roles.iter().map(|(r, _)| *r).collect::<Vec<_>>(), vec!["videos", "logo"]);
    let mut old = Vec::new();
    let mut fresh = Vec::new();
    for (role, files) in roles {
        match role {
            "videos" => fresh.extend(append_list(&media, &mut inputs.videos, files, "video_").unwrap()),
            _ => {
                old.extend(take_role(&mut inputs, role));
                set_role(&mut inputs, role, files.clone());
                fresh.extend(files);
            }
        }
    }
    assert_eq!(old.len(), 1, "chỉ logo cũ bị thay");
    assert_eq!(
        inputs.videos.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
        vec!["media/video_000.mp4", "media/video_001.mp4"],
        "video mới thêm vào SAU video cũ"
    );
    assert_eq!(inputs.logo.as_ref().map(|f| f.path.as_str()), Some("media/logo.png"));
    assert_eq!(fresh.len(), 2);
    assert!(media.join("video_001.mp4").is_file());
    assert!(new_roles(&ProjectInputs::default()).is_empty());
    std::fs::remove_dir_all(&media).unwrap();
}

#[test]
fn merged_request_lay_file_moi_trong_thu_muc_tam() {
    let dir = temp_dir("merged");
    std::fs::create_dir_all(dir.join(MEDIA_DIR)).unwrap();
    std::fs::write(dir.join(MEDIA_DIR).join("audio_000.wav"), b"old").unwrap();
    // Bgm cũ vẫn còn trên đĩa; bgm mới (cùng tên) nằm trong thư mục tạm.
    std::fs::write(dir.join(MEDIA_DIR).join("bgm.mp3"), b"old-bgm").unwrap();
    let staging = temp_dir("merged-staging");
    std::fs::write(staging.join("audio_001.wav"), b"new").unwrap();
    std::fs::write(staging.join("bgm.mp3"), b"new-bgm").unwrap();
    let mut doc = Project::new("T");
    doc.inputs.audios = vec![
        InputFile::new(format!("{MEDIA_DIR}/audio_000.wav")),
        InputFile::new(format!("{MEDIA_DIR}/audio_001.wav")),
    ];
    doc.inputs.bgm = Some(InputFile::new(format!("{MEDIA_DIR}/bgm.mp3")));
    let fresh = vec![
        InputFile::new(format!("{MEDIA_DIR}/audio_001.wav")),
        InputFile::new(format!("{MEDIA_DIR}/bgm.mp3")),
    ];
    let req = merged_request(&doc, &dir, &staging, &fresh);
    assert_eq!(
        req.audio_paths,
        vec![dir.join(MEDIA_DIR).join("audio_000.wav"), staging.join("audio_001.wav")]
    );
    assert_eq!(req.uploads.bgm, Some(staging.join("bgm.mp3")), "bgm mới (trùng tên file cũ) được kiểm tra, không phải file cũ");
    // Không có file mới → mọi đường dẫn trỏ vào media/ của dự án.
    let req = merged_request(&doc, &dir, &staging, &[]);
    assert_eq!(req.audio_paths[1], dir.join(MEDIA_DIR).join("audio_001.wav"));
    // File mới chưa có ở đâu (đã bị gỡ khỏi đĩa) → giữ đường dẫn trong dự án để validate báo thiếu.
    std::fs::remove_file(staging.join("audio_001.wav")).unwrap();
    let req = merged_request(&doc, &dir, &staging, &fresh);
    assert_eq!(req.audio_paths[1], dir.join(MEDIA_DIR).join("audio_001.wav"));
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::remove_dir_all(&staging).unwrap();
}

#[test]
fn mime_an_toan_theo_duoi_file() {
    assert_eq!(media_mime("video_000.mp4"), ("video/mp4", false));
    assert_eq!(media_mime("audio_000.mp3"), ("audio/mpeg", false));
    assert_eq!(media_mime("logo.png"), ("image/png", false));
    assert_eq!(media_mime("font.ttf"), ("font/ttf", false));
    assert_eq!(media_mime("subtitle.srt"), ("application/x-subrip", false));
    // Loại có thể mang script / đuôi lạ → chỉ tải về, không render inline.
    assert_eq!(media_mime("x.svg"), ("application/octet-stream", true));
    assert_eq!(media_mime("x.html"), ("application/octet-stream", true));
    assert_eq!(media_mime("audio_000"), ("application/octet-stream", true));
}

#[test]
fn anh_the_rieng_duoc_kiem_tra_va_go_doc_lap() {
    let dir = temp_dir("card");
    let media = dir.join(MEDIA_DIR);
    std::fs::create_dir_all(&media).unwrap();
    for name in ["a.wav", "shared.png", "part_image_2.png"] {
        std::fs::write(media.join(name), b"x").unwrap();
    }
    let (mut doc, warnings) = Project::parse(r#"{"inputs":{
        "audios":[{"path":"media/a.wav"}],
        "part_title_image":{"path":"media/shared.png"},
        "part_images":{"part_image_2":{"path":"media/part_image_2.png"}}
    }}"#).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(doc.validate(&dir).is_ok());
    let staging = dir.join("staged");
    std::fs::create_dir_all(&staging).unwrap();
    let image = doc.inputs.part_images["part_image_2"].clone();
    std::fs::write(staging.join("part_image_2.png"), b"new").unwrap();
    let req = merged_request(&doc, &dir, &staging, std::slice::from_ref(&image));
    assert_eq!(req.uploads.part_images[&2], staging.join("part_image_2.png"));
    for target in ["part_image_2", "part_image_2.png", "media/part_image_2.png"] {
        let mut inputs = doc.inputs.clone();
        assert_eq!(remove_target(&mut inputs, &mut doc.options, target).unwrap(), std::slice::from_ref(&image));
        assert!(inputs.part_title_image.is_some());
    }
    assert_eq!(take_role(&mut doc.inputs, "part_title_image").len(), 1);
    assert_eq!(doc.inputs.part_images.len(), 1);
    doc.inputs.part_images.insert("part_image_2".into(), InputFile::new("../outside.png"));
    doc.inputs.part_images.insert("part_image_0".into(), image);
    doc.inputs.part_title_image = Some(InputFile::new("missing.png"));
    assert_eq!(doc.validate(&dir).errors.len(), 3);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn go_file_dau_roi_them_khong_ghi_de_file_con_lai() {
    let root = temp_dir("append-gap");
    let dir = root.join("tap");
    let media = dir.join(MEDIA_DIR);
    let staging = root.join("staging");
    let incoming = staging.join(MEDIA_DIR);
    std::fs::create_dir_all(&media).unwrap();
    std::fs::create_dir_all(&incoming).unwrap();
    let mut doc = Project::new("Tập");
    for n in [0, 1, 3] {
        let name = format!("audio_{n:03}.wav");
        std::fs::write(media.join(&name), [n]).unwrap();
        doc.inputs.audios.push(InputFile::new(format!("{MEDIA_DIR}/{name}")));
    }
    let old = remove_target(&mut doc.inputs, &mut doc.options, "audio_000.wav").unwrap();
    let mut fresh = Vec::new();
    for n in [0, 1] {
        let name = format!("audio_{n:03}.wav");
        std::fs::write(incoming.join(&name), [10 + n]).unwrap();
        fresh.push(InputFile::new(format!("{MEDIA_DIR}/{name}")));
    }
    let added = append_list(&incoming, &mut doc.inputs.audios, fresh, "audio_").unwrap();
    commit_update(&root, "tap", &staging, &dir, &mut doc, &old, &added).unwrap();
    let files = doc.inputs.audios.iter().map(|f| f.path.as_str()).collect::<Vec<_>>();
    assert_eq!(files, ["media/audio_001.wav", "media/audio_003.wav", "media/audio_002.wav", "media/audio_004.wav"]);
    for (file, expected) in files.iter().zip([1, 3, 10, 11]) {
        assert_eq!(std::fs::read(dir.join(file)).unwrap(), [expected]);
    }
    std::fs::remove_dir_all(root).unwrap();
}

// ---------------------------------------------------------------------------
// Lưu dự án an toàn trước lỗi I/O: điểm commit là lượt ghi project.json
// ---------------------------------------------------------------------------

/// Dự án mẫu `tap`: `audio_000.wav`, `bgm.mp3`, `part_image_2.png` +
/// `project.json`. Thư mục tạm `staging` chứa lần PUT mẫu: thay `bgm.mp3` bằng
/// file mới CÙNG TÊN + thêm `audio_001.wav`.
fn seeded(root: &std::path::Path) -> (PathBuf, PathBuf) {
    let slug = "tap";
    let dir = root.join(slug);
    let media = dir.join(MEDIA_DIR);
    std::fs::create_dir_all(&media).unwrap();
    std::fs::write(media.join("audio_000.wav"), b"a0").unwrap();
    std::fs::write(media.join("bgm.mp3"), b"old-bgm").unwrap();
    std::fs::write(media.join("part_image_2.png"), b"img").unwrap();
    let mut doc = Project::new("Tập");
    doc.inputs.audios = vec![InputFile::new(format!("{MEDIA_DIR}/audio_000.wav"))];
    doc.inputs.bgm = Some(InputFile::new(format!("{MEDIA_DIR}/bgm.mp3")));
    doc.inputs.part_images.insert("part_image_2".into(), InputFile::new(format!("{MEDIA_DIR}/part_image_2.png")));
    write_stored(root, slug, &doc).unwrap();
    let staging = root.join("staging");
    std::fs::create_dir_all(staging.join(MEDIA_DIR)).unwrap();
    std::fs::write(staging.join(MEDIA_DIR).join("bgm.mp3"), b"new-bgm").unwrap();
    std::fs::write(staging.join(MEDIA_DIR).join("audio_001.wav"), b"a1").unwrap();
    (dir, staging)
}

/// Áp lần PUT mẫu lên `doc` (như `apply_update`): (file cũ bị thay, file mới).
fn sample_put(doc: &mut Project) -> (Vec<InputFile>, Vec<InputFile>) {
    let fresh = vec![
        InputFile::new(format!("{MEDIA_DIR}/bgm.mp3")),
        InputFile::new(format!("{MEDIA_DIR}/audio_001.wav")),
    ];
    let old = take_role(&mut doc.inputs, "bgm");
    set_role(&mut doc.inputs, "bgm", vec![fresh[0].clone()]);
    doc.inputs.audios.push(fresh[1].clone());
    (old, fresh)
}

/// Bộ CŨ của dự án mẫu còn nguyên vẹn trên đĩa: project.json cũ + mọi file cũ
/// đúng nội dung, không file mới nào ở lại.
fn assert_old_set_intact(root: &std::path::Path, dir: &std::path::Path) {
    let media = dir.join(MEDIA_DIR);
    let stored = read_stored(root, "tap").unwrap();
    assert!(stored.doc.validate(dir).is_ok(), "bộ cũ phải mở được đủ file");
    assert_eq!(stored.doc.inputs.bgm.as_ref().map(|f| f.path.as_str()), Some("media/bgm.mp3"));
    assert_eq!(stored.doc.inputs.audios.len(), 1, "audio_001 chưa được ghi vào dự án");
    assert_eq!(std::fs::read(media.join("bgm.mp3")).unwrap(), b"old-bgm");
    assert_eq!(std::fs::read(media.join("audio_000.wav")).unwrap(), b"a0");
    assert!(!media.join("bgm-2.mp3").exists(), "file mới đã chuyển vào phải được thu hồi");
    assert!(!media.join("audio_001.wav").exists(), "file mới đã chuyển vào phải được thu hồi");
}

#[test]
fn commit_thanh_cong_file_moi_khong_de_file_cu_roi_moi_doi_json() {
    let root = temp_dir("commit-ok");
    let (dir, staging) = seeded(&root);
    let mut doc = read_stored(&root, "tap").unwrap().doc;
    let (old, fresh) = sample_put(&mut doc);
    commit_update(&root, "tap", &staging, &dir, &mut doc, &old, &fresh).unwrap();
    // File mới cùng tên file cũ → nhận tên riêng; project.json trỏ tên đó.
    assert_eq!(doc.inputs.bgm.as_ref().map(|f| f.path.as_str()), Some("media/bgm-2.mp3"));
    let media = dir.join(MEDIA_DIR);
    assert_eq!(std::fs::read(media.join("bgm-2.mp3")).unwrap(), b"new-bgm");
    assert_eq!(std::fs::read(media.join("audio_001.wav")).unwrap(), b"a1");
    // Sau khi JSON mới đã xuống đĩa mới xoá file cũ; file còn dùng giữ nguyên.
    assert!(!media.join("bgm.mp3").exists());
    assert_eq!(std::fs::read(media.join("audio_000.wav")).unwrap(), b"a0");
    assert_eq!(std::fs::read(media.join("part_image_2.png")).unwrap(), b"img");
    let stored = read_stored(&root, "tap").unwrap();
    assert!(stored.doc.validate(&dir).is_ok());
    assert_eq!(stored.doc.inputs.bgm.as_ref().map(|f| f.path.as_str()), Some("media/bgm-2.mp3"));
    assert_eq!(std::fs::read_dir(&media).unwrap().count(), 4, "không còn file nào thừa trong media/");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn commit_loi_o_bat_ky_buoc_nao_bo_cu_nguyen_venh() {
    // Lỗi đĩa thật (quyền) rơi vào từng bước: chuyển file thứ nhất, thứ hai,
    // ghi JSON — dự án luôn còn bộ cũ đầy đủ.
    for step in [CommitStep::Move(0), CommitStep::Move(1), CommitStep::Metadata] {
        let root = temp_dir("commit-fail");
        let (dir, staging) = seeded(&root);
        let mut doc = read_stored(&root, "tap").unwrap().doc;
        let (old, fresh) = sample_put(&mut doc);
        let err = commit_update_with(&root, "tap", &staging, &dir, &mut doc, &old, &fresh, &|s| {
            if s == step { Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "bị khoá")) } else { Ok(()) }
        })
        .unwrap_err();
        assert!(!err.is_disk_full(), "{step:?}");
        assert!(err.message.contains("bị khoá"), "{}", err.message);
        assert_old_set_intact(&root, &dir);
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn commit_het_dia_khi_ghi_json_bao_507_va_giu_bo_cu() {
    for raw in [28, 112, 122] {
        let root = temp_dir("commit-enospc");
        let (dir, staging) = seeded(&root);
        let mut doc = read_stored(&root, "tap").unwrap().doc;
        let (old, fresh) = sample_put(&mut doc);
        let err = commit_update_with(&root, "tap", &staging, &dir, &mut doc, &old, &fresh, &|s| {
            if s == CommitStep::Metadata { Err(std::io::Error::from_raw_os_error(raw)) } else { Ok(()) }
        })
        .unwrap_err();
        assert!(err.is_disk_full(), "mã lỗi {raw}");
        assert_old_set_intact(&root, &dir);
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn bi_tat_dot_ngot_khoi_dong_lai_mo_duoc_bo_cu_hoac_bo_moi() {
    // "Tắt máy" rơi vào từng bước: file mới đã chuyển vào nhưng chưa kịp ghi
    // JSON, ngay trước JSON, sau JSON nhưng chưa kịp dọn file cũ. Khởi động
    // lại → luôn mở được MỘT bộ đầy đủ; file thừa được dọn, file còn dùng sống.
    use super::{referenced_media_names, sweep_orphan_media};
    for (step, new_set) in
        [(CommitStep::Move(0), false), (CommitStep::Move(1), false), (CommitStep::Metadata, false), (CommitStep::Purge(0), true)]
    {
        let root = temp_dir("commit-crash");
        let (dir, staging) = seeded(&root);
        let mut doc = read_stored(&root, "tap").unwrap().doc;
        let (old, fresh) = sample_put(&mut doc);
        assert!(commit_update_with(&root, "tap", &staging, &dir, &mut doc, &old, &fresh, &|s| {
            if s == step { Err(super::simulated_crash()) } else { Ok(()) }
        })
        .is_err());
        // Khởi động lại: đọc project.json trên đĩa.
        let stored = read_stored(&root, "tap").unwrap();
        assert!(stored.doc.validate(&dir).is_ok(), "{step:?}: phải mở được bộ đầy đủ");
        let media = dir.join(MEDIA_DIR);
        let bgm = stored.doc.inputs.bgm.as_ref().map(|f| f.path.as_str()).unwrap();
        if new_set {
            assert_eq!(bgm, "media/bgm-2.mp3", "{step:?}");
            assert_eq!(std::fs::read(media.join("bgm-2.mp3")).unwrap(), b"new-bgm");
            assert_eq!(std::fs::read(media.join("audio_001.wav")).unwrap(), b"a1");
        } else {
            assert_eq!(bgm, "media/bgm.mp3", "{step:?}");
            assert_eq!(std::fs::read(media.join("bgm.mp3")).unwrap(), b"old-bgm");
            assert_eq!(stored.doc.inputs.audios.len(), 1);
        }
        // Dọn mồ côi lúc khởi động → media/ đúng bằng bộ file được tham chiếu.
        sweep_orphan_media(&dir, &stored.doc);
        let kept = referenced_media_names(&dir, &stored.doc);
        let on_disk: std::collections::HashSet<String> = std::fs::read_dir(&media)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(on_disk, kept, "{step:?}");
        assert_eq!(std::fs::read(media.join("audio_000.wav")).unwrap(), b"a0");
        assert_eq!(std::fs::read(media.join("part_image_2.png")).unwrap(), b"img");
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn ten_media_do_app_sinh_va_ten_trong_khi_trung() {
    use super::{free_media_name, is_managed_media_name};
    for name in ["video_000.mp4", "audio_001", "bgm.mp3", "bgm-2.mp3", "subtitle.srt", "logo.png", "font.ttf",
                 "part_title_image.png", "part_image_2.png", "part_image_2-3.png", "audio_004-2.wav"] {
        assert!(is_managed_media_name(name), "{name}");
    }
    for name in ["bgm.mp3.txt", "bgm-.mp3", "notes.txt", "image.png", "videos.mp4", "audio_x.mp3", "font-abc.ttf", "bgm.mp3.bak"] {
        assert!(!is_managed_media_name(name), "{name}");
    }
    let media = temp_dir("free-name");
    std::fs::write(media.join("bgm.mp3"), b"x").unwrap();
    let mut taken = std::collections::HashSet::new();
    assert_eq!(free_media_name(&media, &mut taken, "bgm.mp3"), "bgm-2.mp3", "trùng file có sẵn");
    assert_eq!(free_media_name(&media, &mut taken, "bgm.mp3"), "bgm-3.mp3", "trùng tên vừa cấp");
    assert_eq!(free_media_name(&media, &mut taken, "subtitle.srt"), "subtitle.srt", "tên trống giữ nguyên");
    assert_eq!(free_media_name(&media, &mut taken, "audio_001"), "audio_001", "không có đuôi");
    std::fs::remove_dir_all(media).unwrap();
}

#[test]
fn quet_thu_muc_tam_con_sot_khoi_kho_du_an() {
    let root = temp_dir("sweep-staging");
    std::fs::create_dir_all(root.join(".incoming-abc123")).unwrap();
    std::fs::create_dir_all(root.join(".incoming-abc123").join(MEDIA_DIR)).unwrap();
    std::fs::write(root.join(".incoming-abc123").join(MEDIA_DIR).join("video_000.mp4"), b"x").unwrap();
    std::fs::create_dir_all(root.join("tap-01")).unwrap();
    std::fs::write(root.join("tap-01").join("project.json"), b"{}").unwrap();
    std::fs::write(root.join(".incoming-note.txt"), b"").unwrap(); // file (không phải thư mục) trùng tiền tố → để yên
    assert_eq!(sweep_staging_dirs(&root), 1, "đúng một thư mục tạm bị xoá");
    assert!(!root.join(".incoming-abc123").exists());
    assert!(root.join("tap-01/project.json").exists() && root.join(".incoming-note.txt").exists(), "dự án thật và file lẻ không bị đụng");
    assert_eq!(sweep_staging_dirs(&root), 0);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn duong_dan_tuyet_doi_vao_media_cua_du_an_van_duoc_tham_chieu() {
    let dir = temp_dir("abs-ref");
    let media = dir.join(MEDIA_DIR);
    std::fs::create_dir_all(&media).unwrap();
    std::fs::write(media.join("audio_000.wav"), b"nhac").unwrap();
    // validate chỉ CẢNH BÁO với đường dẫn tuyệt đối → project.json có thể chứa đường
    // dẫn tuyệt đối trỏ thẳng vào media/ của chính dự án: đó vẫn là file của dự án.
    let mut doc = Project::new("Tập");
    doc.inputs.audios.push(InputFile::new(dir.join(MEDIA_DIR).join("audio_000.wav").to_string_lossy().into_owned()));
    assert!(referenced_media_names(&dir, &doc).contains("audio_000.wav"), "tuyệt đối vào media/ của dự án → được giữ");
    assert_eq!(sweep_orphan_media(&dir, &doc), 0);
    assert!(media.join("audio_000.wav").exists(), "quét mồ côi không xoá file đang được tham chiếu");
    // Tuyệt đối trỏ NGOÀI dự án → file trong media/ không được tham chiếu → là mồ côi.
    let mut doc2 = Project::new("Tập");
    doc2.inputs.audios.push(InputFile::new("/data/khac/audio_000.wav".to_string()));
    assert!(!referenced_media_names(&dir, &doc2).contains("audio_000.wav"));
    assert_eq!(sweep_orphan_media(&dir, &doc2), 1);
    assert!(!media.join("audio_000.wav").exists());
    std::fs::remove_dir_all(dir).unwrap();
}
