//! Test chữ overlay: filter drawtext theo vị trí/khung thời gian/hộp
//! nền/bóng/lớp nhấn, hiệu ứng vào/ra, kịch bản nhiều cảnh
//! (nguyên văn từ module `tests` của `textover.rs`).


use super::*;

// ==== chữ overlay ======================================================

#[test]
fn text_filter_uses_textfile_and_expansion_none() {
    let f = build(&text_opts("Radio: 100% don't stop"), &frame_720p(), &TextLayout::default());
    assert!(f.starts_with("drawtext=textfile='/job/text_a1b2.txt'"), "{f}");
    assert!(f.contains(":expansion=none"), "{f}");
    // Nội dung KHÔNG xuất hiện trong filter (nằm trong file).
    assert!(!f.contains("100%"), "{f}");
    // Mặc định: bottom, lề 4% chiều cao, viền đen 3px * 0.667 = 2.
    assert!(f.contains("y='h-text_h-29'"), "{f}");
    assert!(f.contains("borderw=2"), "{f}");
    assert!(f.contains("bordercolor=0x000000"), "{f}");
    assert!(f.contains("x='(w-text_w)/2'"), "{f}");
    assert_eq!(f.matches("drawtext=").count(), 1, "{f}");
}

#[test]
fn text_filter_positions() {
    let mut t = text_opts("X");
    t.position = TextPosition::Top;
    let f = build(&t, &frame_720p(), &TextLayout::default());
    assert!(f.contains("y='29'"), "{f}"); // 720*0.04=28.8→29

    t.position = TextPosition::Middle;
    let f = build(&t, &frame_720p(), &TextLayout::default());
    assert!(f.contains("y='(h-text_h)/2'"), "{f}");
}

#[test]
fn text_filter_ne_safe_zone_cua_nen_tang() {
    let mut t = text_opts("X");
    // TikTok: vùng an toàn dưới 440px → chữ nằm trên vùng đó.
    let f = build(&t, &frame_tiktok(), &TextLayout::default());
    assert!(f.contains("y='h-text_h-440'"), "{f}");

    t.position = TextPosition::Top;
    let f = build(&t, &frame_tiktok(), &TextLayout::default());
    assert!(f.contains("y='140'"), "{f}");

    // Tắt né safe-zone → lề 4% như cũ (1920*0.04 = 76.8 → 77).
    let mut frame = frame_tiktok();
    frame.respect_safe_zone = false;
    t.position = TextPosition::Bottom;
    let f = build(&t, &frame, &TextLayout::default());
    assert!(f.contains("y='h-text_h-77'"), "{f}");
}

#[test]
fn text_filter_ne_vung_bi_chiếm() {
    let t = text_opts("X");
    let layout = TextLayout { reserve: Reserves { bottom: 500.0, top: 0.0 }, ..Default::default() };
    let f = build(&t, &frame_tiktok(), &layout);
    assert!(f.contains("y='h-text_h-500'"), "{f}");
    // Vùng bị chiếm nhỏ hơn safe-zone → safe-zone vẫn thắng.
    let layout = TextLayout { reserve: Reserves { bottom: 300.0, top: 0.0 }, ..Default::default() };
    let f = build(&t, &frame_tiktok(), &layout);
    assert!(f.contains("y='h-text_h-440'"), "{f}");
}

#[test]
fn text_filter_time_window() {
    let mut t = text_opts("X");
    t.start_sec = Some(2.0);
    t.end_sec = Some(8.5);
    let f = build(&t, &frame_720p(), &TextLayout::default());
    assert!(f.contains("enable='between(t,2.000,8.500)'"), "{f}");

    t.end_sec = None;
    let f = build(&t, &frame_720p(), &TextLayout::default());
    assert!(f.contains("enable='gte(t,2.000)'"), "{f}");

    t.start_sec = None;
    t.end_sec = Some(5.0);
    let f = build(&t, &frame_720p(), &TextLayout::default());
    assert!(f.contains("enable='lte(t,5.000)'"), "{f}");

    // Phần video thứ 2 (dời 30s): thời gian tính theo timeline audio gốc.
    t.start_sec = Some(2.0);
    t.end_sec = Some(8.5);
    let layout = TextLayout { offset: 30.0, ..Default::default() };
    let f = build(&t, &frame_720p(), &layout);
    assert!(f.contains("enable='between((t+30.000),2.000,8.500)'"), "{f}");
}

#[test]
fn text_filter_size_scales() {
    // 720p: 42*0.667=28; TikTok: 42.
    let f = build(&text_opts("X"), &frame_720p(), &TextLayout::default());
    assert!(f.contains("fontsize=28"), "{f}");
    let f = build(&text_opts("X"), &frame_tiktok(), &TextLayout::default());
    assert!(f.contains("fontsize=42"), "{f}");
}

// ==== style nâng cao (bản 0.3) =========================================

