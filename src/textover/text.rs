//! Chữ overlay (drawtext qua `textfile`): mục chữ, kịch bản nhiều cảnh,
//! hiệu ứng vào/ra và `build_text_filter` (nguyên văn từ `textover.rs`).


use std::fmt::Write as _;
use std::path::{Path};

use super::{
    FrameCtx,
    ResolvedFont,
    TextAnimation,
    TextLayout,
    TextOverlayOptions,
    TextPosition,
    TextScene,
    drawtext_color,
    escape_filter_path,
    style_text,
    usable_text_width,
    wrap_text,
};

/// Một lớp chữ cần vẽ: nội dung đã style (sẽ ghi ra file riêng) + thời gian hiện.
#[derive(Debug, Clone, PartialEq)]
pub struct TextItem {
    pub content: String,
    pub start_sec: Option<f64>,
    pub end_sec: Option<f64>,
    pub position: TextPosition,
}

/// Liệt kê các lớp chữ của `t` (kèm nội dung đã HOA/giãn/xuống dòng): chữ
/// chính khi không có cảnh, ngược lại là từng cảnh. Trả rỗng nếu không active.
///
/// Mục 0 là "chính": `end_sec` None = hiện đến hết; các cảnh sau được mặc
/// định kết thúc khi cảnh kế tiếp bắt đầu.
pub fn text_items(t: &TextOverlayOptions, font: &ResolvedFont, frame: &FrameCtx) -> Vec<TextItem> {
    if !t.enabled {
        return Vec::new();
    }
    let scale = frame.scale_factor();
    let font_px = t.size_px as f64 * scale;
    let spacing_px = t.letter_spacing.max(0.0) * scale;
    let max_width = usable_text_width(t, frame);

    // (nội dung gốc, bắt đầu, kết thúc, vị trí)
    let mut plan: Vec<(String, Option<f64>, Option<f64>, TextPosition)> = Vec::new();
    for sc in &t.scenes {
        if sc.content.trim().is_empty() {
            continue;
        }
        let start = sc.start_sec.map(|v| v.max(0.0));
        let end = sc.end_sec.filter(|e| start.map_or(true, |s| *e > s));
        plan.push((sc.content.clone(), start, end, sc.position.unwrap_or(t.position)));
    }
    let from_scenes = !plan.is_empty();
    if !from_scenes {
        if t.content.trim().is_empty() {
            return Vec::new();
        }
        plan.push((t.content.clone(), t.start_sec, t.end_sec, t.position));
    }
    // Sắp theo thời điểm bắt đầu; cảnh chưa có mốc kết thúc lấy mốc bắt đầu
    // của cảnh kế tiếp làm mốc kết thúc.
    plan.sort_by(|a, b| a.1.unwrap_or(f64::NEG_INFINITY).total_cmp(&b.1.unwrap_or(f64::NEG_INFINITY)));
    if from_scenes {
        for i in 0..plan.len() {
            if plan[i].2.is_some() {
                continue;
            }
            let s = plan[i].1.unwrap_or(0.0);
            plan[i].2 = plan[i + 1..].iter().filter_map(|n| n.1).find(|ns| *ns > s);
        }
    }
    plan.into_iter()
        .map(|(content, start_sec, end_sec, position)| {
            let styled = style_text(&content, t.uppercase, spacing_px, font_px, font.metrics.as_ref());
            TextItem { content: wrap_text(&styled, max_width, font_px, t.uppercase), start_sec, end_sec, position }
        })
        .collect()
}

