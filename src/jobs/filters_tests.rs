//! Test tên file output theo preset/tên sản phẩm/mẫu đặt tên.


use super::*;

use crate::naming::OutputNamePlan;

#[test]
fn output_filename_phan_theo_quy_tac_a2() {
    let t = target("tiktok_9x16", Some(180));
    let named = OutputNamePlan::default_plan("Ten", false, "2026-01-01");
    let unnamed = OutputNamePlan::default_plan("", false, "2026-01-01");
    assert_eq!(output_filename(&t, &named, false, Some(1)), "Ten_phan1.mp4");
    assert_eq!(output_filename(&t, &named, true, Some(2)), "Ten_tiktok_9x16_phan2.mp4");
    assert_eq!(output_filename(&t, &named, false, None), "Ten.mp4");
    assert_eq!(output_filename(&t, &unnamed, false, Some(3)), "radio_tiktok_9x16_1080x1920_phan3.mp4");
}

#[test]
fn output_filename_theo_mau_c2() {
    let t = target("tiktok_9x16", Some(180));
    let mp3 = target("audio_only", Some(0));
    let plan = |p: &str| OutputNamePlan::new(Some(p), "Kem chống nắng", true, "2026-12-01").expect("mẫu hợp lệ");
    // Thiếu {preset} + nhiều preset → tự nối preset; thiếu {phan} + chia phần → tự nối _phan<n>.
    let p = plan("{ten}-{ngay}");
    assert_eq!(output_filename(&t, &p, false, None), "Kem-chong-nang-2026-12-01.mp4");
    assert_eq!(output_filename(&t, &p, true, Some(2)), "Kem-chong-nang-2026-12-01_tiktok_9x16_phan2.mp4");
    assert_eq!(output_filename(&mp3, &p, false, None), "Kem-chong-nang-2026-12-01.mp3");
    // Có đủ thẻ → dùng nguyên mẫu.
    let p = plan("{ngay}/{ten}".replace('/', "_").as_str());
    assert_eq!(output_filename(&t, &p, false, None), "2026-12-01_Kem-chong-nang.mp4");
    let p = plan("{phan}_{preset}");
    assert_eq!(output_filename(&t, &p, true, Some(1)), "1_tiktok_9x16.mp4");
    assert_eq!(output_filename(&t, &p, true, None), "tiktok_9x16.mp4");
    // Mẫu không có {ten} mà tên trống vẫn ra tên; mẫu ra rỗng → tên mặc định cũ.
    let p = plan("{ngay}");
    assert_eq!(output_filename(&t, &p, false, None), "2026-12-01.mp4");
    let p = OutputNamePlan::new(Some("{phan}"), "", false, "2026-12-01").expect("mẫu hợp lệ");
    assert_eq!(output_filename(&t, &p, false, None), "radio_tiktok_9x16_1080x1920.mp4");
}
