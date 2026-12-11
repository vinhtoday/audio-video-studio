//! Test định vị ffmpeg/ffprobe: URL tải theo hệ điều hành, gợi ý cài đặt,
//! thông báo thiếu ffmpeg, thứ tự tìm binary (nguyên văn từ `ffmpeg.rs`).


use super::*;

use std::path::{Path, PathBuf};

// ----- C5: kiểm ffmpeg lúc khởi động + hướng dẫn theo hệ điều hành -----

#[test]
fn bang_nguon_tai_ffmpeg_moi_nen_tang_co_nguon_con_song() {
    // Bài học CI: sidecar 2.7.x pin URL Linux đã chết (BtbN đổi tên tổ
    // chức + asset n9.0 bị xoá) — bảng nguồn tự duy trì phải tránh tên cũ.
    // 11/12/2026: gyan.dev 503 cả ngày làm job "Build + Test (windows)"
    // đỏ vì Windows khi đó chỉ có đúng 1 nguồn → cần nguồn dự phòng.
    let bang: &[(&str, &str)] = &[
        ("windows", "x86_64"),
        ("macos", "aarch64"),
        ("macos", "x86_64"),
        ("linux", "x86_64"),
        ("linux", "aarch64"),
    ];
    for (os, arch) in bang {
        let nguon = cac_nguon_tai_ffmpeg(os, arch);
        assert!(!nguon.is_empty(), "{os}/{arch} phải có ít nhất 1 nguồn");
        for archives in nguon {
            assert!(!archives.is_empty(), "{os}/{arch}: nguồn phải có archive");
            for u in *archives {
                assert!(u.starts_with("https://"), "{u}");
                assert!(!u.contains("BtbN"), "URL cũ đã chết: {u}");
            }
        }
    }
    // Windows và mac arm64 từng chết nguồn duy nhất → bắt buộc có dự phòng.
    assert!(cac_nguon_tai_ffmpeg("windows", "x86_64").len() >= 2);
    assert!(cac_nguon_tai_ffmpeg("macos", "aarch64").len() >= 2);
    // Archive đầu của mỗi nguồn phải là bản chứa ffmpeg.
    for (os, arch) in bang {
        for archives in cac_nguon_tai_ffmpeg(os, arch) {
            assert!(archives[0].contains("ffmpeg"), "{os}/{arch}: {archives:?}");
        }
    }
    // Nền tảng lạ → không có nguồn (không tự tải bừa).
    assert!(cac_nguon_tai_ffmpeg("haiku", "x86_64").is_empty());
    // Máy đang chạy (CI: linux/macos/windows) phải có nguồn.
    assert!(!cac_nguon_tai_ffmpeg(std::env::consts::OS, std::env::consts::ARCH).is_empty());
    // martin-riedl gói TỪNG binary riêng → nguồn mac phải có bản 2 archive
    // (ffmpeg.zip + ffprobe.zip — URL cũ chỉ có ffmpeg, thiếu ffprobe).
    let mac_intel = cac_nguon_tai_ffmpeg("macos", "x86_64");
    assert!(mac_intel.iter().any(|a| a.len() == 2), "cần 2 archive: {mac_intel:?}");
}

#[test]
fn bung_zip_entry_cho_zip_tung_binary() {
    // martin-riedl gói từng binary riêng (ffprobe.zip chỉ chứa entry
    // `ffprobe`) — sidecar không giải được (nó di chuyển ffmpeg trước),
    // app tự bung đúng entry. Dựng zip y hệt rồi bung ra kiểm.
    use std::io::Write;

    let dir = std::env::temp_dir().join(format!("rvm_bung_zip_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let zip_path = dir.join("ffprobe.zip");
    {
        let f = std::fs::File::create(&zip_path).unwrap();
        let mut zip = zip::ZipWriter::new(f);
        zip.start_file("ffprobe", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all("nội dung ffprobe giả (test)".as_bytes()).unwrap();
        zip.finish().unwrap();
    }
    bung_zip_entry(&zip_path, &dir).unwrap();
    let dest = dir.join("ffprobe");
    assert_eq!(std::fs::read(&dest).unwrap(), "nội dung ffprobe giả (test)".as_bytes());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert!(dest.metadata().unwrap().permissions().mode() & 0o111 != 0, "binary phải có bit chạy");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tai_theo_nguon_toan_nguon_chet_thu_het_va_gop_loi() {
    // Toàn URL chết → lần lượt thử hết mọi nguồn, lỗi gộp đủ và giữ cụm
    // "Tự tải ffmpeg thất bại" (RESOLVE_ERROR đưa vào thông báo thiếu
    // công cụ — test thong_bao_thieu_ffmpeg... phụ thuộc dạng này).
    let dir = std::env::temp_dir().join(format!("rvm_tai_loi_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let err = tai_theo_nguon(
        &[&["https://127.0.0.1:1/a.zip"], &["https://127.0.0.1:1/b.zip", "https://127.0.0.1:1/c.zip"]],
        &dir,
    )
    .expect_err("toàn nguồn chết phải lỗi");
    assert!(err.starts_with("Tự tải ffmpeg thất bại"), "{err}");
    assert!(err.contains("nguồn #1") && err.contains("nguồn #2"), "{err}");
    assert!(err.contains("b.zip"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn don_dep_hong_xoa_binary_le_va_thu_muc_tam() {
    let dir = std::env::temp_dir().join(format!("rvm_don_dep_{}", std::process::id()));
    std::fs::create_dir_all(dir.join(ffmpeg_sidecar::download::UNPACK_DIRNAME)).unwrap();
    let ten_ffmpeg = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    std::fs::write(dir.join(ten_ffmpeg), "binary lẻ sót từ lần tải dở").unwrap();
    std::fs::write(dir.join("ffprobe.zip"), "file khác không được đụng").unwrap();
    don_dep_hong(&dir);
    assert!(!dir.join(ten_ffmpeg).exists(), "binary lẻ phải bị dọn");
    assert!(!dir.join(ffmpeg_sidecar::download::UNPACK_DIRNAME).exists(), "thư mục tạm phải bị dọn");
    assert!(dir.join("ffprobe.zip").exists(), "chỉ dọn binary + thư mục tạm, không đụng file khác");
    let _ = std::fs::remove_dir_all(&dir);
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
