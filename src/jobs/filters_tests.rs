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
