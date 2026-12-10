//! Test kho dự án trên đĩa: slug, tên file an toàn, giới hạn, lỗi kho
//! (nguyên văn từ module `tests` của `project.rs`).


use super::*;

// ---------------------------------------------------------------------
// Kho dự án trên đĩa
// ---------------------------------------------------------------------

#[test]
fn ten_file_media_va_slug_an_toan() {
    for bad in ["", ".", "..", ".git", "a/b", "a\\b", "../../etc/passwd", "a b", "tên.mp4", "a\0b"] {
        assert!(!is_safe_media_name(bad), "phải từ chối: {bad:?}");
    }
    assert!(!is_safe_media_name(&"a".repeat(200)));
    for good in ["video_000.mp4", "audio_001.mp3", "font_Roboto_ttf", "sub.srt", "a-b_c.d", "logo.jpeg"] {
        assert!(is_safe_media_name(good), "phải nhận: {good}");
    }
    assert!(!valid_slug("../x") && !valid_slug("A") && !valid_slug(""));
    assert!(!valid_slug("-a") && !valid_slug("a-"));
    assert!(valid_slug("kenh-radio-dem-2"));

    assert_eq!(slug_base("Kênh Radio Đêm"), "kenh-radio-dem");
    assert_eq!(slug_base("  Radi-o  "), "radi-o");
    assert_eq!(slug_base("###"), "du-an");
    assert_eq!(slug_base("template"), "template");
    assert_eq!(slug_base(&"x".repeat(100)).chars().count(), SLUG_BASE_CHARS);

    assert_eq!(media_name("video_", 0, "mp4"), "video_000.mp4");
    assert_eq!(media_name("audio_", 12, ""), "audio_012");
    assert_eq!(clean_ext("Clip.MP4"), "mp4");
    assert_eq!(clean_ext("archive.tar.gz"), "gz");
    assert_eq!(clean_ext("noext"), "");
    assert_eq!(clean_ext("a."), "");

    assert!(validate_name("   ").is_err());
    assert!(validate_name(&"a".repeat(MAX_NAME_CHARS + 1)).is_err());
    assert!(validate_name("a\nb").is_err());
    assert_eq!(validate_name("  Kênh một ").unwrap(), "Kênh một");
}

#[test]
fn free_slug_trung_ten_them_so_thu_tu() {
    let root = tmp("slug");
    assert_eq!(free_slug(&root, "Kênh Radio Đêm"), "kenh-radio-dem");
    std::fs::create_dir_all(root.join("kenh-radio-dem")).unwrap();
    std::fs::create_dir_all(root.join("kenh-radio-dem-2")).unwrap();
    assert_eq!(free_slug(&root, "Kênh Radio Đêm"), "kenh-radio-dem-3");
    assert!(valid_slug(&free_slug(&root, &"x".repeat(100))), "slug quá dài");
}

#[test]
fn kho_doc_ghi_xoa_va_bo_qua_thu_muc_hong() {
    let root = tmp("kho");
    let mut a = Project::new("Kênh A");
    a.inputs.audios.push(InputFile::new("media/audio_000.mp3"));
    write_stored(&root, "kenh-a", &a).unwrap();
    assert!(root.join("kenh-a").join(PROJECT_FILE).is_file());
    assert!(!root.join("kenh-a").join(".project.json.tmp").exists(), "không để lại file tạm");

    // Thư mục hỏng: chưa có project.json / JSON rác / tên không phải slug.
    std::fs::create_dir_all(root.join("chua-xong")).unwrap();
    std::fs::create_dir_all(root.join("rac")).unwrap();
    std::fs::write(root.join("rac").join(PROJECT_FILE), "{").unwrap();
    std::fs::create_dir_all(root.join("Không hợp lệ")).unwrap();
    std::fs::write(root.join("Không hợp lệ").join(PROJECT_FILE), "{}").unwrap();

    let (items, warnings) = list_stored(&root);
    assert_eq!(items.len(), 1, "{items:?}");
    assert_eq!(items[0].slug, "kenh-a");
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    let read = read_stored(&root, "kenh-a").unwrap();
    assert_eq!(read.doc.name, "Kênh A");
    assert!(read.bytes > 0);

    // Sửa gần nhất đứng trước.
    let mut b = Project::new("Kênh B");
    b.updated_at = "2999-01-01T00:00:00Z".into();
    write_stored(&root, "kenh-b", &b).unwrap();
    let (items, _) = list_stored(&root);
    assert_eq!(items.iter().map(|p| p.slug.as_str()).collect::<Vec<_>>(), vec!["kenh-b", "kenh-a"]);

    // Slug lạ (path traversal) bị từ chối ở mọi hàm, không đụng gì vào đĩa.
    assert!(read_stored(&root, "../kenh-a").is_err());
    assert!(read_stored(&root, "").is_err());
    assert!(delete_stored(&root, "..").is_err());
    assert!(root.join("kenh-a").is_dir(), "slug không hợp lệ không được xoá gì");
    assert!(delete_stored(&root, "kenh-a").is_ok());
    assert!(!root.join("kenh-a").exists());
    assert!(read_stored(&root, "kenh-a").is_err());
}

