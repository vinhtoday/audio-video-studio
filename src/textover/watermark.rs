//! Watermark chữ + logo: toạ độ né vùng chiếm chỗ,
//! `build_watermark_text_filter`, `LogoOverlay` và `build_watermark_logo`
//! (nguyên văn từ `textover.rs`).


use std::fmt::Write as _;
use std::path::{Path};

use super::{
    FrameCtx,
    Reserves,
    ResolvedFont,
    WatermarkOptions,
    WmPosition,
    drawtext_color,
    escape_filter_path,
};

// ---------------------------------------------------------------------------
// Watermark chữ
// ---------------------------------------------------------------------------

/// Build filter `drawtext` cho watermark tên kênh (nội dung qua textfile).
///
/// M2 `time_offset` (giây): mốc dịch đồng hồ của watermark di chuyển khi chia
/// phần với "video nền nối tiếp" — nhịp đổi góc theo `mod(t/p, 4)` của TOÀN
/// BỘ audio (t = giây trong phần + offset = s_k) thay vì chạy lại từ 0 mỗi
/// phần. 0 = biểu thức giữ nguyên hệt cũ (phần 1 / không chia).
#[allow(clippy::too_many_arguments)]
pub fn build_watermark_text_filter(
    w: &WatermarkOptions,
    text_path: &Path,
    font: &ResolvedFont,
    frame: &FrameCtx,
    reserve: Reserves,
    time_offset: f64,
) -> Option<String> {
    if !w.active_text() {
        return None;
    }
    let alpha = (w.opacity_pct as f64 / 100.0).clamp(0.0, 1.0);
    let size = (w.size_px as f64 * frame.scale_factor()).round().max(8.0) as u32;
    let edges = frame.wm_edges(w.margin_px, reserve);

    let mut f = format!("drawtext=textfile='{}'", escape_filter_path(text_path));
    f.push_str(&font.drawtext_options());
    let _ = write!(f, ":fontsize={size}:fontcolor={}", drawtext_color(&w.color, alpha));
    if w.border_w > 0 {
        let bw = (w.border_w as f64 * frame.scale_factor()).round().max(1.0) as u32;
        let _ = write!(f, ":borderw={bw}:bordercolor={}", drawtext_color(&w.border_color, alpha));
    }
    if w.shadow {
        let d = (2.0 * frame.scale_factor()).round().max(1.0) as i32;
        let _ = write!(f, ":shadowcolor=black@0.6:shadowx={d}:shadowy={d}");
    }
    f.push_str(":expansion=none");

    let (x, y) = wm_xy(edges, w.position, w.moving.then_some(w.move_every_sec).filter(|p| *p > 0), false, time_offset);
    let _ = write!(f, ":x='{x}':y='{y}'");
    Some(f)
}

/// Toạ độ (x, y) của watermark — `logo` đổi sang tên biến của overlay
/// (`main_w`/`overlay_w`), chữ dùng `w`/`text_w` của drawtext.
///
/// M2: `time_offset > 0` → đồng hồ của watermark di chuyển là `t + offset`
/// (mốc tuyệt đối trên audio) — dùng khi chia phần nối tiếp nền; 0 → `t`
/// thuần (hành vi cũ, giữ golden).
fn wm_xy(
    edges: (f64, f64, f64, f64),
    position: WmPosition,
    moving_every: Option<u32>,
    logo: bool,
    time_offset: f64,
) -> (String, String) {
    let (top, bottom, left, right) = edges;
    let (fw, fh, ow, oh) = if logo { ("main_w", "main_h", "overlay_w", "overlay_h") } else { ("w", "h", "text_w", "text_h") };
    // Số lẻ là px (24.0 → "24"), tránh "204.0" trong biểu thức.
    let px = |v: f64| format!("{}", v.round() as i64);
    let corner = |p: WmPosition| -> (String, String) {
        match p {
            WmPosition::TopLeft => (px(left), px(top)),
            WmPosition::TopRight => (format!("{fw}-{ow}-{}", px(right)), px(top)),
            WmPosition::BottomLeft => (px(left), format!("{fh}-{oh}-{}", px(bottom))),
            WmPosition::BottomRight => (format!("{fw}-{ow}-{}", px(right)), format!("{fh}-{oh}-{}", px(bottom))),
            WmPosition::Center => (format!("({fw}-{ow})/2"), format!("({fh}-{oh})/2")),
        }
    };
    match moving_every {
        // Xoay vòng 4 góc mỗi N giây theo mod(t/N,4) — dấu phẩy an toàn vì
        // biểu thức nằm trong nháy đơn (đã probe PASS). M2: chia phần nối tiếp
        // nền thì đồng hồ là t + offset (mốc tuyệt đối trên audio).
        Some(p) => {
            let clock = if time_offset > 0.0 {
                format!("(t+{})", super::compose::fmt_num(time_offset))
            } else {
                "t".to_string()
            };
            let cycle = format!("mod({clock}/{p},4)");
            let corners = [WmPosition::TopLeft, WmPosition::TopRight, WmPosition::BottomRight, WmPosition::BottomLeft];
            let pick = |v: Vec<String>| {
                let (v0, v1, v2, v3) = (v[0].clone(), v[1].clone(), v[2].clone(), v[3].clone());
                format!("if(lt({cycle},1),{v0},if(lt({cycle},2),{v1},if(lt({cycle},3),{v2},{v3})))")
            };
            (pick(corners.iter().map(|c| corner(*c).0).collect()), pick(corners.iter().map(|c| corner(*c).1).collect()))
        }
        None => corner(position),
    }
}

// ---------------------------------------------------------------------------
// Watermark logo
// ---------------------------------------------------------------------------

/// Watermark logo tách làm 2 phần: `prep` scale/alpha về nhãn `[wm]`, còn
/// toạ độ overlay do `compose_filter_complex` lắp ở stage cuối.
#[derive(Debug, Clone, PartialEq)]
pub struct LogoOverlay {
    pub prep: String,
    pub x: String,
    pub y: String,
}

/// `logo_index` = thứ tự input của file logo trong lệnh ffmpeg (2).
///
/// M2 `time_offset`: xem [`build_watermark_text_filter`] — đồng hồ toàn cục
/// của watermark di chuyển khi chia phần nối tiếp nền.
pub fn build_watermark_logo(
    w: &WatermarkOptions,
    frame: &FrameCtx,
    logo_index: usize,
    reserve: Reserves,
    time_offset: f64,
) -> LogoOverlay {
    let alpha = (w.opacity_pct as f64 / 100.0).clamp(0.0, 1.0);
    let target_w = (frame.width as f64 * w.logo_scale_pct as f64 / 100.0).round().max(16.0) as u32;
    let edges = frame.wm_edges(w.margin_px, reserve);
    let (x, y) = wm_xy(edges, w.position, w.moving.then_some(w.move_every_sec).filter(|p| *p > 0), true, time_offset);
    LogoOverlay {
        prep: format!("[{logo_index}:v]scale={target_w}:-2,format=rgba,colorchannelmixer=aa={alpha:.3}[wm]"),
        x,
        y,
    }
}
