//! Test hàng đợi: giới hạn song song, hàng đợi/RVM_MAX_JOBS, thử lại, vòng đời
//! job cha/con, chia phần, huỷ, ghi chú job (nguyên văn từ `jobs.rs`).


use super::*;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::split::{Span};

#[test]
fn part_parallel_trong_gioi_han_k3() {
    let n = part_parallel();
    assert!((1..=4).contains(&n), "part_parallel = {n} ngoài 1..=4");
}

#[test]
fn parent_progress_khong_bao_gio_lui() {
    // 2 con, con 1 xong (100), con 2 bắt đầu (0) → cha giữ 50, không rơi.
    let p = parent_progress(&[100.0, 0.0], 50.0);
    assert_eq!(p, 50.0, "con mới bắt đầu không kéo cha xuống");
    // Trung bình tăng → cha theo.
    assert!((parent_progress(&[100.0, 40.0], 50.0) - 70.0).abs() < 1e-9);
    // Chuỗi đầy đủ: 2 con chạy song song, tiến độ chỉ tăng.
    let seq = [
        vec![10.0, 0.0],   // cha = 5
        vec![80.0, 5.0],   // cha = 42.5
        vec![100.0, 30.0], // cha = 65
        vec![100.0, 0.0],  // báo lại 50? → không, giữ 65
        vec![100.0, 100.0],// cha = 100
    ];
    let mut prev = 0.0;
    let mut seen: Vec<f64> = Vec::new();
    for children in seq {
        prev = parent_progress(&children, prev);
        seen.push(prev);
    }
    assert_eq!(seen, vec![5.0, 42.5, 65.0, 65.0, 100.0]);
    // Kẹp ngoài khoảng.
    assert_eq!(parent_progress(&[150.0], 0.0), 100.0);
    assert_eq!(parent_progress(&[-20.0], 0.0), 0.0);
    // Không có con → giữ nguyên giá trị cũ.
    assert_eq!(parent_progress(&[], 42.0), 42.0);
}

#[test]
fn parent_progress_tu_trung_binh_khi_chua_co_gia_tri() {
    // Lần đầu (previous = 0): đúng trung bình.
    assert!((parent_progress(&[30.0, 50.0], 0.0) - 40.0).abs() < 1e-9);
    // 3 con: một con xong giữa chừng, 2 con mới chạy.
    assert!((parent_progress(&[100.0, 20.0, 20.0], 0.0) - 140.0 / 3.0).abs() < 1e-9);
}

#[test]
fn part_parallel_mac_dinh_theo_so_loi_k3() {
    // Không đặt RVM_PART_PARALLEL (env test sạch) — phải về max(1, ncpu/4) chặn 1..=4.
    // Lưu ý: nếu env đã đặt ở môi trường chạy test, kết quả vẫn phải hợp lệ.
    if std::env::var("RVM_PART_PARALLEL").is_err() {
        let ncpu = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
        assert_eq!(part_parallel(), (ncpu / 4).clamp(1, 4));
    }
}

// -----------------------------------------------------------------
// C4: hàng đợi + thử lại + RVM_MAX_JOBS.
// -----------------------------------------------------------------

#[test]
fn parse_max_jobs_mac_dinh_1_toi_da_4() {
    assert_eq!(parse_max_jobs(None), 1);
    assert_eq!(parse_max_jobs(Some("")), 1);
    assert_eq!(parse_max_jobs(Some("  ")), 1);
    assert_eq!(parse_max_jobs(Some("1")), 1);
    assert_eq!(parse_max_jobs(Some(" 3 ")), 3);
    assert_eq!(parse_max_jobs(Some("4")), 4);
    assert_eq!(parse_max_jobs(Some("8")), 4, "vượt tối đa → kẹp về 4");
    assert_eq!(parse_max_jobs(Some("0")), 1);
    assert_eq!(parse_max_jobs(Some("-2")), 1);
    assert_eq!(parse_max_jobs(Some("abc")), 1);
}

