//! Lắp overlay: `ProgressSpec`, `OverlaySpec` và `compose_filter_complex`
//! ghép mọi lớp thành một chuỗi `-filter_complex` (nguyên văn từ
//! `textover.rs`).


use std::fmt::Write as _;

use super::{FrameCtx, PartCardStage, drawtext_color};

// ---------------------------------------------------------------------------
// Kết quả lắp overlay
// ---------------------------------------------------------------------------

/// Thanh tiến độ dưới đáy khung: rãnh tĩnh + thanh màu trượt theo thời gian.
#[derive(Debug, Clone, PartialEq)]
pub struct ProgressSpec {
    /// Bề rộng khung — thanh màu rộng bằng khung, trượt từ phải sang trái.
    pub width: u32,
    pub fps: u32,
    /// Thời lượng phần video (giây).
    pub duration: f64,
    /// C3 bản xem thử: thanh bắt đầu từ mốc này của bài (giây) thay vì từ 0 —
    /// xem thử đoạn giữa bài vẫn thấy thanh đúng vị trí như bản xuất.
    pub offset: f64,
    /// Màu thanh, dạng `0xRRGGBB`.
    pub color: String,
    pub track_y: u32,
    pub track_h: u32,
    pub bar_y: u32,
    pub bar_h: u32,
}

impl ProgressSpec {
    /// Tính hình học cho khung `frame`: rãnh 12px @1080, thanh 8px @1080, nằm
    /// trên vùng an toàn dưới của preset.
    pub fn new(frame: &FrameCtx, duration: f64, color: &str) -> Self {
        let k = frame.scale_factor();
        let track_h = (12.0 * k).round().max(4.0) as u32;
        let bar_h = (8.0 * k).round().max(2.0) as u32;
        let (_, bottom, _, _) = frame.insets();
        let track_y = (frame.height as f64 - bottom - track_h as f64).round().max(0.0) as u32;
        Self {
            width: frame.width,
            fps: frame.fps.max(1),
            duration: duration.max(0.1),
            offset: 0.0,
            color: drawtext_color(color, 1.0),
            track_y,
            track_h,
            bar_y: track_y + (track_h - bar_h) / 2,
            bar_h,
        }
    }

    /// M2: thanh bắt đầu từ mốc `offset` (giây) — dùng khi chia phần với phạm
    /// vi "overall": thanh chạy theo vị trí trên toàn bộ audio, phần k bắt
    /// đầu đúng từ s_k (giống cơ chế bản xem thử đoạn giữa bài).
    pub fn with_offset(mut self, offset: f64) -> Self {
        self.offset = offset.max(0.0);
        self
    }
}

/// Kết quả lắp overlay cho pass cuối.
#[derive(Debug, Clone, Default)]
pub struct OverlaySpec {
    /// Chuỗi filter áp nối tiếp trên luồng video (fit → subtitles → text → wm text).
    pub chain: Vec<String>,
    /// Filter khớp khung đích chèn ĐẦU chuỗi (scale/crop/blur từ chuỗi ghép
    /// sang khung preset) — không label.
    pub pre_scale: Option<String>,
    /// Graph visualizer `[1:a]showwaves…[viz]` + filter `overlay=…` lắp sau.
    pub viz_graph: Option<String>,
    pub viz_overlay: Option<String>,
    /// Thanh tiến độ (stage overlay).
    pub progress: Option<ProgressSpec>,
    /// Watermark logo: `[2:v]scale…[wm]` + toạ độ overlay.
    pub logo_prep: Option<String>,
    pub logo_xy: Option<(String, String)>,
    /// M3: thẻ tiêu đề từng phần — stage chèn SAU nền (pre_scale), TRƯỚC
    /// chữ/phụ đề/watermark (xem compose_filter_complex) nên không che
    /// watermark.
    pub part_card: Option<PartCardStage>,
}

impl OverlaySpec {
    /// Có cần decode + re-encode video trong pass cuối không.
    pub fn has_video_filters(&self) -> bool {
        !self.chain.is_empty()
            || self.pre_scale.as_deref().is_some_and(|p| !p.is_empty())
            || self.viz_overlay.is_some()
            || self.progress.is_some()
            || self.logo_xy.is_some()
            || self.part_card.is_some()
    }

    /// Pass cuối có cần thêm input logo (input thứ 3) không?
    pub fn needs_logo_input(&self) -> bool {
        self.logo_xy.is_some()
    }
}