/// Đọc kịch bản nhiều cảnh — mỗi dòng một cảnh, các dạng thời gian:
/// `[mm:ss-mm:ss] nội dung` · `[mm:ss] nội dung` · `mm:ss | nội dung` ·
/// `90 | nội dung` (giây). Dòng không có mốc thời gian đứng ĐẦU tiên = cảnh
/// hiện từ đầu video; đứng sau thì nối tiếp nội dung cảnh trước (nhiều dòng).
/// Kịch bản cảnh chữ: backend sẵn sàng, chưa có nút UI — dành cho bản sau.
#[allow(dead_code)]
pub fn parse_scene_script(script: &str) -> Vec<TextScene> {
    let mut scenes: Vec<TextScene> = Vec::new();
    for raw in script.lines() {
        let line = strip_list_marker(raw.trim());
        if line.is_empty() {
            continue;
        }
        match split_time_prefix(line) {
            Some(((start, end), content)) => {
                if content.trim().is_empty() {
                    continue;
                }
                scenes.push(TextScene {
                    content: content.trim().to_string(),
                    start_sec: Some(start),
                    end_sec: end,
                    position: None,
                });
            }
            None => match scenes.last_mut() {
                Some(prev) => prev.content = format!("{}\n{line}", prev.content),
                None => scenes.push(TextScene { content: line.to_string(), ..Default::default() }),
            },
        }
    }
    scenes
}

/// Bỏ dấu đầu dòng kiểu danh sách: "- ", "* ", "• ", "1. ", "1) ".
/// Kịch bản cảnh chữ: backend sẵn sàng, chưa có nút UI — dành cho bản sau.
#[allow(dead_code)]
fn strip_list_marker(line: &str) -> &str {
    if let Some(rest) = ["- ", "* ", "• "].iter().find_map(|m| line.strip_prefix(*m)) {
        return rest.trim_start();
    }
    let bytes = line.as_bytes();
    let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    if digits > 0
        && digits <= 3
        && matches!(bytes.get(digits), Some(b'.') | Some(b')'))
        && bytes.get(digits + 1) == Some(&b' ')
    {
        return line[digits + 2..].trim_start();
    }
    line
}

/// Tách "[mm:ss-mm:ss] nội dung" / "[mm:ss] nội dung" / "mm:ss | nội dung".
/// Kịch bản cảnh chữ: backend sẵn sàng, chưa có nút UI — dành cho bản sau.
#[allow(dead_code)]
fn split_time_prefix(line: &str) -> Option<((f64, Option<f64>), &str)> {
    if let Some(rest) = line.strip_prefix('[') {
        let close = rest.find(']')?;
        let span = parse_time_span(&rest[..close])?;
        let content = rest[close + 1..].trim_start_matches([' ', '-', '–']).trim();
        return Some((span, content));
    }
    let bar = line.find('|')?;
    let span = parse_time_span(&line[..bar])?;
    Some((span, line[bar + 1..].trim()))
}

/// "mm:ss-mm:ss" → (bắt đầu, Some(kết thúc)); "mm:ss" → (giây, None).
/// Kịch bản cảnh chữ: backend sẵn sàng, chưa có nút UI — dành cho bản sau.
#[allow(dead_code)]
fn parse_time_span(s: &str) -> Option<(f64, Option<f64>)> {
    let s = s.trim();
    if let Some((i, c)) = s.char_indices().find(|(_, c)| matches!(c, '-' | '–' | '→')) {
        let a = parse_clock(&s[..i])?;
        let b = parse_clock(&s[i + c.len_utf8()..])?;
        return Some((a, Some(b)));
    }
    Some((parse_clock(s)?, None))
}