#[test]
fn text_filter_box_nen() {
    let mut t = text_opts("X");
    t.box_color = Some("#111827".into());
    t.box_opacity = 80;
    t.box_padding = 16;
    let f = build(&t, &frame_tiktok(), &TextLayout::default());
    assert!(f.contains("box=1"), "{f}");
    assert!(f.contains("boxcolor=0x111827@0.800"), "{f}");
    assert!(f.contains("boxborderw=16"), "{f}");
}

#[test]
fn text_filter_box_rong_khong_box() {
    let mut t = text_opts("X");
    t.box_color = Some(String::new());
    let f = build(&t, &frame_720p(), &TextLayout::default());
    assert!(!f.contains("box=1"), "{f}");
}

#[test]
fn text_filter_box_padding_scales() {
    let mut t = text_opts("X");
    t.box_color = Some("#000000".into());
    t.box_padding = 30;
    let f = build(&t, &frame_720p(), &TextLayout::default());
    assert!(f.contains("boxborderw=20"), "{f}"); // 720p: 30*0.667=20
}

#[test]
fn text_filter_shadow() {
    let mut t = text_opts("X");
    t.shadow_offset = Some(3.0);
    t.shadow_color = "#000000".into();
    let f = build(&t, &frame_tiktok(), &TextLayout::default());
    assert!(f.contains("shadowcolor=0x000000@0.600"), "{f}");
    assert!(f.contains("shadowx=3"), "{f}");
    assert!(f.contains("shadowy=3"), "{f}");
    let f2 = build(&text_opts("X"), &frame_tiktok(), &TextLayout::default());
    assert!(!f2.contains("shadowx="), "{f2}");
}

#[test]
fn text_filter_accent_layer_ve_truoc() {
    let mut t = text_opts("X");
    t.accent_layer = Some(AccentLayer { color: "#EF4444".into(), dx: 3.0, dy: 3.0 });
    let f = build(&t, &frame_tiktok(), &TextLayout::default());
    assert_eq!(f.matches("drawtext=").count(), 2, "{f}");
    let split = f.find(",drawtext=").unwrap();
    let first = &f[..split];
    assert!(first.contains("fontcolor=0xEF4444"), "{f}");
    assert!(first.contains("x='(w-text_w)/2+3'"), "{f}");
    // dy = +3 → accent thấp hơn chữ chính 3px (margins 440 → 437).
    assert!(first.contains("y='h-text_h-440-3'"), "{f}");
    let second = &f[split..];
    assert!(second.contains("fontcolor=0xFFFFFF"), "{f}");
    assert!(second.contains("y='h-text_h-440'"), "{f}");
}

#[test]
fn text_filter_inactive_cases() {
    let mut t = text_opts("X");
    t.enabled = false;
    assert!(text_items(&t, &test_font(), &frame_720p()).is_empty());
    assert!(text_items(&text_opts("   "), &test_font(), &frame_720p()).is_empty());
    assert!(!t.active());
    assert!(!text_opts("   ").active());
}

// ==== hiệu ứng vào/ra ==================================================

fn alpha_of(f: &str) -> &str {
    let at = f.find(":alpha='").expect("phải có alpha");
    let rest = &f[at + 8..];
    &rest[..rest.find('\'').unwrap()]
}

#[test]
fn animation_mac_dinh_la_fade() {
    let f = build(&text_opts("X"), &frame_720p(), &TextLayout::default());
    assert_eq!(alpha_of(&f), "clip((t-0.000)/0.600,0,1)");
    // Biết thời lượng phần → mờ dần ra ở cuối.
    let layout = TextLayout { duration: Some(120.0), ..Default::default() };
    let f = build(&text_opts("X"), &frame_720p(), &layout);
    assert_eq!(alpha_of(&f), "min(clip((t-0.000)/0.600,0,1),clip((120.000-t)/0.600,0,1))");
}

#[test]
fn animation_off_khong_co_alpha() {
    let mut t = text_opts("X");
    t.animation = TextAnimation::Off;
    let layout = TextLayout { duration: Some(120.0), ..Default::default() };
    let f = build(&t, &frame_720p(), &layout);
    assert!(!f.contains("alpha="), "{f}");
}

#[test]
fn animation_slide_va_pop_dich_y() {
    let mut t = text_opts("X");
    t.animation = TextAnimation::Slide;
    let f = build(&t, &frame_tiktok(), &TextLayout::default());
    // Trượt từ DƯỚI lên: 1.5 × cỡ chữ 42 = 63px.
    assert!(f.contains("y='h-text_h-440+63*(1-clip((t-0.000)/0.600,0,1))'"), "{f}");

    t.position = TextPosition::Top;
    let f = build(&t, &frame_tiktok(), &TextLayout::default());
    // Trên khung: trượt từ TRÊN xuống.
    assert!(f.contains("y='140-63*(1-clip((t-0.000)/0.600,0,1))'"), "{f}");

    t.position = TextPosition::Bottom;
    t.animation = TextAnimation::Pop;
    let f = build(&t, &frame_tiktok(), &TextLayout::default());
    assert!(
        f.contains(
            "y='h-text_h-440+42*(1-(1+2.70158*pow(clip((t-0.000)/0.600,0,1)-1,3)+1.70158*pow(clip((t-0.000)/0.600,0,1)-1,2)))'"
        ),
        "{f}"
    );
}

