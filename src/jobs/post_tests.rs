//! Test bước sau render: đọc output để nén zip (dự phòng từ kho) + lưu kho
//! bằng hard link (không chiếm đĩa hai lần).


#[test]
fn zip_doc_output_mat_trong_workspace_lay_ban_trong_kho() {
    // File workspace còn → đọc workspace (theo luồng, không đọc trọn vào RAM);
    // biến mất → dùng bản trong kho; không có bản kho → báo NotFound cho run_job
    // fail job.
    let tmp = std::env::temp_dir().join(format!("rvm_zip_fb_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let ws = tmp.join("ws").join("clip_phan1.mp4");
    let lib = tmp.join("lib").join("tiktok__clip_phan1.mp4");
    std::fs::create_dir_all(ws.parent().unwrap()).unwrap();
    std::fs::create_dir_all(lib.parent().unwrap()).unwrap();
    std::fs::write(&lib, b"KHO").unwrap();
    std::fs::write(&ws, b"WS").unwrap();
    let mut f = super::post::open_output_source(&ws, Some(&lib)).unwrap();
    let mut buf = Vec::new();
    std::io::Read::read_to_end(&mut f, &mut buf).unwrap();
    assert_eq!(buf, b"WS");
    std::fs::remove_file(&ws).unwrap();
    let mut f = super::post::open_output_source(&ws, Some(&lib)).unwrap();
    buf.clear();
    std::io::Read::read_to_end(&mut f, &mut buf).unwrap();
    assert_eq!(buf, b"KHO", "file workspace biến mất → bản trong kho, stream được");
    let err = super::post::open_output_source(&ws, None).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
    // File workspace 0 byte (ffmpeg còn ghi nốt) → dùng bản kho, không lỗi.
    std::fs::write(&ws, b"").unwrap();
    let mut f = super::post::open_output_source(&ws, Some(&lib)).unwrap();
    buf.clear();
    std::io::Read::read_to_end(&mut f, &mut buf).unwrap();
    assert_eq!(buf, b"KHO");
    std::fs::remove_dir_all(tmp).ok();
}

#[test]
fn luu_kho_uu_tien_hard_link_khong_chiem_dia_hai_lan() {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    let tmp = std::env::temp_dir().join(format!("rvm_lib_link_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(tmp.join("ws")).unwrap();
    let out = tmp.join("ws").join("clip.mp4");
    std::fs::write(&out, b"NOI DUNG OUTPUT").unwrap();
    let job = uuid::Uuid::new_v4();
    // File tạm nằm cùng thư mục tạm của OS → hầu hết máy hỗ trợ hard link; không
    // hỗ trợ (ổ mạng/FAT) thì vẫn phải copy đủ nội dung.
    let lib = tmp.join("library");
    let probe = tmp.join("probe");
    let hard_ok = std::fs::hard_link(&out, &probe).is_ok();
    if hard_ok {
        std::fs::remove_file(&probe).unwrap();
    }
    super::post::library_save_into(&lib, &job, "tiktok_9x16", &out).unwrap();
    let dest = lib.join(job.to_string()).join("tiktok_9x16__clip.mp4");
    assert_eq!(std::fs::read(&dest).unwrap(), b"NOI DUNG OUTPUT", "nội dung trong kho đúng");
    #[cfg(unix)]
    {
        let (a, b) = (std::fs::metadata(&out).unwrap(), std::fs::metadata(&dest).unwrap());
        if hard_ok {
            assert_eq!(a.ino(), b.ino(), "hard link: cùng inode với output — bản kho tốn 0 byte");
            assert_eq!(b.nlink(), 2);
        } else {
            assert_ne!(a.ino(), b.ino(), "ổ không có hard link → copy (inode khác nhau)");
        }
    }
    // Job ghi thêm vào output sau khi lưu kho: bản hard link thấy nội dung mới ngay, bản copy
    // (ổ không có hard link) giữ nội dung lúc copy.
    std::fs::write(&out, b"NOI DUNG MOI").unwrap();
    let seen = std::fs::read(&dest).unwrap();
    assert_eq!(seen, if hard_ok { b"NOI DUNG MOI" as &[u8] } else { b"NOI DUNG OUTPUT" as &[u8] });
    std::fs::write(&out, b"NOI DUNG OUTPUT").unwrap();
    super::post::library_save_into(&lib, &job, "x_16x9", &out).unwrap();
    assert_eq!(std::fs::read(lib.join(job.to_string()).join("x_16x9__clip.mp4")).unwrap(), b"NOI DUNG OUTPUT");
    // Nguồn không có → lỗi rõ, không tạo file rỗng trong kho.
    let err = super::post::library_save_into(&lib, &job, "tiktok_9x16", &tmp.join("khong-co.mp4")).unwrap_err();
    assert!(err.starts_with("copy:") || err.starts_with("tạo"), "{err}");
    assert!(!lib.join(job.to_string()).join("tiktok_9x16__khong-co.mp4").exists());
    std::fs::remove_dir_all(tmp).ok();
}
