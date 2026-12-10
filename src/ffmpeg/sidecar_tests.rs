//! Test định vị ffmpeg/ffprobe: URL tải theo hệ điều hành, gợi ý cài đặt,
//! thông báo thiếu ffmpeg, thứ tự tìm binary (nguyên văn từ `ffmpeg.rs`).


use super::*;

use std::path::{Path, PathBuf};

// ----- C5: kiểm ffmpeg lúc khởi động + hướng dẫn theo hệ điều hành -----

#[test]
fn url_tai_ffmpeg_con_song() {
    // Bài học CI: sidecar 2.7.x pin URL Linux đã chết (BtbN đổi tên tổ
    // chức + asset n9.0 bị xoá) — bảng URL tự duy trì phải tránh tên cũ.
    let url = tai_ffmpeg_url().expect("nền tảng test phải có URL");
    assert!(url.starts_with("https://"), "{url}");
    assert!(!url.contains("BtbN"), "URL cũ đã chết: {url}");
    if cfg!(target_os = "linux") {
        assert!(url.contains("FFmpeg-Builds"), "{url}");
    }
}

#[test]
fn goi_y_cai_ffmpeg_theo_he_dieu_hanh() {
    let win = ffmpeg_install_hint(HostOs::Windows);
    assert!(win.contains("winget install"), "{win}");
    assert!(win.contains("choco install ffmpeg"), "{win}");
    assert!(win.contains("gyan.dev"), "{win}");
    let mac = ffmpeg_install_hint(HostOs::Macos);
    assert!(mac.contains("brew install ffmpeg"), "{mac}");
    assert!(!mac.contains("apt"), "{mac}");
    let linux = ffmpeg_install_hint(HostOs::Linux);
    assert!(linux.contains("apt install ffmpeg"), "{linux}");
    assert!(linux.contains("dnf install ffmpeg"), "{linux}");
    assert!(linux.contains("pacman -S ffmpeg"), "{linux}");
    // Không đụng nhau: mỗi hệ có gói riêng.
    assert!(!win.contains("brew") && !linux.contains("winget"));
}

#[test]
fn goi_y_windows_nua_lenh_winget_va_cach_them_vao_path() {
    // 0.9.0: thiếu ffmpeg trên Windows phải thấy ngay (1) lệnh cài và
    // (2) CÁCH đưa ffmpeg vào PATH — không chỉ nói "thêm vào PATH".
    let win = ffmpeg_install_hint(HostOs::Windows);
    assert!(win.contains("winget install --id Gyan.FFmpeg -e"), "{win}");
    assert!(win.contains("MỞ LẠI cửa sổ terminal"), "cửa sổ cũ không thấy PATH mới: {win}");
    assert!(win.contains("sysdm.cpl") && win.contains("Environment Variables"), "{win}");
    assert!(win.contains("SetEnvironmentVariable"), "phải có cách làm từ PowerShell: {win}");
    assert!(win.contains("C:\\ffmpeg\\bin"), "{win}");
    // Thông báo thiếu công cụ lắp gợi ý của đúng hệ đang chạy.
    let msg = missing_ffmpeg_message("ffmpeg", Path::new("ffmpeg"), HostOs::Windows, None);
    assert!(msg.contains("winget install --id Gyan.FFmpeg -e"), "{msg}");
    assert!(msg.contains("sysdm.cpl"), "{msg}");
    assert!(!msg.contains("apt install"), "{msg}");
}

#[test]
fn host_os_hien_tai_khop_cfg() {
    let os = HostOs::current();
    if cfg!(windows) {
        assert_eq!(os, HostOs::Windows);
    } else if cfg!(target_os = "macos") {
        assert_eq!(os, HostOs::Macos);
    } else {
        assert_eq!(os, HostOs::Linux);
    }
}

#[test]
fn thong_bao_thieu_ffmpeg_co_duong_dan_huong_dan_va_goi_y() {
    let msg = missing_ffmpeg_message(
        "ffmpeg",
        Path::new("/usr/local/bin/ffmpeg"),
        HostOs::Linux,
        Some("Tự tải ffmpeg thất bại: không có mạng"),
    );
    assert!(msg.contains("THIẾU CÔNG CỤ: ffmpeg"), "{msg}");
    assert!(msg.contains("/usr/local/bin/ffmpeg"), "{msg}");
    assert!(msg.contains("apt install ffmpeg"), "{msg}");
    assert!(msg.contains("RVM_FFMPEG_PATH"), "{msg}");
    assert!(msg.contains("--check"), "{msg}");
    assert!(msg.contains("không có mạng"), "phải nêu lý do tự tải lỗi: {msg}");
    // Không có lỗi tự tải → không in dòng "Đã thử tự tải".
    let msg2 = missing_ffmpeg_message("ffprobe", Path::new("ffprobe"), HostOs::Windows, None);
    assert!(msg2.contains("THIẾU CÔNG CỤ: ffprobe"), "{msg2}");
    assert!(!msg2.contains("Đã thử tự tải"), "{msg2}");
    assert!(msg2.contains("winget install"), "{msg2}");
}

#[test]
fn thu_muc_tim_bin_chay_truoc_roi_canh_exe_khong_trung() {
    let cwd = Path::new("/home/u/app");
    let exe = Path::new("/opt/rvm");
    let dirs = bin_search_dirs(cwd, Some(exe));
    assert_eq!(dirs, vec![PathBuf::from("/home/u/app/bin"), PathBuf::from("/opt/rvm/bin")]);
    // Cùng thư mục → chỉ 1 lần.
    assert_eq!(bin_search_dirs(cwd, Some(cwd)), vec![PathBuf::from("/home/u/app/bin")]);
    // Không biết thư mục exe → vẫn có cwd/bin.
    assert_eq!(bin_search_dirs(cwd, None), vec![PathBuf::from("/home/u/app/bin")]);
}

#[test]
fn which_in_path_tra_ten_tran_va_kiem_duong_dan_day_du() {
    // Máy build/test phải có ffmpeg (CI cài sẵn); không có thì bỏ qua phần PATH.
    // Máy build/test có ffmpeg trong PATH (CI cài sẵn); không có thì bỏ qua.
    let bare = Path::new("ffmpeg");
    if let Some(p) = which_in_path(bare) {
        assert!(p.is_absolute() && p.is_file(), "{}", p.display());
        assert_ne!(p, PathBuf::from("ffmpeg"), "phải là đường dẫn đầy đủ");
        // Đường dẫn đầy đủ → trả nguyên; không tồn tại → None.
        assert_eq!(which_in_path(&p), Some(p));
    }
    assert_eq!(which_in_path(Path::new("/khong-ton-tai/ffmpeg-xyz")), None);
    assert_eq!(which_in_path(Path::new("khong-ton-tai-rvm-xyz")), None);
}

#[test]
fn tool_version_doc_dong_dau_cua_ffmpeg_that() {
    let Some(ffmpeg) = which_in_path(Path::new("ffmpeg")) else { return };
    let v = tool_version(&ffmpeg).expect("ffmpeg -version phải chạy được");
    assert!(v.starts_with("ffmpeg version"), "{v}");
    assert!(tool_version(Path::new("/khong-ton-tai/ffmpeg-xyz")).is_none());
}
