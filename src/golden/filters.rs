//! Chuỗi filter của các lớp phủ: chữ (drawtext), phụ đề (ASS/libass),
//! watermark chữ/logo, visualizer, thanh tiến độ và graph tổng hợp
//! (`compose_filter_complex`) — hàm thuần của `textover.rs` + `visuals.rs`.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{args, text, value};
use crate::fontinfo::FontMetrics;
use crate::presets::SafeZone;
use crate::textover::{
    ass_color, build_subtitle_filter, build_text_filter, build_watermark_logo, build_watermark_text_filter,
    compose_filter_complex, drawtext_color, escape_filter_path, parse_hex_color, style_text, subtitle_style,
    text_items, wrap_text, AccentLayer, FontChoice, FrameCtx, OverlaySpec, ProgressSpec, Reserves,
    ResolvedFont, SubtitleOptions, TextAnimation, TextItem, TextLayout, TextOverlayOptions, TextPosition,
    WatermarkOptions, WmKind, WmPosition,
};
use crate::visuals::{build_visualizer, cover_fit_filters, gradient_source, viz_reserves, viz_size, VisualOptions};

/// Font giả lập: mọi trường đều cố định, không dò font của máy.
fn font() -> ResolvedFont {
    ResolvedFont {
        file: Some(PathBuf::from("work/fonts/golden.ttf")),
        family: Some("Golden".into()),
        fonts_dir: Some(PathBuf::from("work/fonts")),
        metrics: None,
    }
}

fn frame_9x16() -> FrameCtx {
    FrameCtx::new(
        1080,
        1920,
        Some(SafeZone { top: 140, bottom: 440, left: 40, right: 180 }),
    )
}

fn frame_16x9() -> FrameCtx {
    FrameCtx::new(1920, 1080, None)
}

fn chu(content: &str) -> TextOverlayOptions {
    TextOverlayOptions { enabled: true, content: content.into(), font: FontChoice::Default, ..TextOverlayOptions::default() }
}

/// `Option<String>` → chuỗi để ghi vector.
fn opt_text(name: impl Into<String>, v: Option<String>) -> Value {
    text(name, v.unwrap_or_else(|| "<None>".into()))
}

