//! Pass cuối của một preset: `JobOptions` → [`build_overlay_spec`] (chữ, phụ
//! đề, watermark, visualizer, thanh tiến độ, nhãn phần) + filter khớp khung
//! → toàn bộ tham số lệnh ffmpeg. Đường đi đúng như `render_preset_from_chain`
//! của `jobs.rs`, chỉ khác là không chạy ffmpeg.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{args, norm, value};
use crate::encoder::VideoEncoder;
use crate::ffmpeg::{self, build_final_args, build_final_args_with_segment, build_fit_filter, AudioSegment, FitMode};
use crate::jobs::{
    build_overlay_spec, registry_safe, AudioOptions, ChildPart, JobOptions, Uploads,
};
use crate::presets::Registry;
use crate::preview::{preview_final_args, PreviewPlan, PREVIEW_SECONDS};
use crate::textover::{
    AccentLayer, FontChoice, FrameCtx, TextAnimation, TextPosition, TextScene, WmKind, WmPosition,
};

/// Id font giả trong `Uploads.fonts` (file nằm trong thư mục tạm của golden).
pub(super) const FONT_ID: &str = "golden.ttf";

/// Độ dài audio giả lập của job (giây).
const AUDIO_DURATION: f64 = 1850.25;
const CHAIN: &str = "work/chain_common.mp4";
const AUDIO: &str = "work/audio_mix.wav";
/// Preset dùng cho hầu hết các tổ hợp tuỳ chọn.
const P: &str = "tiktok_9x16";

struct Ctx {
    reg: Registry,
    dir: PathBuf,
    dir_esc: String,
    uploads: Uploads,
    out: Vec<Value>,
}

impl Ctx {
    /// Dựng pass cuối của `options` trên `preset`, không chia phần.
    async fn push(&mut self, name: impl Into<String>, preset: &str, options: &JobOptions) {
        self.push_part(name, preset, options, None, 0.0).await;
    }

    /// `part = Some` → pass cuối của một phần khi chia phần (B2).
    /// M2 `chain_seek` = pha video nền của phần khi bật "nền nối tiếp" —
    /// 0 với mọi vector cũ (phần đầu / tuỳ chọn tắt) nên lệnh không đổi.
    async fn push_part(
        &mut self,
        name: impl Into<String>,
        preset: &str,
        options: &JobOptions,
        part: Option<ChildPart>,
        chain_seek: f64,
    ) {
        let name = name.into();
        let target = self.reg.resolve_target(preset, Some(1080), Some(1080)).expect("preset builtin");
        let (w, h) = (target.width.unwrap_or(1080), target.height.unwrap_or(1920));
        let frame = FrameCtx::new(w, h, registry_safe(&self.reg, &target.preset_id));
        let out_duration = match &part {
            Some(p) => p.end - p.start,
            None => ffmpeg::out_duration(AUDIO_DURATION, target.max_duration_sec),
        };
        let mut overlay = build_overlay_spec(
            options,
            &self.uploads,
            &frame,
            &self.dir.join("wm.txt"),
            &self.dir,
            "golden",
            out_duration,
            AUDIO_DURATION,
            part.as_ref(),
        )
        .await
        .unwrap_or_else(|e| panic!("build_overlay_spec(\"{name}\"): {e}"));
        if target.width.is_some() {
            overlay.pre_scale = Some(build_fit_filter(w, h, options.fit_mode, "fit_golden"));
        }
        let logo = self.uploads.logo.as_deref();
        let audio_opts = options.audio();
        let output = format!("work/out_{preset}.mp4");
        let card = Self::card_image_for(options, part.as_ref(), &output);
        let list = match part {
            Some(p) => build_final_args_with_segment(
                Path::new(CHAIN),
                Path::new(AUDIO),
                Path::new(&output),
                AUDIO_DURATION,
                target.max_duration_sec,
                &audio_opts,
                &overlay,
                logo,
                Some(
                    AudioSegment::new(p.start, p.end, p.index == 1, p.index == p.total)
                        .with_video_seek(chain_seek),
                ),
                card.as_ref().map(|(p, d)| (p.as_path(), *d)),
            ),
            None => build_final_args(
                Path::new(CHAIN),
                Path::new(AUDIO),
                Path::new(&output),
                AUDIO_DURATION,
                target.max_duration_sec,
                &audio_opts,
                &overlay,
                logo,
            ),
        };
        let norm_list: Vec<String> = list.iter().map(|a| norm(a, &self.dir_esc)).collect();
        self.out.push(args(name, norm_list));
    }

