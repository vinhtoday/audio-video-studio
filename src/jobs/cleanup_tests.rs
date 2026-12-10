//! Test dọn thư mục job mồ côi lúc khởi động.


use super::*;

use uuid::Uuid;

// -----------------------------------------------------------------
// Hồi quy mục 4 (bản 0.4.1): dọn workspace mồ côi lúc khởi động.
// -----------------------------------------------------------------

#[test]
fn cleanup_orphans_removes_dirs_keeps_files() {
    // Thư mục tạm mô phỏng workspace sau lần chạy bị kill: 2 thư mục job
    // mồ côi + 1 file rác (file thường KHÔNG bị xoá vì không phải dir).
    let ws = std::env::temp_dir().join(format!("rvm_test_ws_{}", Uuid::new_v4()));
    std::fs::create_dir_all(ws.join("11111111-1111-1111-1111-111111111111/sub")).unwrap();
    std::fs::create_dir_all(ws.join("22222222-2222-2222-2222-222222222222")).unwrap();
    std::fs::write(ws.join("stray.txt"), "rác").unwrap();

    let removed = cleanup_orphans_in(&ws);

    assert_eq!(removed, 2, "phải xoá đúng 2 thư mục job mồ côi");
    assert!(!ws.join("11111111-1111-1111-1111-111111111111").exists());
    assert!(!ws.join("22222222-2222-2222-2222-222222222222").exists());
    assert!(ws.join("stray.txt").exists(), "file thường nằm ngoài workspace/<job>/ không bị xoá");
    assert!(ws.exists(), "bản thân workspace/ phải còn");
    std::fs::remove_dir_all(&ws).ok();
}

#[test]
fn cleanup_orphans_empty_or_missing_dir() {
    // Workspace trống → 0; workspace chưa tồn tại → 0, không panic.
    let ws = std::env::temp_dir().join(format!("rvm_test_empty_{}", Uuid::new_v4()));
    std::fs::create_dir_all(&ws).unwrap();
    assert_eq!(cleanup_orphans_in(&ws), 0);
    std::fs::remove_dir_all(&ws).unwrap();
    let missing = std::env::temp_dir().join(format!("rvm_test_missing_{}", Uuid::new_v4()));
    assert_eq!(cleanup_orphans_in(&missing), 0);
}