pub(crate) fn cases() -> Vec<Value> {
    let mut out = Vec::new();
    let (f9, f16, font) = (frame_9x16(), frame_16x9(), font());
    let metrics = FontMetrics { units_per_em: 2048, hair_space: Some(0.1), thin_space: Some(0.2), space: Some(0.25) };

    // 1. Màu + escape đường dẫn.
    for s in ["#ffffff", "#FF8800", "fff", "#a4c", "khong-ro", ""] {
        out.push(value(format!("mau/parse/{s}"), json!(format!("{:?}", parse_hex_color(s)))));
    }
    for (name, c, a) in [("trang", "#ffffff", 1.0), ("vang-mo", "#FFD400", 0.8), ("den-nua", "#000000", 0.5)] {
        out.push(text(format!("mau/drawtext-{name}"), drawtext_color(c, a)));
        out.push(text(format!("mau/ass-{name}"), ass_color(c)));
    }
    for (name, p) in [
        ("thuong", "work/text_00.txt"),
        ("co-nhay-don", "work/đo'ạn/text.txt"),
        ("o-dia-windows", r"C:\Users\z\app\text.txt"),
        ("unix", "/tmp/rvm job/text.txt"),
    ] {
        out.push(text(format!("escape/{name}"), escape_filter_path(Path::new(p))));
    }

    // 2. Định dạng chữ + xuống dòng.
    for (name, content, upper, spacing, font_px, m) in [
        ("thuong", "Xin chào quý vị", false, 0.0, 42.0, None),
        ("hoa", "Xin chào quý vị", true, 0.0, 42.0, None),
        ("gian-chu-khong-metric", "XIN CHÀO", false, 2.0, 42.0, None),
        ("gian-chu-co-metric", "XIN CHÀO", true, 3.5, 64.0, Some(&metrics)),
    ] {
        out.push(text(format!("style-text/{name}"), style_text(content, upper, spacing, font_px, m)));
    }
    for (name, max_w, px) in [("9x16", 860.0, 42.0), ("9x9", 430.0, 42.0), ("chu-to", 860.0, 96.0)] {
        out.push(text(
            format!("wrap-text/{name}"),
            wrap_text("Đoạn chữ khá dài để kiểm tra việc tự xuống dòng của lớp chữ overlay", max_w, px, false),
        ));
    }
    for (name, script) in [
        ("khoang-thoi-gian", "[00:00-00:05] Cảnh một\n[00:05-00:12] Cảnh hai"),
        ("moc-don", "[00:03] Cảnh ba\n[01:30] Cảnh bốn"),
        ("giay", "90 | Cảnh năm\n45.5 | Cảnh sáu"),
        ("khong-moc-dau", "Cảnh từ đầu video"),
        ("gach-danh-sach", "- Cảnh có dấu gạch đầu dòng\n1. Cảnh có số thứ tự"),
    ] {
        out.push(value(format!("scene-script/{name}"), json!(format!("{:?}", crate::textover::parse_scene_script(script)))));
    }

    // 3. Lớp chữ: vị trí × hiệu ứng × lớp nhấn, trên hai khung.
    let layouts = [
        ("ca-bai", TextLayout { offset: 0.0, duration: None, reserve: Reserves::default() }),
        ("phan-giua", TextLayout { offset: 617.42, duration: Some(1850.25), reserve: Reserves { top: 180.0, bottom: 220.0 } }),
    ];
    for (fn_, f) in [("9x16", &f9), ("16x9", &f16)] {
        for (pos, pn) in [(TextPosition::Top, "tren"), (TextPosition::Middle, "giua"), (TextPosition::Bottom, "duoi")] {
            for (anim, an) in [(TextAnimation::Fade, "fade"), (TextAnimation::Off, "off"), (TextAnimation::Slide, "slide"), (TextAnimation::Pop, "pop")] {
                let mut o = chu("Chào buổi sáng");
                o.position = pos;
                o.animation = anim;
                let item = TextItem { content: "Chào buổi sáng".into(), start_sec: None, end_sec: None, position: pos };
                for (ln, layout) in &layouts {
                    let p = format!("work/text_{fn_}_{pn}_{an}.txt");
                    let name = format!("drawtext/{fn_}/{pn}-{an}/{ln}");
                    out.push(opt_text(name, build_text_filter(&item, &o, Path::new(&p), &font, f, layout)));
                }
            }
        }
        {
            let mut o = chu("TIÊU ĐỀ");
            o.accent_layer = Some(AccentLayer { color: "#ffd400".into(), dx: 4.0, dy: 4.0 });
            o.box_color = Some("#000000".into());
            o.box_opacity = 60;
            o.box_padding = 24;
            o.border_w = 4;
            o.shadow_offset = Some(3.0);
            let item = TextItem { content: "TIÊU ĐỀ".into(), start_sec: None, end_sec: None, position: TextPosition::Bottom };
            out.push(opt_text(
                format!("drawtext/{fn_}/day-du"),
                build_text_filter(&item, &o, Path::new("work/text_day_du.txt"), &font, f, &layouts[0].1),
            ));
        }
        {
            let o = chu("Chữ có giờ");
            let item = TextItem { content: "Chữ có giờ".into(), start_sec: Some(30.0), end_sec: Some(60.0), position: TextPosition::Top };
            out.push(opt_text(
                format!("drawtext/{fn_}/theo-gio-phan-giua"),
                build_text_filter(&item, &o, Path::new("work/text_gio.txt"), &font, f, &layouts[1].1),
            ));
            let rong = TextItem { content: "   ".into(), start_sec: None, end_sec: None, position: TextPosition::Top };
            out.push(opt_text(
                format!("drawtext/{fn_}/rong"),
                build_text_filter(&rong, &o, Path::new("work/text_rong.txt"), &font, f, &layouts[0].1),
            ));
        }
    }
    {
        let mut o = chu("x");
        o.uppercase = true;
        o.letter_spacing = 2.0;
        o.scenes = vec![
            crate::textover::TextScene { content: "Cảnh một".into(), start_sec: Some(0.0), end_sec: Some(5.0), position: None },
            crate::textover::TextScene { content: "Cảnh hai".into(), start_sec: Some(5.0), end_sec: None, position: Some(TextPosition::Top) },
        ];
        out.push(value(
            "text-items/nhieu-canh",
            json!(text_items(&o, &font, &f9)
                .iter()
                .map(|i| format!("{:?}|{:?}|{:?}|{:?}", i.content, i.start_sec, i.end_sec, i.position))
                .collect::<Vec<_>>()),
        ));
        let items = text_items(&chu("Một cảnh duy nhất"), &font, &f9);
        out.push(value("text-items/mot-canh", json!(items.len())));
    }

    // 4. Phụ đề: style ASS + filter libass.
    for (name, style, pos, size) in [
        ("classic", "classic", TextPosition::Bottom, 48),
        ("neon", "neon", TextPosition::Top, 64),
        ("box", "box", TextPosition::Bottom, 56),
        ("soft", "soft", TextPosition::Middle, 40),
        ("la", "khong-ro", TextPosition::Bottom, 48),
    ] {
        let s = SubtitleOptions {
            enabled: true,
            style: style.into(),
            position: pos,
            font_size: size,
            font: FontChoice::Upload { id: "golden.ttf".into() },
            ..SubtitleOptions::default()
        };
        out.push(value(
            format!("phu-de/style-{name}"),
            json!(format!("{:?}", subtitle_style(&s, &font, &f9, Reserves { top: 180.0, bottom: 220.0 }))),
        ));
    }
    out.push(text("phu-de/filter/khong-fontsdir", build_subtitle_filter(Path::new("work/sub_a.ass"), None)));
    out.push(text(
        "phu-de/filter/co-fontsdir",
        build_subtitle_filter(Path::new("work/sub_b.ass"), Some(Path::new("work/fonts"))),
    ));

    // 5. Watermark chữ + logo.
    for (pos, pn) in [
        (WmPosition::TopLeft, "tren-trai"),
        (WmPosition::TopRight, "tren-phai"),
        (WmPosition::BottomLeft, "duoi-trai"),
        (WmPosition::BottomRight, "duoi-phai"),
        (WmPosition::Center, "giua"),
    ] {
        let w = WatermarkOptions {
            enabled: true,
            kind: WmKind::Text,
            channel_name: "Radio FM".into(),
            position: pos,
            ..WatermarkOptions::default()
        };
        out.push(opt_text(
            format!("watermark-chu/{pn}"),
            build_watermark_text_filter(&w, Path::new("work/wm.txt"), &font, &f9, Reserves::default(), 0.0),
        ));
        let l = WatermarkOptions { kind: WmKind::Logo, logo_scale_pct: 18, ..w };
        let lo = build_watermark_logo(&l, &f9, 2, Reserves { top: 120.0, bottom: 0.0 }, 0.0);
        out.push(args(format!("watermark-logo/{pn}"), vec![lo.prep, lo.x, lo.y]));
    }
    {
        let w = WatermarkOptions {
            enabled: true,
            channel_name: "Radio FM".into(),
            moving: true,
            move_every_sec: 5,
            opacity_pct: 70,
            margin_px: 40,
            ..WatermarkOptions::default()
        };
        out.push(opt_text(
            "watermark-chu/di-chuyen",
            build_watermark_text_filter(&w, Path::new("work/wm.txt"), &font, &f16, Reserves::default(), 0.0),
        ));
        let tat = WatermarkOptions::default();
        out.push(opt_text(
            "watermark-chu/tat",
            build_watermark_text_filter(&tat, Path::new("work/wm.txt"), &font, &f16, Reserves::default(), 0.0),
        ));
        // M2: chia phần nối tiếp nền → đồng hồ watermark di chuyển là t + s_k
        // (mốc tuyệt đối trên audio) thay vì chạy lại từ 0 mỗi phần.
        out.push(opt_text(
            "watermark-chu/di-chuyen-dong-ho-toan-cuc",
            build_watermark_text_filter(&w, Path::new("work/wm.txt"), &font, &f16, Reserves::default(), 617.42),
        ));
    }

    // 6. Visualizer + thanh tiến độ.
    for (fn_, f) in [("9x16", &f9), ("16x9", &f16)] {
        for kind in ["wave", "bars", "spectrum", "none"] {
            for pos in ["bottom", "top", "middle"] {
                let v = VisualOptions { visualizer: kind.into(), visualizer_position: pos.into(), ..VisualOptions::default() };
                let (g, ov) = build_visualizer(&v, f);
                out.push(args(
                    format!("visualizer/{fn_}/{kind}-{pos}"),
                    vec![
                        format!("{:?}", viz_size(&v, f)),
                        format!("{:?}", viz_reserves(&v, f)),
                        g.unwrap_or_else(|| "<None>".into()),
                        ov.unwrap_or_else(|| "<None>".into()),
                    ],
                ));
            }
        }
        let v = VisualOptions {
            visualizer: "bars".into(),
            visualizer_height_pct: 90,
            visualizer_opacity_pct: 70,
            visualizer_color: "#ff8800".into(),
            ..VisualOptions::default()
        };
        let (g, ov) = build_visualizer(&v, f);
        out.push(args(format!("visualizer/{fn_}/cao-mo"), vec![g.unwrap(), ov.unwrap()]));
        let p = ProgressSpec::new(f, 1850.25, "#22c55e");
        out.push(args(
            format!("tien-do/{fn_}"),
            vec![
                p.width.to_string(),
                p.fps.to_string(),
                p.duration.to_string(),
                p.offset.to_string(),
                p.color.clone(),
                p.track_y.to_string(),
                p.track_h.to_string(),
                p.bar_y.to_string(),
                p.bar_h.to_string(),
            ],
        ));
    }
    let g = VisualOptions { gradient_from: "#112233".into(), gradient_to: "#445566".into(), ..VisualOptions::default() };
    out.push(text("nen-gradient/9x16", gradient_source(&g, 1080, 1920, 30)));
    out.push(value(
        "cover-fit/9x16",
        json!(cover_fit_filters(
            &VisualOptions { cover_motion: "zoom_in".into(), ..VisualOptions::default() },
            &f9,
            1850.25
        )),
    ));

    // 7. Graph tổng hợp: các tổ hợp lớp phủ → một `-filter_complex`.
    let text_chain = OverlaySpec {
        pre_scale: Some("scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920".into()),
        chain: vec![
            "drawtext=textfile='work/a.txt':fontcolor=white".into(),
            "subtitles=filename='work/sub.ass'".into(),
        ],
        ..OverlaySpec::default()
    };
    out.push(text("compose/chi-chu", compose_filter_complex(&text_chain)));
    let mut viz = text_chain.clone();
    viz.viz_graph = Some("[1:a]showwaves=s=1080x120:colors=white[viz]".into());
    viz.viz_overlay = Some("[base][viz]overlay=0:1600[vizo]".into());
    out.push(text("compose/chu-visualizer", compose_filter_complex(&viz)));
    let mut prog = viz.clone();
    prog.progress = Some(ProgressSpec::new(&f9, 1850.25, "#22c55e"));
    out.push(text("compose/chu-visualizer-tien-do", compose_filter_complex(&prog)));
    let logo = OverlaySpec {
        logo_prep: Some("[2:v]scale=194:-2,format=rgba,colorchannelmixer=aa=1.000[wm]".into()),
        logo_xy: Some(("40".into(), "40".into())),
        ..OverlaySpec::default()
    };
    out.push(text("compose/chi-logo", compose_filter_complex(&logo)));
    let mut all = prog.clone();
    all.logo_prep = logo.logo_prep.clone();
    all.logo_xy = logo.logo_xy.clone();
    out.push(text("compose/tat-ca", compose_filter_complex(&all)));
    out.push(text("compose/khong-lop", compose_filter_complex(&OverlaySpec::default())));
    out.push(args(
        "fit-filter/tong-hop",
        vec![
            crate::ffmpeg::build_fit_filter(1080, 1920, crate::ffmpeg::FitMode::Cover, "fit_x"),
            crate::ffmpeg::build_fit_filter(1080, 1920, crate::ffmpeg::FitMode::Pad, "fit_x"),
            crate::ffmpeg::build_fit_filter(1080, 1920, crate::ffmpeg::FitMode::Blur, "fit_x"),
            crate::ffmpeg::build_filter_complex("in.mp4", "out.mp4", 1080, 1920, crate::ffmpeg::FitMode::Blur),
        ],
    ));

    out
}