/// Ghép thành `-filter_complex` hoàn chỉnh. Thứ tự stage: chữ/phụ đề (trong
/// `chain`) → visualizer → thanh tiến độ → logo; stage cuối ghi nhãn `[vout]`.
pub fn compose_filter_complex(spec: &OverlaySpec) -> String {
    let mut g = String::from("[0:v]");
    let mut has_filter = false;
    if let Some(pre) = spec.pre_scale.as_deref().filter(|p| !p.is_empty()) {
        g.push_str(pre);
        has_filter = true;
    }
    // M3: thẻ tiêu đề từng phần — chèn NGAY SAU nền (pre_scale), TRƯỚC chữ
    // overlay/phụ đề: thẻ nằm dưới mọi lớp chữ/hiệu ứng nên KHÔNG che
    // watermark. blur_frame tách dòng chính trong graph của chính nó. Graph
    // của thẻ kết thúc ở nhãn `[ptv]` — nhãn phải được TIÊU THỤ bởi chuỗi
    // filter kế tiếp (chữ thẻ → chain) hoặc bằng `null` trước các stage.
    let mut cur_label: Option<&'static str> = None;
    if let Some(card) = &spec.part_card {
        g.push_str(if has_filter { "[vpre];" } else { "null[vpre];" });
        g.push_str(&card.graph);
        cur_label = Some("[ptv]");
        has_filter = true;
    }
    if let Some(card) = &spec.part_card {
        if !card.texts.is_empty() {
            // Nhãn nối THẲNG vào filter đầu tiên (không có dấu phẩy).
            if let Some(l) = cur_label.take() {
                g.push_str(l);
            }
            g.push_str(&card.texts);
            has_filter = true;
        }
    }
    if !spec.chain.is_empty() {
        if let Some(l) = cur_label.take() {
            g.push_str(l); // nhãn nối thẳng filter đầu của chain
        } else if has_filter {
            g.push(',');
        }
        g.push_str(&spec.chain.join(","));
        has_filter = true;
    }
    let stages = usize::from(spec.viz_overlay.is_some())
        + usize::from(spec.progress.is_some())
        + usize::from(spec.logo_xy.is_some());
    if stages == 0 {
        if let Some(l) = cur_label.take() {
            g.push_str(l);
        }
        g.push_str("[vout]");
        return g;
    }
    match cur_label.take() {
        // Thẻ là stage cuối cùng có filter → nối nhãn bằng null filter.
        Some(l) => g.push_str(&format!("{l}null[v0];")),
        None => g.push_str(if has_filter { "[v0];" } else { "null[v0];" }),
    }

    let mut cur = String::from("v0");
    let mut done = 0usize;
    let next_label = |done: &mut usize| -> String {
        *done += 1;
        if *done == stages { "vout".into() } else { format!("v{done}") }
    };

    if let (Some(graph), Some(ov)) = (spec.viz_graph.as_deref(), spec.viz_overlay.as_deref()) {
        let n = next_label(&mut done);
        g.push_str(graph);
        g.push(';');
        let _ = write!(g, "[{cur}][viz]{ov}[{n}];");
        cur = n;
    }
    if let Some(p) = &spec.progress {
        let n = next_label(&mut done);
        let _ = write!(
            g,
            "[{cur}]drawbox=x=0:y={}:w=iw:h={}:color=black@0.35:t=fill[{cur}d];",
            p.track_y, p.track_h
        );
        let _ = write!(g, "color=c={}:s={}x{}:r={}[pbar];", p.color, p.width, p.bar_h, p.fps);
        // C3: có mốc bắt đầu (bản xem thử đoạn giữa bài) → t tính từ mốc đó.
        let t = if p.offset > 0.0 { format!("(t+{})", fmt_num(p.offset)) } else { "t".to_string() };
        let _ = write!(
            g,
            "[{cur}d][pbar]overlay=x='-{}+{}*{t}/{}':y={}:shortest=0[{n}];",
            p.width,
            p.width,
            fmt_num(p.duration),
            p.bar_y
        );
        cur = n;
    }
    if let (Some(prep), Some((x, y))) = (spec.logo_prep.as_deref(), spec.logo_xy.as_ref()) {
        let n = next_label(&mut done);
        g.push_str(prep);
        g.push(';');
        let _ = write!(g, "[{cur}][wm]overlay=x='{x}':y='{y}'[{n}]");
    }
    while g.ends_with(';') {
        g.pop();
    }
    g
}

/// Số thập phân gọn: 8 → "8", 7.5 → "7.5" (cho biểu thức filter).
pub(super) fn fmt_num(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 {
        format!("{}", v.round() as i64)
    } else {
        format!("{v:.3}")
    }
}
