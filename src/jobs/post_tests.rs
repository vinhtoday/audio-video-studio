//! Test bước sau render: đọc output để nén zip (dự phòng từ kho).


use super::*;

#[tokio::test]
async fn zip_doc_output_mat_trong_workspace_lay_ban_trong_kho() {
    // File workspace còn → đọc workspace; biến mất → dùng bản trong kho;
    // không có bản kho → báo lỗi NotFound cho run_job fail job.
    let tmp = std::env::temp_dir().join(format!("rvm_zip_fb_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let ws = tmp.join("ws").join("clip_phan1.mp4");
    let lib = tmp.join("lib").join("tiktok__clip_phan1.mp4");
    std::fs::create_dir_all(ws.parent().unwrap()).unwrap();
    std::fs::create_dir_all(lib.parent().unwrap()).unwrap();
    std::fs::write(&lib, b"KHO").unwrap();
    std::fs::write(&ws, b"WS").unwrap();
    assert_eq!(read_with_fallback(&ws, Some(&lib)).await.unwrap(), b"WS");
    std::fs::remove_file(&ws).unwrap();
    assert_eq!(read_with_fallback(&ws, Some(&lib)).await.unwrap(), b"KHO");
    let err = read_with_fallback(&ws, None).await.unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
    std::fs::remove_dir_all(&tmp).ok();
}

#[test]
fn headless_save_preserves_existing_files_and_groups_sidecars() {
    let dir = std::env::temp_dir().join(format!("publish-{}", uuid::Uuid::new_v4()));
    let work = dir.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let main = work.join("Đêm.mp4");
    std::fs::write(&main, b"video").unwrap();
    std::fs::write(work.join("Đêm.txt"), b"caption").unwrap();
    std::fs::write(work.join("Đêm.credits.txt"), b"credits").unwrap();
    std::fs::write(dir.join("Đêm.mp4"), b"old").unwrap();
    std::fs::write(dir.join("Đêm (2).credits.txt"), b"existing").unwrap();

    std::thread::scope(|s| {
        let first = s.spawn(|| headless_save(&dir, &main).unwrap());
        let second = s.spawn(|| headless_save(&dir, &main).unwrap());
        assert_ne!(first.join().unwrap(), second.join().unwrap());
    });
    assert_eq!(std::fs::read(dir.join("Đêm.mp4")).unwrap(), b"old");
    assert_eq!(std::fs::read(dir.join("Đêm (2).credits.txt")).unwrap(), b"existing");
    assert!(!dir.join("Đêm.txt").exists());
    assert!(!dir.join("Đêm (2).txt").exists());
    for n in [3, 4] {
        let name = format!("Đêm ({n})");
        assert_eq!(std::fs::read(dir.join(format!("{name}.mp4"))).unwrap(), b"video");
        assert_eq!(std::fs::read(dir.join(format!("{name}.txt"))).unwrap(), b"caption");
        assert_eq!(std::fs::read(dir.join(format!("{name}.credits.txt"))).unwrap(), b"credits");
    }
    assert!(headless_save(&dir.join("missing"), &main).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}
