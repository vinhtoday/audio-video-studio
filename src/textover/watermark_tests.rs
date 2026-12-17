//! Test watermark chữ + logo (nguyên văn từ module `tests` của
//! `textover.rs`).


use super::*;

// ==== watermark text ===================================================

fn wm_text(name: &str) -> WatermarkOptions {
    WatermarkOptions { enabled: true, kind: WmKind::Text, channel_name: name.into(), ..Default::default() }
}

#[test]
fn wm_text_bottom_right_avoids_safe_zone() {
    let f = build_watermark_text_filter(&wm_text("@kenh.radio"), &clean_path(), &test_font(), &frame_tiktok(), Reserves::default(), 0.0)
        .unwrap();
    // Lề = 24 (margin) + 180 (safe phải) = 204; dưới = 24 + 440 = 464.
    assert!(f.contains("x='w-text_w-204'"), "{f}");
    assert!(f.contains("y='h-text_h-464'"), "{f}");
    assert!(f.contains("fontcolor=0xFFFFFF@0.700"), "{f}");
    assert!(f.contains("borderw=2"), "{f}");
    assert!(f.contains(":expansion=none"), "{f}");
    assert!(f.starts_with("drawtext=textfile='/job/text_a1b2.txt'"), "{f}");
}

#[test]
fn wm_text_no_safe_zone_margin_only() {
    let f = build_watermark_text_filter(&wm_text("@kenh"), &clean_path(), &test_font(), &frame_720p(), Reserves::default(), 0.0).unwrap();
    assert!(f.contains("x='w-text_w-16'"), "{f}");
    assert!(f.contains("y='h-text_h-16'"), "{f}");
}

#[test]
fn wm_text_ne_vung_bi_chiếm() {
    // Visualizer ở đáy (386px) → watermark chữ nâng lên trên visualizer.
    let f = build_watermark_text_filter(
        &wm_text("@kenh"),
        &clean_path(),
        &test_font(),
        &frame_tiktok(),
        Reserves { top: 0.0, bottom: 386.0 },
        0.0,
    )
    .unwrap();
    assert!(f.contains("y='h-text_h-850'"), "{f}");
}

#[test]
fn wm_text_all_positions() {
    let mut w = wm_text("K");
    for (pos, x, y) in [
        (WmPosition::TopLeft, "x='16'", "y='16'"),
        (WmPosition::TopRight, "x='w-text_w-16'", "y='16'"),
        (WmPosition::BottomLeft, "x='16'", "y='h-text_h-16'"),
        (WmPosition::BottomRight, "x='w-text_w-16'", "y='h-text_h-16'"),
        (WmPosition::Center, "x='(w-text_w)/2'", "y='(h-text_h)/2'"),
    ] {
        w.position = pos;
        let f = build_watermark_text_filter(&w, &clean_path(), &test_font(), &frame_720p(), Reserves::default(), 0.0).unwrap();
        assert!(f.contains(&format!("{x}:")), "{pos:?} thiếu {x}: {f}");
        assert!(f.contains(y), "{pos:?} thiếu {y}: {f}");
    }
}

#[test]
fn wm_text_moving_cycles_4_corners() {
    let mut w = wm_text("Di");
    w.moving = true;
    w.move_every_sec = 3;
    let f = build_watermark_text_filter(&w, &clean_path(), &test_font(), &frame_720p(), Reserves::default(), 0.0).unwrap();
    assert!(f.contains("mod(t/3,4)"), "{f}");
    // Cả x và y đều có chuỗi if lồng.
    assert_eq!(f.matches("mod(t/3,4)").count(), 6, "x+y mỗi cái 3 lần: {f}");
    // Không còn toạ độ tĩnh của 1 góc cố định.
    assert!(!f.contains("x='w-text_w-16'"), "{f}");
}

#[test]
fn wm_text_hidden_when_empty_or_logo_kind() {
    let mut w = wm_text("   ");
    assert!(build_watermark_text_filter(&w, &clean_path(), &test_font(), &frame_720p(), Reserves::default(), 0.0).is_none());
    w.channel_name = "X".into();
    w.kind = WmKind::Logo;
    assert!(build_watermark_text_filter(&w, &clean_path(), &test_font(), &frame_720p(), Reserves::default(), 0.0).is_none());
    assert!(!w.active_text());
    assert!(w.active_logo());
}

