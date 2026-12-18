//! Test tên file output theo preset/tên sản phẩm/mẫu đặt tên.


use super::*;

use crate::naming::OutputNamePlan;

/// Một phần render (index/total) — dùng chung cho các test tên file.
fn part(index: usize, total: usize) -> crate::jobs::ChildPart {
    crate::jobs::ChildPart { index, total, start: 0.0, end: 0.0 }
}

#[test]
fn output_filename_phan_theo_quy_tac_a2() {
    let t = target("tiktok_9x16", Some(180));
    let named = OutputNamePlan::default_plan("Ten", false, "2026-01-01");
    let unnamed = OutputNamePlan::default_plan("", false, "2026-01-01");
    assert_eq!(output_filename(&t, &named, false, Some(&part(1, 3))), "Ten_phan1.mp4");
    assert_eq!(output_filename(&t, &named, true, Some(&part(2, 3))), "Ten_tiktok_9x16_phan2.mp4");
    assert_eq!(output_filename(&t, &named, false, None), "Ten.mp4");
    assert_eq!(output_filename(&t, &unnamed, false, Some(&part(3, 3))), "radio_tiktok_9x16_1080x1920_phan3.mp4");
}

#[test]
fn output_filename_dem_so_0_khi_nhieu_phan_k3() {
    let t = target("tiktok_9x16", Some(600));
    let named = OutputNamePlan::default_plan("Ten", false, "2026-01-01");
    let unnamed = OutputNamePlan::default_plan("", false, "2026-01-01");
    // ≥ 10 phần → đệm tới độ rộng của tổng; ≥ 100 phần → 3 chữ số.
    assert_eq!(output_filename(&t, &named, false, Some(&part(1, 12))), "Ten_phan01.mp4");
    assert_eq!(output_filename(&t, &named, false, Some(&part(12, 12))), "Ten_phan12.mp4");
    assert_eq!(output_filename(&t, &named, true, Some(&part(7, 100))), "Ten_tiktok_9x16_phan007.mp4");
    assert_eq!(output_filename(&t, &unnamed, false, Some(&part(7, 100))), "radio_tiktok_9x16_1080x1920_phan007.mp4");
    // < 10 phần → KHÔNG đệm (không đổi tên với ít phần).
    assert_eq!(output_filename(&t, &named, false, Some(&part(1, 9))), "Ten_phan1.mp4");
}

#[test]
fn output_filename_theo_mau_c2() {
    let t = target("tiktok_9x16", Some(180));
    let mp3 = target("audio_only", Some(0));
    let plan = |p: &str| OutputNamePlan::new(Some(p), "Kem chống nắng", true, "2026-12-01").expect("mẫu hợp lệ");
    // Thiếu {preset} + nhiều preset → tự nối preset; thiếu {phan} + chia phần → tự nối _phan<n>.
    let p = plan("{ten}-{ngay}");
    assert_eq!(output_filename(&t, &p, false, None), "Kem-chong-nang-2026-12-01.mp4");
    assert_eq!(output_filename(&t, &p, true, Some(&part(2, 3))), "Kem-chong-nang-2026-12-01_tiktok_9x16_phan2.mp4");
    assert_eq!(output_filename(&mp3, &p, false, None), "Kem-chong-nang-2026-12-01.mp3");
    // Có đủ thẻ → dùng nguyên mẫu.
    let p = plan("{ngay}/{ten}".replace('/', "_").as_str());
    assert_eq!(output_filename(&t, &p, false, None), "2026-12-01_Kem-chong-nang.mp4");
    let p = plan("{phan}_{preset}");
    assert_eq!(output_filename(&t, &p, true, Some(&part(1, 3))), "1_tiktok_9x16.mp4");
    assert_eq!(output_filename(&t, &p, true, None), "tiktok_9x16.mp4");
    // Mẫu không có {ten} mà tên trống vẫn ra tên; mẫu ra rỗng → tên mặc định cũ.
    let p = plan("{ngay}");
    assert_eq!(output_filename(&t, &p, false, None), "2026-12-01.mp4");
    let p = OutputNamePlan::new(Some("{phan}"), "", false, "2026-12-01").expect("mẫu hợp lệ");
    assert_eq!(output_filename(&t, &p, false, None), "radio_tiktok_9x16_1080x1920.mp4");
}

// ---------------------------------------------------------------------------
// 0.10: {tieu_de_phan} LUÔN có giá trị — 3 mức ưu tiên
// ---------------------------------------------------------------------------

