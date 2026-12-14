//! Workspace và dọn dẹp: đường dẫn workspace/kho/thư mục job, dọn thư mục
//! job mồ côi lúc khởi động và dọn sau khi job chạy xong.


use std::path::PathBuf;

use uuid::Uuid;

use super::{JobStatus, RenderDone};

/// Thư mục làm việc: `<data_dir>/workspace/<job_id>/` (M8: data dir theo
/// RVM_DATA_DIR / tương thích CWD / cạnh exe).
pub fn workspace_dir() -> PathBuf {
    crate::datadir::data_dir().join("workspace")
}

/// Thư mục kho output đã xuất (A2/A3) trong thư mục dữ liệu.
pub fn library_dir() -> PathBuf {
    crate::datadir::data_dir().join("library")
}

/// Đường dẫn tuyệt đối tới thư mục job. Concat demuxer giải quy đường dẫn
/// trong list.txt theo thư mục chứa list.txt nên mọi path phải absolute.
pub fn job_dir_abs(job_id: &Uuid) -> PathBuf {
    workspace_dir().join(job_id.to_string())
}

/// Xoá các thư mục job mồ côi trong `ws_dir` (mặc định `workspace_dir()`) —
/// tàn dư của lần chạy trước bị kill đột ngột (mất điện, kill -9, crash).
/// Được gọi NGAY lúc khởi động, trước khi nhận job mới: lúc này chưa có job
/// nào đang chạy nên mọi thư mục con đều là rác an toàn để xoá (output tốt
/// đã nằm trong library/). Trả về số thư mục đã xoá.
pub fn cleanup_orphan_job_dirs() -> usize {
    cleanup_orphans_in(&workspace_dir())
}

/// Bản có tham số của [cleanup_orphan_job_dirs] — unit test dùng thư mục tạm.
pub(super) fn cleanup_orphans_in(ws_dir: &std::path::Path) -> usize {
    let rd = match std::fs::read_dir(ws_dir) {
        Ok(rd) => rd,
        Err(e) => {
            tracing::warn!(target: "radio_video_merger::jobs", "Không đọc được workspace để dọn mồ côi: {e}");
            return 0;
        }
    };
    let mut removed = 0usize;
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            match std::fs::remove_dir_all(&p) {
                Ok(()) => removed += 1,
                Err(err) => {
                    tracing::warn!(target: "radio_video_merger::jobs", "Không dọn được thư mục mồ côi {}: {err}", p.display());
                }
            }
        }
    }
    if removed > 0 {
        tracing::info!(target: "radio_video_merger::jobs", "Đã dọn {removed} thư mục job mồ côi từ lần chạy trước.");
    }
    removed
}

/// Bước 6 của [run_job]: xoá file trung gian, dọn thư mục job (chỉ giữ
/// `outputs.zip`) rồi chuyển job sang "done" (thân hàm giữ nguyên văn).
pub(super) async fn cleanup_job_dir(done: RenderDone) {
    let RenderDone {
        store,
        job_id,
        intermediates,
        ok_outputs,
        ..
    } = done;

    // 6. Dọn đúng các file trung gian đã tạo (clip chuẩn hoá, chuỗi ghép, list).
    for p in &intermediates {
        let _ = tokio::fs::remove_file(p).await;
    }

    // K3: người dùng bấm Huỷ trong pha nén zip → KHÔNG dọn workspace (input
    // + parts.json phải còn để "Tiếp tục các phần chưa xong"). finish() tắt
    // `finalizing` rồi recompute theo job con — mọi job con đã xong nên có
    // thể lật thành "done"; buộc lại "đã huỷ" (zip chưa đóng xong, lệnh huỷ
    // không được nuốt). Huỷ QUÁ MUỘN (zip đã xong) không đi nhánh này.
    if store.was_cancelled(&job_id).await {
        tracing::info!(target: "radio_video_merger::jobs", job = %job_id,
            "Job bị huỷ trong pha cuối — giữ input + parts.json để Tiếp tục, chỉ dọn trung gian.");
        store.finish(&job_id).await;
        store.update(&job_id, |j| j.status = JobStatus::Cancelled).await;
        return;
    }

    // 6b. Job thanh cong: output da copy vao library (drain_preset_results),
    //     moi input/trung gian khong con tac dung - don ca thu muc, CHI GIU
    //     outputs.zip (route /download zip dang phuc vu tu day). Khong don
    //     thi workspace phinh to vo han khi app lau dai.
    if !ok_outputs.is_empty() {
        let dir = job_dir_abs(&job_id);
        let keep_zip = dir.join("outputs.zip");
        let mut entries = match tokio::fs::read_dir(&dir).await {
            Ok(rd) => rd,
            Err(_) => {
                tracing::info!(target: "radio_video_merger::jobs", job = %job_id, "Job cha hoan tat: {} output", ok_outputs.len());
                store.finish(&job_id).await;
                return;
            }
        };
        while let Ok(Some(e)) = entries.next_entry().await {
            let p = e.path();
            if p == keep_zip {
                continue;
            }
            if p.is_dir() {
                let _ = tokio::fs::remove_dir_all(&p).await;
            } else {
                let _ = tokio::fs::remove_file(&p).await;
            }
        }
    }
    tracing::info!(target: "radio_video_merger::jobs", job = %job_id, "Job cha hoan tat: {} output", ok_outputs.len());
    // B2: mọi bước cuối đã xong (zip đã có) → mới chuyển job sang "done".
    store.finish(&job_id).await;

}