#[test]
fn gioi_han_kho_tu_choi_khong_tu_xoa() {
    let root = tmp("gioi_han");
    assert!(check_capacity(&root, 10, 5_000_000_000).is_ok());
    // Vượt dung lượng → từ chối, không xoá dữ liệu cũ.
    let mut p1 = Project::new("P1");
    p1.name = "x".repeat(1000);
    write_stored(&root, "p1", &p1).unwrap();
    assert!(check_capacity(&root, 1, 0).is_ok(), "dưới 1 GB thì nhận");
    let err = check_capacity(&root, 1, 1_000_000_000).unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("không còn đủ chỗ"), "{msg}");
    assert!(msg.contains("RVM_PROJECTS_MAX_GB"), "{msg}");
    assert!(matches!(err, CapacityError::Quota { .. }), "vượt dung lượng là lỗi quota");
    assert!(root.join("p1").join(PROJECT_FILE).is_file(), "không được tự xoá dự án");
    // Đủ 50 dự án → từ chối tạo mới, kể cả khi thêm 0 byte.
    for i in 0..MAX_PROJECTS {
        write_stored(&root, &format!("p-{i:02}"), &Project::new("x")).unwrap();
    }
    let err = check_capacity(&root, 10, 0).unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("50 dự án"), "{msg}");
    assert_eq!(err, CapacityError::ProjectLimit);
    assert_eq!(list_stored(&root).0.len(), MAX_PROJECTS + 1);
}

#[test]
fn loi_kho_du_an_map_sang_ma_http_dung() {
    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    use crate::error::AppError;
    let full = AppError::from(CapacityError::ProjectLimit).into_response();
    assert_eq!(full.status(), StatusCode::CONFLICT);
    let quota = AppError::from(CapacityError::Quota { used: 1, add_bytes: 2, max_gb: 3 }).into_response();
    assert_eq!(quota.status(), StatusCode::INSUFFICIENT_STORAGE);
}

#[test]
fn doc_gioi_han_tu_env() {
    assert_eq!(parse_projects_max_gb(None), (DEFAULT_PROJECTS_MAX_GB, None));
    assert_eq!(parse_projects_max_gb(Some(" 3 ")), (3, None));
    assert_eq!(parse_projects_max_gb(Some("1000")), (1000, None));
    let (gb, warning) = parse_projects_max_gb(Some("0"));
    assert_eq!(gb, DEFAULT_PROJECTS_MAX_GB);
    assert!(warning.unwrap().contains("ngoài khoảng"));
    let (gb, warning) = parse_projects_max_gb(Some("1001"));
    assert_eq!(gb, DEFAULT_PROJECTS_MAX_GB);
    assert!(warning.is_some());
    let (gb, warning) = parse_projects_max_gb(Some("abc"));
    assert_eq!(gb, DEFAULT_PROJECTS_MAX_GB);
    assert!(warning.unwrap().contains("không phải số nguyên"));
    assert_eq!(parse_projects_max_gb(Some("")), (DEFAULT_PROJECTS_MAX_GB, None));
}