#[tokio::test]
async fn hang_doi_cho_slot_khi_toi_da_job() {
    let store = JobStore::new(); // RVM_MAX_JOBS mặc định 1
    let a = Uuid::new_v4();
    let b = Uuid::new_v4();
    store.insert(job_with_children_setlabel(&a, "A")).await;
    store.insert(job_with_children_setlabel(&b, "B")).await;
    // A chiếm slot duy nhất.
    let permit_a = store.acquire_job_slot(&a).await.expect("job A có slot");
    assert!(store.get_status(&a).await.unwrap().status == JobStatus::Running);
    // B phải CHỜ: timeout 150ms vẫn chưa có slot.
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(150), store.acquire_job_slot(&b))
            .await
            .is_err(),
        "job B phải chờ khi A còn giữ slot"
    );
    assert_eq!(store.get_status(&b).await.unwrap().queue_pos, Some(1), "B đứng đầu hàng chờ");
    // Thả slot → B chạy.
    drop(permit_a);
    let permit_b = tokio::time::timeout(std::time::Duration::from_secs(2), store.acquire_job_slot(&b))
        .await
        .expect("B có slot sau khi A thả")
        .expect("B vẫn queued");
    assert!(store.get_status(&b).await.unwrap().status == JobStatus::Running);
    // Job bị huỷ khi đang chờ → có slot cũng không chạy.
    let c = Uuid::new_v4();
    store.insert(job_with_children_setlabel(&c, "C")).await;
    store.cancel(&c).await;
    drop(permit_b);
    assert!(store.acquire_job_slot(&c).await.is_none(), "job đã huỷ không chạy");
}

#[tokio::test]
async fn vi_tri_hang_doi_theo_thu_tu_tao() {
    let store = JobStore::new();
    let ids: Vec<Uuid> = (0..3).map(|_| Uuid::new_v4()).collect();
    for (i, id) in ids.iter().enumerate() {
        store.insert(job_with_children_setlabel(id, &format!("J{i}"))).await;
    }
    let q = store.queue_snapshot().await;
    assert_eq!(q.len(), 3);
    // Mới nhất trước; vị trí hàng đợi 1..3 theo thứ tự tạo.
    assert_eq!(q[0].label, "J2");
    assert_eq!(q.iter().map(|j| j.queue_pos).collect::<Vec<_>>(), vec![Some(3), Some(2), Some(1)]);
    for id in &ids {
        assert_eq!(store.get_status(id).await.unwrap().status, JobStatus::Queued);
    }
}