#[test]
fn wm_text_shadow_and_full_opacity() {
    let mut w = wm_text("S");
    w.shadow = true;
    w.opacity_pct = 100;
    let f = build_watermark_text_filter(&w, &clean_path(), &test_font(), &frame_720p(), Reserves::default(), 0.0).unwrap();
    assert!(f.contains("shadowcolor=black@0.6"), "{f}");
    assert!(f.contains("shadowx=1"), "{f}");
    // 100% → không có @ sau màu chính.
    assert!(f.contains("fontcolor=0xFFFFFF:"), "{f}");
}

// ==== watermark logo ===================================================

#[test]
fn wm_logo_static() {
    let w = WatermarkOptions {
        enabled: true,
        kind: WmKind::Logo,
        logo_scale_pct: 20,
        opacity_pct: 50,
        margin_px: 24,
        position: WmPosition::BottomRight,
        ..Default::default()
    };
    let l = build_watermark_logo(&w, &frame_tiktok(), 2, Reserves::default(), 0.0);
    assert_eq!(l.prep, "[2:v]scale=216:-2,format=rgba,colorchannelmixer=aa=0.500[wm]"); // 20% * 1080
    assert_eq!(l.x, "main_w-overlay_w-204"); // 24+180
    assert_eq!(l.y, "main_h-overlay_h-464"); // 24+440
}

#[test]
fn wm_logo_moving_min_scale_va_ne_vung_chiếm() {
    let w = WatermarkOptions {
        enabled: true,
        kind: WmKind::Logo,
        moving: true,
        move_every_sec: 7,
        logo_scale_pct: 1, // quá nhỏ → kẹp 16px
        ..Default::default()
    };
    let l = build_watermark_logo(&w, &frame_720p(), 2, Reserves::default(), 0.0);
    assert!(l.prep.contains("scale=16:-2"), "{}", l.prep);
    assert!(l.x.contains("mod(t/7,4)") && l.y.contains("mod(t/7,4)"), "{} {}", l.x, l.y);
    assert!(!l.x.contains("text_w"), "{}", l.x);

    let still = WatermarkOptions { enabled: true, kind: WmKind::Logo, ..Default::default() };
    let l = build_watermark_logo(&still, &frame_tiktok(), 2, Reserves { top: 0.0, bottom: 386.0 }, 0.0);
    assert_eq!(l.y, "main_h-overlay_h-850");
}

// M2: chia phần nối tiếp nền → watermark di chuyển theo đồng hồ TOÀN BỘ
// audio (t + s_k): phần 2 bắt đầu đúng nhịp góc như bản không chia tại s_2.
#[test]
fn wm_moving_dich_dong_ho_theo_offset_cua_phan() {
    let mut w = wm_text("Di");
    w.moving = true;
    w.move_every_sec = 3;
    // Phần 2 bắt đầu tại s_2 = 10s: đồng hồ = t + 10.
    let f = build_watermark_text_filter(&w, &clean_path(), &test_font(), &frame_720p(), Reserves::default(), 10.0).unwrap();
    assert!(f.contains("mod((t+10)/3,4)"), "{f}");
    assert_eq!(f.matches("mod((t+10)/3,4)").count(), 6, "x+y mỗi cái 3 lần: {f}");
    // offset = 0 → biểu thức giữ nguyên hệt cũ (golden phần 1 không đổi).
    let g = build_watermark_text_filter(&w, &clean_path(), &test_font(), &frame_720p(), Reserves::default(), 0.0).unwrap();
    assert!(g.contains("mod(t/3,4)") && !g.contains("(t+"), "{g}");
    // Số lẻ in gọn (8.5s), số nguyên không có phần thập phân.
    let h = build_watermark_text_filter(&w, &clean_path(), &test_font(), &frame_720p(), Reserves::default(), 8.5).unwrap();
    assert!(h.contains("mod((t+8.500)/3,4)"), "{h}");
    // Logo di chuyển cũng theo cùng đồng hồ.
    let mut l = wm_text("Di");
    l.moving = true;
    l.move_every_sec = 7;
    let logo = build_watermark_logo(&l, &frame_720p(), 2, Reserves::default(), 10.0);
    assert!(logo.x.contains("mod((t+10)/7,4)") && logo.y.contains("mod((t+10)/7,4)"), "{} {}", logo.x, logo.y);
}