    /// M3: ảnh nền thẻ của một case golden (khi thẻ dùng ảnh) — đường dẫn giả
/// lập đúng vị trí input cuối (sau logo).
fn card_image_for(options: &JobOptions, part: Option<&ChildPart>, output: &str) -> Option<(std::path::PathBuf, f64)> {
    let p = part?;
    if !options.part_title.active(p.total) {
        return None;
    }
    options.part_title.bg.kind.eq("image").then(|| {
        let ext = if output.contains("tiktok") { "png" } else { "jpg" };
        (std::path::PathBuf::from(format!("work/the_{ext}")), p.end - p.start)
    })
}

/// Bản xem thử 10 giây (`preview_final_args`) — cùng overlay như bản xuất.
    async fn push_preview(&mut self, name: impl Into<String>, preset: &str, options: &JobOptions, start_sec: f64) {
        let target = self.reg.resolve_target(preset, Some(1080), Some(1080)).expect("preset builtin");
        let (w, h) = (target.width.unwrap_or(1080), target.height.unwrap_or(1920));
        let frame = FrameCtx::new(w, h, registry_safe(&self.reg, &target.preset_id));
        let plan = PreviewPlan::new(start_sec, AUDIO_DURATION, target.max_duration_sec, (w, h));
        let overlay = build_overlay_spec(
            options,
            &self.uploads,
            &frame,
            &self.dir.join("wm.txt"),
            &self.dir,
            "xemthu",
            plan.out_duration,
            plan.out_duration,
            None,
        )
        .await
        .unwrap_or_else(|e| panic!("build_overlay_spec(xem thử): {e}"));
        let list = preview_final_args(
            Path::new(CHAIN),
            Path::new(AUDIO),
            Path::new("work/xem_thu.mp4"),
            AUDIO_DURATION,
            target.max_duration_sec,
            &options.audio(),
            &overlay,
            self.uploads.logo.as_deref(),
            plan,
            VideoEncoder::Libx264,
        );
        self.out.push(args(name, list.iter().map(|a| norm(a, &self.dir_esc)).collect()));
    }
}

/// Job chỉ có 1 preset, còn lại mặc định — dựng qua JSON như một request nhỏ
/// nhất của API (vài trường của `JobOptions` là riêng tư).
fn opts(preset: &str) -> JobOptions {
    serde_json::from_value(json!({ "presets": [{ "id": preset }] })).expect("JobOptions mặc định hợp lệ")
}

/// Bật chữ overlay `content` dùng font giả (font mặc định phụ thuộc máy).
fn chu(o: &mut JobOptions, content: &str) {
    o.text.enabled = true;
    o.text.content = content.into();
    o.text.font = FontChoice::Upload { id: FONT_ID.into() };
}

fn font_gia() -> FontChoice {
    FontChoice::Upload { id: FONT_ID.into() }
}