/// JobOptions + Uploads cho test tiêu đề phần: đặt `output_name` = "Đài" và
/// ghi đè `part_title` bằng JSON; SRT tuỳ chọn cho mức first_cue.
fn title_opts(
    part_title: serde_json::Value,
    subtitle: Option<&std::path::Path>,
) -> (JobOptions, Uploads) {
    let mut v: serde_json::Value =
        serde_json::from_str(r#"{"presets":[{"id":"tiktok"}],"output_name":"Đài"}"#).unwrap();
    v["part_title"] = part_title;
    let options: JobOptions = serde_json::from_value(v).unwrap();
    let uploads = Uploads {
        subtitle: subtitle.map(std::path::Path::to_path_buf),
        ..Default::default()
    };
    (options, uploads)
}

/// Phần render với khoảng thời gian thật (mức first_cue dò cue theo mốc này).
fn part_range(index: usize, total: usize, start: f64, end: f64) -> crate::jobs::ChildPart {
    crate::jobs::ChildPart { index, total, start, end }
}

#[test]
fn tieu_de_phan_muc1_tieu_de_rieng_cua_phan() {
    // Mức 1: có tiêu đề riêng (per_part) → dùng ngay, không cần phụ đề.
    let (options, uploads) = title_opts(
        serde_json::json!({"per_part":[{"index":2,"title":"Bản tin sáng"}]}),
        None,
    );
    assert_eq!(part_title_full(&options, &uploads, &part(2, 3)), "Bản tin sáng");
    // Phần KHÔNG có tiêu đề riêng → rơi xuống mức 3 (mẫu đã thay biến).
    assert_eq!(part_title_full(&options, &uploads, &part(1, 3)), "Đài — Phần 1/3");
}

#[test]
fn tieu_de_phan_muc2_first_cue_tu_phu_de() {
    // SRT: câu trong [10s, 20s) là của phần 2; câu ngoài không tính.
    let dir = std::env::temp_dir().join(format!("rvs_tieu_de_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let srt = dir.join("t.srt");
    std::fs::write(
        &srt,
        "1\n00:00:11,000 --> 00:00:12,000\nXin chào quý vị\n\n2\n00:00:25,000 --> 00:00:26,000\nThời tiết\n",
    )
    .unwrap();
    let (options, uploads) = title_opts(serde_json::json!({"auto_titles":"first_cue"}), Some(&srt));
    assert_eq!(
        part_title_full(&options, &uploads, &part_range(2, 3, 10.0, 20.0)),
        "Xin chào quý vị"
    );
    // Phần 1 (0–10s) không có cue nào → rơi xuống mức 3 (mẫu).
    assert_eq!(part_title_full(&options, &uploads, &part_range(1, 3, 0.0, 10.0)), "Đài — Phần 1/3");
    // Mức 1 THẮNG mức 2: có tiêu đề riêng thì không lấy câu phụ đề.
    let (o2, u2) = title_opts(
        serde_json::json!({"auto_titles":"first_cue","per_part":[{"index":2,"title":"Bản tin sáng"}]}),
        Some(&srt),
    );
    assert_eq!(part_title_full(&o2, &u2, &part_range(2, 3, 10.0, 20.0)), "Bản tin sáng");
    std::fs::remove_file(&srt).ok();
}

#[test]
fn tieu_de_phan_muc3_mau_the_da_thay_bien() {
    // Không tiêu đề riêng, không phụ đề → mức 3: text_template đã thay biến.
    let (options, uploads) = title_opts(serde_json::json!({}), None);
    assert_eq!(part_title_full(&options, &uploads, &part(2, 3)), "Đài — Phần 2/3");
    // Mẫu tuỳ chỉnh được thay đủ biến.
    let (o, u) = title_opts(serde_json::json!({"text_template":"{ten} · P{phan}/{tong_phan}"}), None);
    assert_eq!(part_title_full(&o, &u, &part(2, 3)), "Đài · P2/3");
    // Mẫu thay xong ra rỗng (chỉ toàn {tieu_de_phan}) → mẫu mặc định
    // để {tieu_de_phan} không bao giờ rỗng.
    let (o, u) = title_opts(serde_json::json!({"text_template":"{tieu_de_phan}"}), None);
    assert_eq!(part_title_full(&o, &u, &part(1, 3)), "Đài — Phần 1/3");
    // Không đặt output_name → dùng tên kênh; kênh cũng rỗng → "Radio".
    let mut v: serde_json::Value = serde_json::from_str(r#"{"presets":[{"id":"tiktok"}]}"#).unwrap();
    let o: JobOptions = serde_json::from_value(v.clone()).unwrap();
    let u = Uploads::default();
    assert_eq!(part_title_full(&o, &u, &part(1, 3)), "Radio — Phần 1/3");
    v["output_name"] = serde_json::json!("Kênh 99");
    let o: JobOptions = serde_json::from_value(v).unwrap();
    assert_eq!(part_title_full(&o, &u, &part(1, 3)), "Kênh 99 — Phần 1/3");
}

#[test]
fn danh_sach_phan_moi_dong_co_tieu_de() {
    // {danh_sach_phan}: MỖI dòng "Phần n/N — <tiêu đề>" — phần có tiêu đề
    // riêng dùng mức 1, phần còn lại dùng mức 3 (mẫu); không còn dòng trơ.
    let (options, uploads) = title_opts(
        serde_json::json!({"per_part":[{"index":2,"title":"Bản tin sáng"}]}),
        None,
    );
    let s = danh_sach_phan(&options, &uploads, &[part(1, 3), part(2, 3), part(3, 3)]);
    assert_eq!(
        s,
        "Phần 1/3 — Đài — Phần 1/3\nPhần 2/3 — Bản tin sáng\nPhần 3/3 — Đài — Phần 3/3"
    );
    // Đệm số khi ≥ 10 phần vẫn theo đúng quy tắc.
    let s2 = danh_sach_phan(&options, &uploads, &[part(1, 12), part(2, 12)]);
    assert_eq!(s2, "Phần 01/12 — Đài — Phần 01/12\nPhần 02/12 — Bản tin sáng");
}