#[tokio::test]
async fn reset_for_retry_chi_ap_dung_job_loi() {
    let store = JobStore::new();
    let id = Uuid::new_v4();
    let payload = RetryPayload {
        // JobOptions không có Default — dựng qua serde (mọi field có default).
        options: serde_json::from_str(r#"{"presets":[]}"#).unwrap(),
        uploads: Uploads::default(),
        video_paths: vec![PathBuf::from("/in/v.mp4")],
        audio_paths: vec![PathBuf::from("/in/a.wav")],
    };
    let mut j = job_with_children_setlabel(&id, "Lỗi");
    j.retry = Some(Arc::new(payload));
    store.insert(j).await;
    // Chưa lỗi → không retry được.
    assert!(store.reset_for_retry(&id).await.is_none());
    store.update(&id, |j| j.status = JobStatus::Error).await;
    store.update(&id, |j| j.error = Some("ffmpeg lỗi".into())).await;
    store.update(&id, |j| j.children[0].progress = 40.0).await;
    let p = store.reset_for_retry(&id).await.expect("job lỗi có retry");
    assert_eq!(p.video_paths, vec![PathBuf::from("/in/v.mp4")]);
    let s = store.get_status(&id).await.unwrap();
    assert!(s.status == JobStatus::Queued && s.error.is_none() && s.progress == 0.0);
    assert!(s.children.iter().all(|c| c.progress == 0.0 && c.filename.is_none()));
    // Retry xong (đã chuyển Queued) → lần thứ hai không chạy lại.
    assert!(store.reset_for_retry(&id).await.is_none());
}

// -----------------------------------------------------------------
// Hồi quy mục 3 (bản 0.4.1): vòng đời job con + tổng hợp job cha.
// -----------------------------------------------------------------

#[tokio::test]
async fn finalizing_cha_khong_done_truoc_khi_co_zip() {
    // Job mới tạo có finalizing = true (như create_job): mọi con xong mà
    // run_job còn bước nén zip → cha vẫn "running", progress đã 100.
    let store = JobStore::new();
    let mut job = job_with_children();
    job.finalizing = true;
    let id = job.id;
    store.insert(job).await;
    for k in ["tiktok", "fb", "yt"] {
        store
            .update_child(&id, k, |c| {
                c.status = JobStatus::Done;
                c.progress = 100.0;
            })
            .await;
    }
    let st = store.get_status(&id).await.unwrap();
    assert_eq!(st.status, JobStatus::Running, "chưa có zip thì chưa báo xong");
    assert_eq!((st.progress, st.done_count, st.total_count), (100.0, 3, 3));
    assert!(!st.has_zip);
    // Nén xong → finish() mới chuyển done.
    store.finish(&id).await;
    let st = store.get_status(&id).await.unwrap();
    assert_eq!(st.status, JobStatus::Done);
    // Huỷ / lỗi tất cả các phần thì không chờ zip (job không có gì để nén).
    let mut job2 = job_with_children();
    job2.finalizing = true;
    let id2 = job2.id;
    store.insert(job2).await;
    for k in ["tiktok", "fb", "yt"] {
        store
            .update_child(&id2, k, |c| c.status = JobStatus::Error)
            .await;
    }
    assert_eq!(store.get_status(&id2).await.unwrap().status, JobStatus::Error);
}

#[tokio::test]
async fn child_lifecycle_queued_running_done() {
    // Giả lập đúng trình tự run_job thật: con được slot → running,
    // ffmpeg báo progress riêng → xong → done.
    let store = JobStore::new();
    let job = job_with_children();
    let id = job.id;
    store.insert(job).await;

    // Đầu job: mọi con queued, cha queued, progress 0.
    let st = store.get_status(&id).await.unwrap();
    assert!(st.children.iter().all(|c| c.status == JobStatus::Queued));
    assert_eq!(st.status, JobStatus::Queued);

    // mark_child_running chỉ đúng con được slot; con khác vẫn queued.
    store.mark_child_running(&id, "tiktok").await;
    store.mark_child_running(&id, "fb").await;
    let st = store.get_status(&id).await.unwrap();
    assert_eq!(st.children[0].status, JobStatus::Running);
    assert_eq!(st.children[1].status, JobStatus::Running);
    assert_eq!(st.children[2].status, JobStatus::Queued);
    // Cha chuyển running ngay khi có con chạy.
    assert_eq!(st.status, JobStatus::Running);

    // Progress từ ffmpeg chỉ cập nhật con đang chạy/đợi — con queued
    // (chưa có slot) KHÔNG nhận progress của con khác.
    store.set_child_progress(&id, "tiktok", 40.0).await;
    let st = store.get_status(&id).await.unwrap();
    assert_eq!(st.children[0].progress, 40.0);
    assert_eq!(st.children[2].progress, 0.0);
    // Progress cha = trung bình các con.
    assert!((st.progress - 40.0 / 3.0).abs() < 1e-9);

    // Con xong: done + progress chốt 100.
    store
        .update_child(&id, "tiktok", |c| {
            c.status = JobStatus::Done;
            c.progress = 100.0;
            c.filename = Some("tiktok.mp4".into());
        })
        .await;
    // Progress đến muộn sau khi done KHÔNG được ghi đè mốc 100.
    store.set_child_progress(&id, "tiktok", 55.0).await;
    let st = store.get_status(&id).await.unwrap();
    assert_eq!(st.children[0].status, JobStatus::Done);
    assert_eq!(st.children[0].progress, 100.0);

    // Các con còn lại lần lượt done → cha done, progress 100.
    store.update_child(&id, "fb", |c| c.status = JobStatus::Done).await;
    store.update_child(&id, "yt", |c| c.status = JobStatus::Done).await;
    let st = store.get_status(&id).await.unwrap();
    assert_eq!(st.status, JobStatus::Done);
    assert_eq!(st.done_count, 3);
    assert_eq!(st.progress, 100.0);
}

#[tokio::test]
async fn child_error_partial_still_done_parent() {
    // 1 con lỗi, 2 con tốt → cha done với thông báo "x/3 thành công".
    let store = JobStore::new();
    let job = job_with_children();
    let id = job.id;
    store.insert(job).await;
    store.mark_child_running(&id, "tiktok").await;
    store.mark_child_running(&id, "fb").await;
    store.update_child(&id, "tiktok", |c| c.status = JobStatus::Done).await;
    store
        .update_child(&id, "fb", |c| {
            c.status = JobStatus::Error;
            c.error = Some("ffmpeg lỗi".into());
        })
        .await;
    store.update_child(&id, "yt", |c| c.status = JobStatus::Done).await;
    let st = store.get_status(&id).await.unwrap();
    assert_eq!(st.status, JobStatus::Done);
    assert_eq!(st.done_count, 2);
    assert!(st.error.as_deref().unwrap_or("").contains("2/3"));
}

#[tokio::test]
async fn child_cancelled_marks_parent_cancelled() {
    // Huỷ giữa chừng: con chưa chạy → cancelled, cha cancelled.
    let store = JobStore::new();
    let job = job_with_children();
    let id = job.id;
    store.insert(job).await;
    store.mark_child_running(&id, "tiktok").await;
    store.update_child(&id, "tiktok", |c| c.status = JobStatus::Done).await;
    // cancel(): con queued → cancelled, cha → cancelled.
    assert!(store.cancel(&id).await);
    let st = store.get_status(&id).await.unwrap();
    assert_eq!(st.status, JobStatus::Cancelled);
    assert_eq!(st.children[1].status, JobStatus::Cancelled);
    assert_eq!(st.children[2].status, JobStatus::Cancelled);
    // Con đã done vẫn giữ done.
    assert_eq!(st.children[0].status, JobStatus::Done);
}

#[tokio::test]
async fn running_child_not_demoted_by_late_progress() {
    // Bất biến: progress callback trễ không được làm hỏng trạng thái con.
    let store = JobStore::new();
    let job = job_with_children();
    let id = job.id;
    store.insert(job).await;
    store.mark_child_running(&id, "tiktok").await;
    store.set_child_progress(&id, "tiktok", 99.0).await;
    // mark_child_running lần 2 (idempotent) không đổi gì.
    store.mark_child_running(&id, "tiktok").await;
    let st = store.get_status(&id).await.unwrap();
    assert_eq!(st.children[0].status, JobStatus::Running);
    assert_eq!(st.children[0].progress, 99.0);
}

#[tokio::test]
async fn progress_job_con_phan_cong_vao_cha_khong_lui() {
    let store = JobStore::new();
    let job = job_with_children();
    let id = job.id;
    store.insert(job).await;
    let mut plans: HashMap<String, Vec<Span>> = HashMap::new();
    plans.insert("tiktok".into(), vec![(0.0, 10.0), (10.0, 20.0)]);
    store.expand_children(&id, &plans).await;

    // Chỉ phần 2 của tiktok chạy tới 50% → cha = 50/4 = 12.5.
    store.mark_child_running(&id, "tiktok.phan2").await;
    store.set_child_progress(&id, "tiktok.phan2", 50.0).await;
    let st = store.get_status(&id).await.unwrap();
    assert_eq!(st.progress, 12.5);
    let c = |k: &str| st.children.iter().find(|c| c.key == k).unwrap().clone();
    assert_eq!(c("tiktok.phan1").status, JobStatus::Queued);
    assert_eq!(c("tiktok.phan2").status, JobStatus::Running);
    assert_eq!(c("tiktok.phan1").progress, 0.0);
    // Phần 1 bắt đầu chạy (progress về 0) → cha không lùi.
    store.mark_child_running(&id, "tiktok.phan1").await;
    let st = store.get_status(&id).await.unwrap();
    assert_eq!(st.progress, 12.5, "cha không lùi khi job con mới bắt đầu");
    // Xong hết → 100, tên file theo khoá phần.
    store.update_child(&id, "tiktok.phan1", |c| {
        c.status = JobStatus::Done;
        c.progress = 100.0;
        c.filename = Some("Ten_phan1.mp4".into());
    })
    .await;
    for k in ["tiktok.phan2", "fb", "yt"] {
        store.update_child(&id, k, |c| {
            c.status = JobStatus::Done;
            c.progress = 100.0;
        })
        .await;
    }
    let st = store.get_status(&id).await.unwrap();
    assert_eq!((st.status, st.progress, st.done_count, st.total_count), (JobStatus::Done, 100.0, 4, 4));
    assert_eq!(store.get_child_display_name(&id, "tiktok.phan1").await.as_deref(), Some("Ten_phan1.mp4"));
    // Khoá cũ của preset không còn tồn tại → không trả gì.
    assert_eq!(store.get_child_display_name(&id, "tiktok").await, None);
}

#[tokio::test]
async fn cancel_danh_dau_ca_phan_chua_chay() {
    let store = JobStore::new();
    let mut job = job_with_children();
    job.cancel = Some(CancellationToken::new());
    job.status = JobStatus::Running;
    let id = job.id;
    store.insert(job).await;
    let mut plans: HashMap<String, Vec<Span>> = HashMap::new();
    plans.insert("fb".into(), vec![(0.0, 10.0), (10.0, 20.0), (20.0, 30.0)]);
    store.expand_children(&id, &plans).await;

    assert!(store.cancel(&id).await);
    let st = store.get_status(&id).await.unwrap();
    assert_eq!(st.status, JobStatus::Cancelled);
    assert!(st.children.iter().all(|c| c.status == JobStatus::Cancelled), "mọi phần chưa chạy đều bị huỷ");
}

/// Huỷ đúng lúc pipeline còn bước cuối (route huỷ xoá thư mục job ngay):
/// token huỷ phải còn tra được, lỗi phát sinh sau đó KHÔNG đổi "đã huỷ"
/// thành "lỗi", job con lỗi cũng không đổi trạng thái cha.
#[tokio::test]
async fn huy_roi_khong_bi_ghi_de_bang_loi_phat_sinh_sau_do() {
    let store = JobStore::new();
    let mut job = job_with_children();
    job.cancel = Some(CancellationToken::new());
    job.status = JobStatus::Running;
    let id = job.id;
    store.insert(job).await;
    for k in ["tiktok", "fb", "yt"] {
        store.mark_child_running(&id, k).await;
    }

    assert!(store.cancel(&id).await);
    assert!(store.was_cancelled(&id).await);
    // Token vẫn lấy được theo job_id và đã ở trạng thái huỷ → mọi run_step
    // sau đó dừng ngay, không chạy nốt ffmpeg trên file đã bị dọn.
    let token = store.get_cancel_token(&id).await.expect("token huỷ không bị take()");
    assert!(token.is_cancelled());
    assert!(is_cancelled(&store, &id).await);

    // Bước cuối của chuỗi chung báo lỗi (ffprobe không thấy file) → bỏ qua.
    fail(&store, &id, "Không đo được clip sau chuẩn hoá.").await;
    let st = store.get_status(&id).await.unwrap();
    assert_eq!(st.status, JobStatus::Cancelled);
    assert!(st.error.is_none(), "job đã huỷ không bị gắn thông báo lỗi");

    // Hai phần kịp xong, phần còn lại lỗi (file trung gian đã bị dọn) → cha
    // vẫn "đã huỷ", không thành "xong 2/3" kèm thông báo lỗi.
    for k in ["tiktok", "fb"] {
        store
            .update_child(&id, k, |c| {
                c.status = JobStatus::Done;
                c.progress = 100.0;
            })
            .await;
    }
    store
        .update_child(&id, "yt", |c| {
            c.status = JobStatus::Error;
            c.error = Some("ffmpeg lỗi".into());
        })
        .await;
    let st = store.get_status(&id).await.unwrap();
    assert_eq!(st.status, JobStatus::Cancelled);
    assert!(st.error.is_none());

    // Huỷ quá muộn (mọi job con đều xong) thì vẫn báo xong — không mất kết quả.
    let store2 = JobStore::new();
    let mut job2 = job_with_children();
    job2.cancel = Some(CancellationToken::new());
    job2.status = JobStatus::Running;
    let id2 = job2.id;
    store2.insert(job2).await;
    assert!(store2.cancel(&id2).await);
    for k in ["tiktok", "fb", "yt"] {
        store2
            .update_child(&id2, k, |c| {
                c.status = JobStatus::Done;
                c.progress = 100.0;
            })
            .await;
    }
    store2.finish(&id2).await;
    assert_eq!(store2.get_status(&id2).await.unwrap().status, JobStatus::Done);

    // Job thường (chưa huỷ) báo lỗi như cũ.
    let store3 = JobStore::new();
    let job3 = job_with_children();
    let id3 = job3.id;
    store3.insert(job3).await;
    fail(&store3, &id3, "Lỗi thật").await;
    let st = store3.get_status(&id3).await.unwrap();
    assert_eq!(st.status, JobStatus::Error);
    assert_eq!(st.error.as_deref(), Some("Lỗi thật"));
}

#[tokio::test]
async fn job_notes_xuat_hien_trong_status_va_khong_trung() {
    let store = JobStore::new();
    let job = job_with_children();
    let id = job.id;
    let notes = vec!["Crossfade điểm nối đã TẮT: chuỗi video chỉ dài 0.80s (cần ≥ 1s) — lặp cắt cứng.".to_string()];
    store.insert(job).await;
    store.add_note(&id, notes[0].clone()).await;
    store.add_note(&id, notes[0].clone()).await;
    let resp = store.get_status(&id).await.unwrap();
    assert_eq!(resp.notes, notes, "ghi chú có trong response, không thêm trùng");
    let json = serde_json::to_value(&resp).unwrap();
    assert_eq!(json["notes"][0], serde_json::json!(notes[0]));
}

#[tokio::test]
async fn job_status_khong_gui_notes_khi_trong() {
    let store = JobStore::new();
    let job = job_with_children();
    let id = job.id;
    store.insert(job).await;
    let json = serde_json::to_value(store.get_status(&id).await.unwrap()).unwrap();
    assert!(json.get("notes").is_none(), "không có ghi chú thì không gửi field: {json}");
}

#[tokio::test]
async fn loi_luu_output_khong_duoc_bao_thanh_cong() {
    let root = std::env::temp_dir().join(format!("missing-{}", Uuid::new_v4()));
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let store = JobStore::new().with_output_dir(root.join("out"), tx);
    let job = job_with_children();
    let id = job.id;
    store.insert(job).await;
    let token = CancellationToken::new();
    let mut set = tokio::task::JoinSet::new();
    set.spawn(async move { vec![("fb".to_owned(), Ok(root.join("missing.mp4")))] });
    let err = drain_preset_results(&store, &id, &token, set).await.unwrap_err();
    assert!(err.contains("Không lưu được output"));
    assert!(token.is_cancelled());
    assert!(rx.try_recv().is_err());
    assert_eq!(store.get_status(&id).await.unwrap().done_count, 0);
}