pub(crate) async fn cases(dir: &Path, dir_esc: &str) -> Vec<Value> {
    let reg = Registry::load(None);
    let ids: Vec<String> = reg.list().iter().map(|p| p.id.to_string()).collect();
    let mut fonts = HashMap::new();
    fonts.insert(FONT_ID.to_string(), dir.join("fonts").join(FONT_ID));
    let mut c = Ctx {
        reg,
        dir: dir.to_path_buf(),
        dir_esc: dir_esc.to_string(),
        uploads: Uploads { subtitle: None, logo: None, fonts, bgm: None, part_title_image: None, part_images: Default::default() },
        out: Vec::new(),
    };

    // 1. Mọi preset builtin × 3 chế độ khung — encoder CPU, tuỳ chọn mặc định.
    //    (audio_only không có khung hình → đi nhóm MP3.)
    for id in &ids {
        if id == "audio_only" {
            continue;
        }
        for (fit, nhat) in [(FitMode::Cover, "cover"), (FitMode::Pad, "pad"), (FitMode::Blur, "blur")] {
            let mut o = opts(id);
            o.fit_mode = fit;
            c.push(format!("preset/{id}/{nhat}"), id, &o).await;
        }
    }

    // 2. Chữ overlay.
    for (pos, nhat) in [(TextPosition::Top, "tren"), (TextPosition::Middle, "giua"), (TextPosition::Bottom, "duoi")] {
        let mut o = opts(P);
        chu(&mut o, "Chào buổi sáng");
        o.text.position = pos;
        c.push(format!("chu/vi-tri-{nhat}"), P, &o).await;
    }
    {
        let mut o = opts(P);
        chu(&mut o, "chào quý vị thính giả");
        o.text.uppercase = true;
        o.text.letter_spacing = 2.0;
        c.push("chu/hoa-gian-chu", P, &o).await;
    }
    {
        let mut o = opts(P);
        chu(&mut o, "Tin nổi bật");
        o.text.box_color = Some("#000000".into());
        o.text.box_opacity = 60;
        o.text.box_padding = 24;
        o.text.border_w = 4;
        o.text.shadow_offset = Some(3.0);
        c.push("chu/nen-vien-bong", P, &o).await;
    }
    {
        let mut o = opts(P);
        chu(&mut o, "TIÊU ĐỀ");
        o.text.accent_layer = Some(AccentLayer { color: "#ffd400".into(), dx: 4.0, dy: 4.0 });
        c.push("chu/lop-nhan", P, &o).await;
    }
    for (anim, nhat) in [(TextAnimation::Fade, "fade"), (TextAnimation::Off, "off"), (TextAnimation::Slide, "slide"), (TextAnimation::Pop, "pop")] {
        let mut o = opts(P);
        chu(&mut o, "Hiệu ứng chữ");
        o.text.animation = anim;
        o.text.anim_duration = 1.5;
        c.push(format!("chu/hieu-ung-{nhat}"), P, &o).await;
    }
    {
        let mut o = opts(P);
        chu(&mut o, "cảnh đầu");
        o.text.scenes = vec![
            TextScene { content: "Cảnh một".into(), start_sec: Some(0.0), end_sec: Some(5.0), position: None },
            TextScene { content: "Cảnh hai dài hơn một chút".into(), start_sec: Some(5.0), end_sec: None, position: Some(TextPosition::Top) },
        ];
        c.push("chu/nhieu-canh", P, &o).await;
    }
    {
        let mut o = opts(P);
        chu(&mut o, "Chữ chỉ hiện trong khoảng thời gian");
        o.text.start_sec = Some(30.0);
        o.text.end_sec = Some(60.0);
        c.push("chu/theo-thoi-gian", P, &o).await;
    }
    {
        let mut o = opts(P);
        chu(
            &mut o,
            "Đoạn chữ khá dài để kiểm tra việc tự xuống dòng của lớp chữ overlay khi vượt quá bề rộng vùng an toàn của khung hình dọc",
        );
        c.push("chu/xuong-dong", P, &o).await;
    }

    // 3. Phụ đề burn-in (SRT giả lập trong thư mục tạm).
    {
        let mut o = opts(P);
        o.subtitle.enabled = true;
        o.subtitle.font = font_gia();
        c.uploads.subtitle = Some(c.dir.join("phu_de.srt"));
        c.push("phu-de/co-ban", P, &o).await;
        o.subtitle.style = "neon".into();
        o.subtitle.position = TextPosition::Top;
        o.subtitle.font_size = 64;
        c.push("phu-de/neon-tren", P, &o).await;
        o.subtitle.style = "box".into();
        o.subtitle.position = TextPosition::Bottom;
        c.push("phu-de/nen-box", P, &o).await;
        c.uploads.subtitle = None;
    }

    // 4. Watermark chữ + logo.
    for (pos, nhat) in [
        (WmPosition::TopLeft, "tren-trai"),
        (WmPosition::TopRight, "tren-phai"),
        (WmPosition::BottomLeft, "duoi-trai"),
        (WmPosition::BottomRight, "duoi-phai"),
        (WmPosition::Center, "giua"),
    ] {
        let mut o = opts(P);
        o.watermark.enabled = true;
        o.watermark.channel_name = "Radio FM".into();
        o.watermark.font = font_gia();
        o.watermark.position = pos;
        c.push(format!("watermark-chu/{nhat}"), P, &o).await;
    }
    {
        let mut o = opts(P);
        o.watermark.enabled = true;
        o.watermark.channel_name = "Radio FM".into();
        o.watermark.font = font_gia();
        o.watermark.moving = true;
        o.watermark.move_every_sec = 5;
        o.watermark.opacity_pct = 70;
        o.watermark.margin_px = 40;
        o.watermark.shadow = false;
        c.push("watermark-chu/di-chuyen", P, &o).await;
    }
    {
        let mut o = opts(P);
        o.watermark.enabled = true;
        o.watermark.kind = WmKind::Logo;
        o.watermark.position = WmPosition::TopLeft;
        o.watermark.logo_scale_pct = 18;
        c.uploads.logo = Some(PathBuf::from("work/logo.png"));
        c.push("watermark-logo/goc-tren-trai", P, &o).await;
        o.watermark.position = WmPosition::BottomRight;
        o.watermark.moving = true;
        c.push("watermark-logo/di-chuyen", P, &o).await;
        c.uploads.logo = None;
    }

    // 5. Visualizer (khung có safe-zone và khung không có) + thanh tiến độ.
    for id in [P, "fb_yt_16x9"] {
        for kind in ["wave", "bars", "spectrum"] {
            for pos in ["bottom", "top"] {
                let mut o = opts(id);
                o.visuals.visualizer = kind.into();
                o.visuals.visualizer_position = pos.into();
                c.push(format!("visualizer/{id}/{kind}-{pos}"), id, &o).await;
            }
        }
        let mut o = opts(id);
        o.visuals.visualizer = "bars".into();
        o.visuals.visualizer_height_pct = 90;
        o.visuals.visualizer_opacity_pct = 70;
        o.visuals.visualizer_color = "#ff8800".into();
        c.push(format!("visualizer/{id}/cao-mo"), id, &o).await;
        let mut o = opts(id);
        o.visuals.progress_bar = true;
        o.visuals.progress_color = "#ff0000".into();
        c.push(format!("tien-do/{id}"), id, &o).await;
    }

    // 6. Tất cả lớp chồng lên nhau trong một lệnh.
    {
        let mut o = opts(P);
        chu(&mut o, "Tổng hợp mọi lớp");
        o.subtitle.enabled = true;
        o.subtitle.font = font_gia();
        o.watermark.enabled = true;
        o.watermark.channel_name = "Radio FM".into();
        o.watermark.font = font_gia();
        o.visuals.visualizer = "wave".into();
        o.visuals.progress_bar = true;
        c.uploads.subtitle = Some(c.dir.join("phu_de.srt"));
        c.uploads.logo = Some(PathBuf::from("work/logo.png"));
        o.watermark.kind = WmKind::Logo;
        c.push("tong-hop/layer", P, &o).await;
        c.uploads.subtitle = None;
        c.uploads.logo = None;
    }

    // 7. Âm lượng / fade / chất lượng / encoder / fast mode.
    for (quality, nhat) in [("fast", "fast"), ("balanced", "balanced"), ("high", "high"), ("khong-ro", "la")] {
        let mut o = opts(P);
        o.audio = Some(AudioOptions { quality: quality.into(), encoder: "libx264".into(), ..AudioOptions::default() });
        c.push(format!("encoder/cpu-chat-luong-{nhat}"), P, &o).await;
    }
    for enc in ["h264_nvenc", "h264_qsv", "h264_videotoolbox", "h264_amf"] {
        let mut o = opts(P);
        o.audio = Some(AudioOptions { encoder: enc.into(), ..AudioOptions::default() });
        c.push(format!("encoder/{enc}"), P, &o).await;
    }
    {
        let mut o = opts(P);
        o.audio = Some(AudioOptions { volume: 80.0, fade_out: 3.0, ..AudioOptions::default() });
        c.push("audio/am-luong-80-fade-3s", P, &o).await;
        let mut o = opts(P);
        o.audio = Some(AudioOptions { fast_mode: true, ..AudioOptions::default() });
        c.push("audio/fast-mode-copy", P, &o).await;
        // Preset có giới hạn thời lượng (Instagram Feed 90 giây) → `-t`.
        let mut o = opts("ig_feed_1x1");
        o.audio = Some(AudioOptions { fade_out: 5.0, ..AudioOptions::default() });
        c.push("audio/gioi-han-90s-fade-5s", "ig_feed_1x1", &o).await;
    }

    // 8. Chia phần: phần đầu / giữa / cuối, có và không có nhãn "Phần i/n".
    let parts = [
        ("dau", ChildPart { index: 1, total: 3, start: 0.0, end: 617.42 }),
        ("giua", ChildPart { index: 2, total: 3, start: 617.42, end: 1234.84 }),
        ("cuoi", ChildPart { index: 3, total: 3, start: 1234.84, end: AUDIO_DURATION }),
    ];
    for (nhat, part) in &parts {
        let mut o = opts(P);
        chu(&mut o, "Chữ trong phần");
        c.push(format!("chia-phan/{nhat}-khong-nhan"), P, &o).await;
        o.split.label_enabled = true;
        c.push_part(format!("chia-phan/{nhat}-co-nhan"), P, &o, Some(*part), 0.0).await;
        o.split.label_position = TextPosition::Top;
        o.split.label_size_px = 56;
        o.split.label_color = "#00ff88".into();
        c.push_part(format!("chia-phan/{nhat}-nhan-tren"), P, &o, Some(*part), 0.0).await;
    }

    // M2: nền nối tiếp — phần k đọc chuỗi/lặp từ pha φ_k = s_k mod U (input
    // `-ss` đứng trước `-stream_loop -1 -i`); phần đầu (φ = 0) và tuỳ chọn
    // tắt → lệnh GIỮ NGUYÊN hệt các vector "chia-phan" ở trên.
    {
        let u = 47.5; // đơn vị lặp U = chuỗi 48s − crossfade điểm nối 0.5s
        for (nhat, part) in parts.iter().filter(|(n, _)| *n != "dau") {
            let mut o = opts(P);
            o.split.continuous_background = true;
            chu(&mut o, "Chữ trong phần");
            let phi = ffmpeg::video_phase(part.start, u, 30);
            c.push_part(format!("noi-tiep-nen/{nhat}-pha-{phi:.3}"), P, &o, Some(*part), phi).await;
        }
        // Watermark di chuyển theo đồng hồ TOÀN BỘ audio (t + s_k) và thanh
        // tiến độ phạm vi "overall" (chạy theo vị trí trên cả bài).
        let (_, giua) = parts[1];
        let phi = ffmpeg::video_phase(giua.start, u, 30);
        let mut o = opts(P);
        o.split.continuous_background = true;
        o.watermark.enabled = true;
        o.watermark.channel_name = "Radio FM".into();
        o.watermark.font = font_gia();
        o.watermark.moving = true;
        o.watermark.move_every_sec = 5;
        o.visuals.progress_bar = true;
        o.visuals.progress_scope = "overall".into();
        c.push_part("noi-tiep-nen/wm-dong-ho-toan-cuc-thanh-overall", P, &o, Some(giua), phi).await;
        // Tắt tuỳ chọn → hành vi cũ: không -ss, đồng hồ mỗi phần từ 0.
        let mut off = opts(P);
        off.split.continuous_background = false;
        chu(&mut off, "Chữ trong phần");
        c.push_part("noi-tiep-nen/tat-tuy-chon-hanh-vi-cu", P, &off, Some(giua), 0.0).await;
    }

    // M3: thẻ tiêu đề từng phần — nền màu + thẻ kết + biến mẫu; blur_frame;
    // ảnh input riêng (-loop 1 -t). Tắt tuỳ chọn → lệnh giữ nguyên hệt vector
    // "chia-phan/giua-khong-nhan" (không đổi gì).
    {
        let (_, giua) = parts[1];
        let mut o = opts(P);
        chu(&mut o, "Chữ trong phần");
        o.part_title.enabled = true;
        o.part_title.bg.kind = "color".into();
        o.part_title.bg.color = "#101418".into();
        o.part_title.end_card.enabled = true;
        c.push_part("the-tieu-de/phan-giua-nen-mau", P, &o, Some(giua), 0.0).await;
        // blur_frame: khung đầu của phần (tách dòng chính) làm mờ + tối.
        let mut b = o.clone();
        b.part_title.bg.kind = "blur_frame".into();
        c.push_part("the-tieu-de/blur-frame", P, &b, Some(giua), 0.0).await;
        // Ảnh dùng chung: input cuối `-loop 1 -t <độ dài phần> -i Ảnh`.
        let mut im = o.clone();
        im.part_title.bg.kind = "image".into();
        c.uploads.part_title_image = Some(std::path::PathBuf::from("work/anh_the.png"));
        c.push_part("the-tieu-de/anh-dung-chung", P, &im, Some(giua), 0.0).await;
        c.uploads.part_title_image = None;
        // Tiêu đề riêng từng phần (per_part) — chữ thẻ là đúng tiêu đề đó.
        let mut pp = o.clone();
        pp.part_title.text_template = "{tieu_de_phan}".into();
        pp.part_title.per_part = vec![crate::jobs::PartTitlePart { index: 2, title: Some("Bản tin buổi sáng".into()), image_ref: None }];
        c.push_part("the-tieu-de/tieu-de-rieng", P, &pp, Some(giua), 0.0).await;
    }

    // 9. Bản xem thử 10 giây.
    for (start, nhat) in [(0.0, "tu-dau"), (30.0, "giay-30"), (1846.0, "chan-cuoi")] {
        let mut o = opts(P);
        chu(&mut o, "Xem thử");
        o.visuals.progress_bar = true;
        c.push_preview(format!("xem-thu/{nhat}"), P, &o, start).await;
    }
    {
        let mut o = opts("fb_yt_16x9");
        o.fit_mode = FitMode::Pad;
        c.push_preview("xem-thu/16x9-pad", "fb_yt_16x9", &o, 12.5).await;
    }
    c.out.push(value("xem-thu/so-giay", json!(PREVIEW_SECONDS)));

    // 10. Preset giữ nguyên kích thước nguồn và preset tuỳ chỉnh.
    {
        let mut o = opts("original");
        chu(&mut o, "Giữ nguyên gốc");
        c.push("preset/original/chu", "original", &o).await;
        let mut o = opts("custom");
        o.fit_mode = FitMode::Pad;
        o.visuals.visualizer = "bars".into();
        c.push("preset/custom-1080x1080/pad", "custom", &o).await;
    }
    c.out
}