/// "90" / "90.5" / "mm:ss" / "h:mm:ss" → giây.
/// Kịch bản cảnh chữ: backend sẵn sàng, chưa có nút UI — dành cho bản sau.
#[allow(dead_code)]
fn parse_clock(s: &str) -> Option<f64> {
    let nums: Vec<f64> = s.trim().split(':').map(|p| p.trim().parse::<f64>().ok()).collect::<Option<Vec<_>>>()?;
    if nums.iter().any(|n| !n.is_finite() || *n < 0.0) {
        return None;
    }
    match nums.as_slice() {
        [s] => Some(*s),
        [m, s] if *s < 60.0 => Some(m * 60.0 + s),
        [h, m, s] if *m < 60.0 && *s < 60.0 => Some(h * 3600.0 + m * 60.0 + s),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// drawtext dùng textfile (nội dung nằm trong file, đường dẫn sạch)
// ---------------------------------------------------------------------------

/// Tham số hiệu ứng vào/ra đã tính thành biểu thức của ffmpeg.
#[derive(Debug, Clone, Default, PartialEq)]
struct Anim {
    /// Biểu thức `alpha=` (None = luôn đục).
    alpha: Option<String>,
    /// Phần nối thêm vào `y=` để dịch chữ khi vào (None = đứng yên).
    y_shift: Option<String>,
}

/// `s` = 3 → "+3", `-3` → "-3", `0` → "" (không nối gì).
fn signed(v: i32) -> String {
    match v {
        0 => String::new(),
        v => format!("{v:+}"),
    }
}

fn build_anim(
    anim: TextAnimation,
    t_expr: &str,
    start: Option<f64>,
    end: Option<f64>,
    duration_req: f64,
    size: u32,
    from_top: bool,
) -> Anim {
    if anim == TextAnimation::Off {
        return Anim::default();
    }
    let s = start.unwrap_or(0.0).max(0.0);
    let mut d = duration_req.clamp(0.1, 3.0);
    // Cảnh quá ngắn: thời lượng hiệu ứng ≤ nửa cảnh để kịp vào lẫn ra.
    if let Some(e) = end {
        d = d.min(((e - s) / 2.0).max(0.05));
    }
    let a_in = format!("clip(({t_expr}-{s:.3})/{d:.3},0,1)");
    let alpha = match end {
        Some(e) => format!("min({a_in},clip(({e:.3}-{t_expr})/{d:.3},0,1))"),
        None => a_in.clone(),
    };
    let dir = if from_top { "-" } else { "+" };
    let y_shift = match anim {
        TextAnimation::Slide => Some(format!("{dir}{}*(1-{a_in})", (1.5 * size as f64).round() as u32)),
        TextAnimation::Pop => Some(format!(
            "{dir}{size}*(1-(1+2.70158*pow({a}-1,3)+1.70158*pow({a}-1,2)))",
            a = a_in
        )),
        _ => None,
    };
    Anim { alpha: Some(alpha), y_shift }
}

/// Toạ độ y của lớp chữ: `margin` = lề từ mép trên/dưới, `dy` = dịch thêm.
fn y_expr(position: TextPosition, margin: u32, dy: i32) -> String {
    match position {
        TextPosition::Top => format!("{margin}{}", signed(dy)),
        TextPosition::Middle => format!("(h-text_h)/2{}", signed(dy)),
        TextPosition::Bottom => format!("h-text_h-{margin}{}", signed(-dy)),
    }
}

/// Build filter `drawtext` cho MỘT lớp chữ (`TextItem` của [`text_items`]).
/// Nội dung đã style được `jobs.rs` ghi sẵn vào `text_path`. Không có nội dung
/// → None. `layout` cho biết dời thời gian, thời lượng phần và vùng phải né.
pub fn build_text_filter(
    item: &TextItem,
    o: &TextOverlayOptions,
    text_path: &Path,
    font: &ResolvedFont,
    frame: &FrameCtx,
    layout: &TextLayout,
) -> Option<String> {
    if item.content.trim().is_empty() {
        return None;
    }
    let scale = frame.scale_factor();
    let size = (o.size_px as f64 * scale).round().max(10.0) as u32;
    let font_opt = font.drawtext_options();

    // Lề dọc: 4% chiều cao, nhưng không nhỏ hơn vùng an toàn/vùng bị chiếm.
    let (inset_top, inset_bottom, _, _) = frame.insets();
    let margin_y = frame.height as f64 * 0.04;
    let margin = (match item.position {
        TextPosition::Top => margin_y.max(inset_top).max(layout.reserve.top),
        TextPosition::Middle => 0.0,
        TextPosition::Bottom => margin_y.max(inset_bottom).max(layout.reserve.bottom),
    })
    .round() as u32;

    // Thời gian hiện (timeline audio gốc — trùng timeline video sau ghép).
    let t_expr = layout.t_expr();
    let enable = match (item.start_sec, item.end_sec) {
        (Some(s), Some(e)) if e > s => Some(format!("between({t_expr},{s:.3},{e:.3})")),
        (Some(s), None) if s > 0.0 => Some(format!("gte({t_expr},{s:.3})")),
        (None, Some(e)) => Some(format!("lte({t_expr},{e:.3})")),
        _ => None,
    };
    let enable_opt = enable.as_ref().map(|e| format!(":enable='{e}'")).unwrap_or_default();

    // Hiệu ứng: mờ dần ra ở cuối phần video nếu không có mốc kết thúc.
    let anim = build_anim(
        o.animation,
        &t_expr,
        item.start_sec,
        item.end_sec.or(layout.duration),
        o.anim_duration,
        size,
        item.position == TextPosition::Top,
    );
    let alpha_opt = anim.alpha.as_ref().map(|a| format!(":alpha='{a}'")).unwrap_or_default();
    let shift = anim.y_shift.as_deref().unwrap_or("");

    // ---- Nền chữ (box) ----
    let box_opt = match (&o.box_color, o.box_opacity) {
        (Some(c), _) if !c.is_empty() => {
            let alpha = (o.box_opacity as f64 / 100.0).clamp(0.0, 1.0);
            let pad = (o.box_padding as f64 * scale).round().max(0.0) as u32;
            format!(":box=1:boxcolor={}:boxborderw={pad}", drawtext_color(c, alpha))
        }
        _ => String::new(),
    };

    // ---- Bóng đổ ----
    let shadow_opt = match o.shadow_offset {
        Some(off) if off > 0.0 => {
            let d = (off * scale).round().max(1.0) as i32;
            format!(":shadowcolor={}:shadowx={d}:shadowy={d}", drawtext_color(&o.shadow_color, 0.6))
        }
        _ => String::new(),
    };

    let textfile = escape_filter_path(text_path);
    let mut filters: Vec<String> = Vec::new();

    // ---- Lớp accent (vẽ TRƯỚC để chữ chính đè lên) ----
    if let Some(acc) = &o.accent_layer {
        let dx = (acc.dx * scale).round() as i32;
        let dy = (acc.dy * scale).round() as i32;
        let mut fa = format!("drawtext=textfile='{textfile}'");
        fa.push_str(&font_opt);
        let _ = write!(fa, ":fontsize={size}:fontcolor={}:expansion=none", drawtext_color(&acc.color, 1.0));
        let _ = write!(
            fa,
            ":x='(w-text_w)/2{}':y='{}{shift}'",
            signed(dx),
            y_expr(item.position, margin, dy)
        );
        fa.push_str(&enable_opt);
        fa.push_str(&alpha_opt);
        filters.push(fa);
    }

    // ---- Chữ chính ----
    let mut f = format!("drawtext=textfile='{textfile}'");
    f.push_str(&font_opt);
    let _ = write!(f, ":fontsize={size}:fontcolor={}:expansion=none", drawtext_color(&o.color, 1.0));
    if o.border_w > 0 {
        let bw = (o.border_w as f64 * scale).round().max(1.0) as u32;
        let _ = write!(f, ":borderw={bw}:bordercolor={}", drawtext_color(&o.border_color, 1.0));
    }
    f.push_str(&box_opt);
    f.push_str(&shadow_opt);
    let _ = write!(f, ":x='(w-text_w)/2':y='{}{shift}'", y_expr(item.position, margin, 0));
    f.push_str(&enable_opt);
    f.push_str(&alpha_opt);
    filters.push(f);
    Some(filters.join(","))
}
