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
