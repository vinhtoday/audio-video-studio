//! Test chọn font (upload / hệ thống) và đổi màu hex (nguyên văn từ
//! module `tests` của `textover.rs`).


use super::*;

use std::collections::HashMap;

// ==== màu ==============================================================

#[test]
fn hex_color_parsing() {
    assert_eq!(parse_hex_color("#FF8040"), Some((0xFF, 0x80, 0x40)));
    assert_eq!(parse_hex_color("ff8040"), None);
    assert_eq!(parse_hex_color("#FF80"), None);
    assert_eq!(parse_hex_color("#GG8040"), None);
}

#[test]
fn drawtext_color_hex_named_alpha() {
    assert_eq!(drawtext_color("#FFFFFF", 1.0), "0xFFFFFF");
    assert_eq!(drawtext_color("white", 1.0), "0xFFFFFF", "giá trị không phải hex rơi về trắng — không chui vào filtergraph");
    assert_eq!(drawtext_color("#FF8040", 0.7), "0xFF8040@0.700");
}

#[test]
fn ass_color_bgr_order() {
    assert_eq!(ass_color("#FF8040"), "&H004080FF&");
    assert_eq!(ass_color("#FFFFFF"), "&H00FFFFFF&");
    assert_eq!(ass_color("not-a-color"), "&H00FFFFFF&");
}

// ==== font =============================================================

#[test]
fn font_upload_dung_dung_duong_dan_font_khong_phai_file_chu() {
    // HỒI QUY bản 0.3: fontfile trỏ vào file CHỮ thay vì file font.
    let Some(src) = find_font("DejaVuSansMono.ttf") else { return };
    let dir = std::env::temp_dir().join(format!("rvm_font_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let font_path = dir.join("font_xyz.ttf");
    std::fs::copy(&src, &font_path).unwrap();

    let mut uploads = HashMap::new();
    uploads.insert("font_xyz".to_string(), font_path.clone());
    let rf = FontChoice::Upload { id: "font_xyz".into() }.resolve(&uploads);
    assert_eq!(rf.file.as_deref(), Some(font_path.as_path()));
    assert_eq!(rf.family.as_deref(), Some("DejaVu Sans Mono"));
    assert_eq!(rf.fonts_dir.as_deref(), Some(dir.as_path()));
    // DejaVu Sans Mono là font MONO: mọi glyph (kể cả hair space) cùng bề
    // rộng 1233/2048 ≈ 0.602em — đọc được metric thật từ file là điều cần kiểm.
    assert!(
        rf.metrics.and_then(|m| m.hair_space).is_some_and(|w| (0.60..0.61).contains(&w)),
        "{:?}",
        rf.metrics
    );
    let opts = rf.drawtext_options();
    assert!(opts.starts_with(":fontfile='"), "{opts}");
    assert!(opts.contains("font_xyz.ttf"), "{opts}");
    assert!(!opts.contains("overlay_text.txt"), "{opts}");
    assert_eq!(rf.ass_fontname(), "DejaVu Sans Mono");

    // Filter thật với font upload phải chứa đường dẫn FONT, không phải file chữ.
    let t = TextOverlayOptions { enabled: true, content: "X".into(), font: FontChoice::Upload { id: "font_xyz".into() }, ..Default::default() };
    let frame = FrameCtx::new(1080, 1920, None);
    let items = text_items(&t, &rf, &frame);
    let f = build_text_filter(&items[0], &t, &clean_path(), &rf, &frame, &TextLayout::default()).unwrap();
    assert!(f.contains(&format!("fontfile='{}'", escape_filter_path(&font_path))), "{f}");
    assert!(f.contains("textfile='/job/text_a1b2.txt'"), "{f}");

    // Id không có trong danh sách upload → rơi về font mặc định (không panic).
    assert_eq!(
        FontChoice::Upload { id: "nope".into() }.resolve(&uploads).drawtext_options(),
        ResolvedFont::default_font().drawtext_options()
    );

    // Family hệ thống → tìm file thật để đọc metric, tên family cho ASS.
    let sys = FontChoice::System { family: "DejaVu Sans".into() }.resolve(&HashMap::new());
    assert_eq!(sys.family.as_deref(), Some("DejaVu Sans"));
    assert!(sys.file.as_deref().is_some_and(|p| p.is_file()), "{sys:?}");
    // DejaVu Sans: hair space = 204/2048 = 0.0996em (so trong dung sai).
    assert!(sys.metrics.and_then(|m| m.hair_space).is_some_and(|w| (w - 0.1).abs() < 0.002), "{:?}", sys.metrics);
    assert!(sys.drawtext_options().starts_with(":fontfile='"), "{}", sys.drawtext_options());
    // Tên family chứa nháy đơn bị lọc.
    let dirty = FontChoice::System { family: "Fo'nt X".into() }.resolve(&HashMap::new());
    assert_eq!(dirty.family.as_deref(), Some("Font X"));
    assert_eq!(dirty.drawtext_options(), ":font='Font X'");
    // Family rỗng → font mặc định.
    assert_eq!(
        FontChoice::System { family: "   ".into() }.resolve(&HashMap::new()).drawtext_options(),
        ResolvedFont::default_font().drawtext_options()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn resolved_font_mac_dinh_khong_co_file_thi_dung_family() {
    let f = ResolvedFont { family: Some("Arial".into()), ..Default::default() };
    assert_eq!(f.drawtext_options(), ":font='Arial'");
    assert_eq!(f.ass_fontname(), "Arial");
    assert_eq!(ResolvedFont::default().drawtext_options(), "");
    assert_eq!(ResolvedFont::default().ass_fontname(), "Arial");
}