#[test]
fn animation_duration_kemp_va_canh_ngan() {
    let mut t = text_opts("X");
    t.anim_duration = 5.0;
    let f = build(&t, &frame_720p(), &TextLayout::default());
    assert_eq!(alpha_of(&f), "clip((t-0.000)/3.000,0,1)");

    // Cảnh 0.2s: hiệu ứng ≤ nửa cảnh → 0.1s vào, 0.1s ra.
    let mut t = text_opts("X");
    t.start_sec = Some(2.0);
    t.end_sec = Some(2.2);
    t.anim_duration = 5.0;
    let f = build(&t, &frame_720p(), &TextLayout::default());
    assert_eq!(alpha_of(&f), "min(clip((t-2.000)/0.100,0,1),clip((2.200-t)/0.100,0,1))");
}

// ==== kịch bản nhiều cảnh ==============================================

#[test]
fn scenes_thay_chu_chinh_va_mac_dinh_ket_thuc_khi_cang_ke_bat_dau() {
    let mut t = text_opts("Chữ chính bị bỏ qua");
    t.scenes = vec![
        TextScene { content: "Cảnh B".into(), start_sec: Some(10.0), end_sec: Some(15.0), position: None },
        TextScene { content: "Cảnh A".into(), start_sec: Some(2.0), end_sec: None, position: None },
        TextScene { content: "Cảnh C".into(), start_sec: Some(20.0), end_sec: None, position: None },
    ];
    let font = test_font();
    let items = text_items(&t, &font, &frame_720p());
    assert_eq!(items.len(), 3);
    // Sắp theo thời điểm bắt đầu.
    assert_eq!(items[0].content, "Cảnh A");
    assert_eq!((items[0].start_sec, items[0].end_sec), (Some(2.0), Some(10.0)));
    assert_eq!((items[1].start_sec, items[1].end_sec), (Some(10.0), Some(15.0)));
    // Cảnh cuối: hiện đến hết.
    assert_eq!((items[2].start_sec, items[2].end_sec), (Some(20.0), None));

    let f = build_text_filter(&items[0], &t, &clean_path(), &font, &frame_720p(), &TextLayout::default()).unwrap();
    assert!(f.contains("enable='between(t,2.000,10.000)'"), "{f}");
    // Cảnh cuối không có end_sec nhưng biết thời lượng phần → vẫn mờ dần ra.
    let layout = TextLayout { duration: Some(60.0), ..Default::default() };
    let f = build_text_filter(&items[2], &t, &clean_path(), &font, &frame_720p(), &layout).unwrap();
    assert!(f.contains("enable='gte(t,20.000)'"), "{f}");
    assert_eq!(alpha_of(&f), "min(clip((t-20.000)/0.600,0,1),clip((60.000-t)/0.600,0,1))");
}

#[test]
fn scene_vi_tri_rieng() {
    let mut t = text_opts("");
    t.scenes = vec![TextScene { content: "Trên đầu".into(), start_sec: Some(1.0), end_sec: None, position: Some(TextPosition::Top) }];
    let font = test_font();
    let items = text_items(&t, &font, &frame_tiktok());
    assert_eq!(items[0].position, TextPosition::Top);
    let f = build_text_filter(&items[0], &t, &clean_path(), &font, &frame_tiktok(), &TextLayout::default()).unwrap();
    assert!(f.contains("y='140'"), "{f}");
}

#[test]
fn parse_scene_script_cac_dang_thoi_gian() {
    let script = "Mở đầu không có mốc\n[00:12-00:20] Chào các bạn\n00:25 | Tiết mục thứ nhất\n* 90 | Tiết mục hai\nDòng nối tiếp\n[01:05-01:30] Tiết mục ba";
    let scenes = parse_scene_script(script);
    let brief: Vec<(&str, Option<f64>, Option<f64>)> =
        scenes.iter().map(|s| (s.content.as_str(), s.start_sec, s.end_sec)).collect();
    assert_eq!(
        brief,
        vec![
            ("Mở đầu không có mốc", None, None),
            ("Chào các bạn", Some(12.0), Some(20.0)),
            ("Tiết mục thứ nhất", Some(25.0), None),
            ("Tiết mục hai\nDòng nối tiếp", Some(90.0), None),
            ("Tiết mục ba", Some(65.0), Some(90.0)),
        ]
    );
    // "[abc] …" không parse được mốc → là dòng nối tiếp của cảnh trước… nhưng
    // ở đây nó ĐỨNG CUỐI nên phải nối vào cảnh "Tiết mục ba".
    let _ = brief;
}

#[test]
fn parse_scene_script_dong_la_noi_vao_cang_truoc() {
    let scenes = parse_scene_script("[00:05] Một\n[abc] hai");
    assert_eq!(scenes.len(), 1);
    assert_eq!(scenes[0].content, "Một\n[abc] hai");
}
