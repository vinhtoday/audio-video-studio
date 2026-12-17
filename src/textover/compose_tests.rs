//! Test lắp overlay: thanh tiến độ, compose filter_complex, logo,
//! định dạng số (nguyên văn từ module `tests` của `textover.rs`).


use super::*;

// ==== thanh tiến độ ====================================================

#[test]
fn progress_spec_hinh_hoc() {
    let p = ProgressSpec::new(&frame_tiktok(), 120.0, "#39FF14");
    assert_eq!(
        p,
        ProgressSpec {
            width: 1080,
            fps: 30,
            duration: 120.0,
            offset: 0.0,
            color: "0x39FF14".into(),
            track_y: 1468, // 1920 - 440 (safe) - 12
            track_h: 12,
            bar_y: 1470,
            bar_h: 8,
        }
    );
    // 720p: mọi thứ co theo hệ số khung, dính sát đáy (không có safe-zone).
    // Màu không phải hex → trắng (bảo mật filtergraph: giá trị lạ không bao
    // giờ chui vào filter; API đã chặn từ validate_colors, đây là lớp trong).
    let p = ProgressSpec::new(&frame_720p(), 0.0, "red");
    assert_eq!((p.track_y, p.track_h, p.bar_y, p.bar_h), (712, 8, 713, 5));
    assert_eq!((p.duration, p.color), (0.1, "0xFFFFFF".into()));
}

/// C3: thanh tiến độ của bản xem thử đoạn giữa bài bắt đầu đúng mốc.
#[test]
fn progress_spec_offset_ban_xem_thu() {
    let frame = frame_tiktok();
    let p = ProgressSpec::new(&frame, 120.0, "#39FF14");
    assert_eq!(p.offset, 0.0);
    let spec = OverlaySpec { progress: Some(p), ..Default::default() };
    assert!(compose_filter_complex(&spec).contains("overlay=x='-1080+1080*t/120':y=1470"), "{}", compose_filter_complex(&spec));
    let mut p2 = ProgressSpec::new(&frame, 120.0, "#39FF14");
    p2.offset = 45.0;
    let spec = OverlaySpec { progress: Some(p2), ..Default::default() };
    let g = compose_filter_complex(&spec);
    assert!(g.contains("overlay=x='-1080+1080*(t+45)/120':y=1470"), "{g}");
    assert!(g.ends_with("[vout]"), "{g}");
}

// ==== compose ==========================================================

#[test]
fn compose_chain_only() {
    let empty = OverlaySpec::default();
    assert_eq!(compose_filter_complex(&empty), "[0:v][vout]");
    assert!(!empty.has_video_filters());

    let chain_only = OverlaySpec { chain: vec!["f1".into(), "f2".into()], ..Default::default() };
    assert_eq!(compose_filter_complex(&chain_only), "[0:v]f1,f2[vout]");

    let pre = OverlaySpec { chain: vec!["f1".into()], pre_scale: Some("pre".into()), ..Default::default() };
    assert_eq!(compose_filter_complex(&pre), "[0:v]pre,f1[vout]");
}

#[test]
fn compose_viz_only_va_viz_cuoi_khong_co_dau_cham_phay() {
    let viz = OverlaySpec {
        viz_graph: Some("[1:a]w[viz]".into()),
        viz_overlay: Some("overlay=x=0:y='9':eof_action=repeat".into()),
        ..Default::default()
    };
    assert!(viz.has_video_filters());
    assert_eq!(
        compose_filter_complex(&viz),
        "[0:v]null[v0];[1:a]w[viz];[v0][viz]overlay=x=0:y='9':eof_action=repeat[vout]"
    );
    let both = OverlaySpec { chain: vec!["f1".into()], ..viz };
    assert_eq!(compose_filter_complex(&both), "[0:v]f1[v0];[1:a]w[viz];[v0][viz]overlay=x=0:y='9':eof_action=repeat[vout]");
}

#[test]
fn compose_logo_khong_con_dung_nhan_base_tu_dong() {
    let with_logo = OverlaySpec {
        chain: vec!["f1".into()],
        logo_prep: Some("[2:v]n[wm]".into()),
        logo_xy: Some(("a".into(), "b".into())),
        ..Default::default()
    };
    assert!(with_logo.needs_logo_input());
    assert_eq!(compose_filter_complex(&with_logo), "[0:v]f1[v0];[2:v]n[wm];[v0][wm]overlay=x='a':y='b'[vout]");

    let logo_only = OverlaySpec { chain: vec![], ..with_logo.clone() };
    assert_eq!(compose_filter_complex(&logo_only), "[0:v]null[v0];[2:v]n[wm];[v0][wm]overlay=x='a':y='b'[vout]");

    let pre_logo = OverlaySpec { pre_scale: Some("pre".into()), ..with_logo };
    // `with_logo` còn mang chain "f1" → pre và chain nối bằng dấu phẩy.
    assert_eq!(compose_filter_complex(&pre_logo), "[0:v]pre,f1[v0];[2:v]n[wm];[v0][wm]overlay=x='a':y='b'[vout]");
    assert!(!OverlaySpec::default().needs_logo_input());
}

#[test]
fn compose_day_du_viz_tien_do_logo() {
    let spec = OverlaySpec {
        chain: vec!["f1".into()],
        viz_graph: Some("[1:a]w[viz]".into()),
        viz_overlay: Some("overlay=x=0:y='9':eof_action=repeat".into()),
        progress: Some(ProgressSpec::new(&frame_tiktok(), 120.0, "#39FF14")),
        logo_prep: Some("[2:v]n[wm]".into()),
        logo_xy: Some(("a".into(), "b".into())),
        pre_scale: None,
        part_card: None,
    };
    assert_eq!(
        compose_filter_complex(&spec),
        "[0:v]f1[v0];[1:a]w[viz];[v0][viz]overlay=x=0:y='9':eof_action=repeat[v1];\
             [v1]drawbox=x=0:y=1468:w=iw:h=12:color=black@0.35:t=fill[v1d];\
             color=c=0x39FF14:s=1080x8:r=30[pbar];\
             [v1d][pbar]overlay=x='-1080+1080*t/120':y=1470:shortest=0[v2];\
             [2:v]n[wm];[v2][wm]overlay=x='a':y='b'[vout]"
    );
}

#[test]
fn fmt_num_gon() {
    assert_eq!(fmt_num(120.0), "120");
    assert_eq!(fmt_num(7.5), "7.500");
    assert_eq!(fmt_num(61.25), "61.250");
}
