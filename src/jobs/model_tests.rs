//! Test dữ liệu job: kiểm tra trộn + làm tròn bước âm lượng, tuần tự hoá JobOptions,
//! giá trị mặc định của bản B4.


use super::*;

#[test]
fn mix_options_validate_va_can_buoc_tron() {
    let m = MixOptions::default();
    assert!(m.validate().is_ok());
    // Mặc định: nhạc nền 15% (có file thì trộn), loudnorm tắt.
    assert!(m.needed(true), "có file nhạc nền → phải trộn");
    assert!(!m.needed(false), "không file, không loudnorm → bỏ qua bước trộn");
    let mut m2 = m.clone();
    m2.bgm_volume = 0.0;
    assert!(!m2.needed(true), "nhạc nền 0% = im → không trộn");
    m2.loudnorm = true;
    assert!(m2.needed(false), "loudnorm một mình vẫn cần bước trộn");
    let mut bad = m.clone();
    bad.loudnorm_i = -40.0;
    assert!(bad.validate().is_err());
    bad = m.clone();
    bad.duck_ratio = 0.5;
    assert!(bad.validate().is_err());
    bad = m.clone();
    bad.bgm_volume = 150.0;
    assert!(bad.validate().is_err());
    bad = m.clone();
    bad.duck_threshold_db = 5.0;
    assert!(bad.validate().is_err());
    // Đặc tả: ducking chỉ xuất hiện khi có nhạc nền + bật; loudnorm có measured của lượt 2.
    let spec = m.mix_spec(true, 80.0, 20.0, None);
    assert_eq!(spec.radio_volume_pct, 80.0);
    assert_eq!(spec.bgm_volume_pct, Some(15.0));
    assert!(spec.ducking.is_none());
    assert!(spec.loudnorm.is_none());
    assert!(spec.needed());
    let mut m3 = m.clone();
    m3.ducking = true;
    m3.loudnorm = true;
    m3.loudnorm_i = -16.0;
    let spec = m3.mix_spec(false, 100.0, 20.0, None);
    assert!(spec.ducking.is_none(), "không nhạc nền → không ducking");
    assert!(spec.bgm_volume_pct.is_none());
    let ln = spec.loudnorm.expect("loudnorm bật");
    assert_eq!(ln.target_i, -16.0);
    assert!(ln.measured.is_none());
    let spec = m3.mix_spec(true, 100.0, 20.0, None);
    let d = spec.ducking.expect("có nhạc nền + bật ducking");
    assert_eq!((d.threshold_db, d.ratio, d.attack_ms, d.release_ms), (-26.0, 6.0, 20.0, 400.0));
}

#[test]
fn job_options_serialise_dung_dang_cho_template() {
    // Dạng flat (UI cũ) → JSON chỉ còn `audio` lồng, không rò alias flat.
    let opts: JobOptions = serde_json::from_str(
        r#"{"presets":[{"id":"tiktok_9x16"}],"volume":120,"fade_out":1.5,"output_name":"Ten","mix":{"bgm_volume":25,"ducking":true}}"#,
    )
    .expect("options hợp lệ");
    assert_eq!(opts.audio().volume, 120.0);
    assert_eq!(opts.mix.bgm_volume, 25.0);
    assert!(opts.mix.ducking);
    let v = serde_json::to_value(&opts).expect("serialize");
    assert!(v.get("volume").is_none(), "alias flat không được ghi ra");
    assert!(v.get("fade_out").is_none());
    assert!(v.get("output_name").is_none(), "tên sản phẩm không thuộc template");
    assert_eq!(v["mix"]["bgm_volume"], 25.0);
    assert_eq!(v["mix"]["duck_threshold_db"], -26.0);
    assert_eq!(v["presets"][0]["id"], "tiktok_9x16");
    let round: JobOptions = serde_json::from_value(v).expect("deserialize lại");
    assert_eq!(round.mix, opts.mix);
}

// ==== B4: options mặc định + độ dài phần =================================

#[test]
fn b4_options_mac_dinh_crossfade_0_5_va_khong_trim() {
    let o: JobOptions = serde_json::from_str(r#"{"presets":[{"id":"tiktok"}]}"#).unwrap();
    assert!((o.loop_crossfade_sec - 0.5).abs() < 1e-9, "mặc định 0.5s");
    assert!(o.audio_trim.is_empty());
}

#[test]
fn b4_options_doc_duoc_trim_va_crossfade_0() {
    let o: JobOptions = serde_json::from_str(
        r#"{"presets":[{"id":"tiktok"}],"loop_crossfade_sec":0,"audio_trim":[{"index":1,"start":5.5,"end":17}]}"#,
    )
    .unwrap();
    assert_eq!(o.loop_crossfade_sec, 0.0, "0 = tắt");
    assert_eq!(o.audio_trim, vec![AudioTrim { index: 1, start: 5.5, end: 17.0 }]);
}
