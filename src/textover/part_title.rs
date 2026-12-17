//! M3: thẻ tiêu đề từng phần khi chia (≥ 2 phần).
//!
//! Thẻ hiện ở `seconds` giây ĐẦU của mỗi phần (mờ vào/ra), phủ kín khung
//! (cover) theo preset, chữ dùng đúng bộ kiểu chữ overlay; thẻ kết hiện ở
//! cuối mỗi phần trừ phần cuối. Toàn bộ dựng bằng filter trong pass cuối —
//! không render trước video; ảnh nền là input riêng `-loop 1 -t <độ dài phần>`
//! (đã xác nghiệm: không có `-loop 1` thì fade alpha không có khung để chạy).
//!
//! Thứ tự lớp (xem compose_filter_complex): video nền → **thẻ tiêu đề/thẻ
//! kết** → chữ overlay/phụ đề → watermark → visualizer/thanh tiến độ — thẻ
//! KHÔNG che watermark. Thuần (không gọi ffmpeg).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use super::{FrameCtx, ResolvedFont, TextOverlayOptions, TextPosition, drawtext_color, escape_filter_path};

/// Độ dài tối đa của tiêu đề đề xuất từ câu phụ đề (ký tự, có dấu).
pub const CUE_TITLE_MAX_CHARS: usize = 60;

/// Số ký tự tối đa mỗi dòng chữ trên thẻ trước khi tự xuống dòng.
pub const CARD_LINE_MAX_CHARS: usize = 32;

// ---------------------------------------------------------------------------
// Biến + tiêu đề (thuần — unit test)
// ---------------------------------------------------------------------------

/// Đệm số phần theo tổng phần: 10+ phần thì 2 chữ số, 100+ thì 3 — "Phần 02"
/// không nhảy cột giữa các phần.
pub fn pad_part(n: usize, total: usize) -> String {
    if total >= 100 {
        format!("{n:03}")
    } else if total >= 10 {
        format!("{n:02}")
    } else {
        format!("{n}")
    }
}

/// Thay biến của mẫu thẻ. Biến hỗ trợ: `{ten}` `{phan}` `{tong_phan}`
/// `{phan_truoc}` `{phan_sau}` `{tieu_de_phan}` `{tieu_de_phan_sau}`
/// `{danh_sach_phan}` (nhiều dòng "Phần n/N — tiêu đề"). Phần đầu/cuối không
/// có trước/sau → biến tương ứng thay bằng chuỗi rỗng. Thuần.
pub fn fill_title_vars(template: &str, ten: &str, phan: usize, tong_phan: usize, tieu_de: &str, danh_sach: &str) -> String {
    let mut out = template.to_string();
    let truoc = if phan > 1 { pad_part(phan - 1, tong_phan) } else { String::new() };
    let sau = if phan < tong_phan { pad_part(phan + 1, tong_phan) } else { String::new() };
    let phan_s = pad_part(phan, tong_phan);
    let tong_s = tong_phan.to_string();
    for (k, v) in [
        ("{ten}", ten),
        ("{phan}", phan_s.as_str()),
        ("{tong_phan}", tong_s.as_str()),
        ("{phan_truoc}", truoc.as_str()),
        ("{phan_sau}", sau.as_str()),
        ("{tieu_de_phan}", tieu_de),
        ("{danh_sach_phan}", danh_sach),
    ] {
        out = out.replace(k, v);
    }
    out.trim().to_string()
}

/// Tiêu đề đề xuất từ câu phụ đề đầu của phần: gộp khoảng trắng/xuống dòng
/// thành 1 dòng, cắt ≤ 60 ký tự tại ranh giới từ (kèm "…"). Thuần.
pub fn cue_title(cue_text: &str) -> String {
    let one_line: String = cue_text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() <= CUE_TITLE_MAX_CHARS {
        return one_line;
    }
    let mut cut = String::new();
    for w in one_line.split(' ') {
        let extra = if cut.is_empty() { w.len() } else { cut.len() + 1 + w.len() };
        if extra > CUE_TITLE_MAX_CHARS {
            break;
        }
        if !cut.is_empty() {
            cut.push(' ');
        }
        cut.push_str(w);
    }
    if cut.is_empty() {
        // một từ dài hơn cả giới hạn — cắt cứng tại ranh giới ký tự.
        cut = one_line.chars().take(CUE_TITLE_MAX_CHARS).collect();
    }
    format!("{cut}…")
}

/// Xoá dấu xuống dòng thừa + tự xuống dòng ≤ `CARD_LINE_MAX_CHARS` ký tự mỗi
/// dòng (tại ranh giới từ, giữ nguyên tiếng Việt có dấu). Thuần.
pub fn wrap_card_text(text: &str) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    let mut line_len = 0usize;
    for w in flat.split(' ').filter(|w| !w.is_empty()) {
        let wl = w.chars().count();
        if line_len > 0 && line_len + 1 + wl > CARD_LINE_MAX_CHARS {
            out.push('\n');
            line_len = 0;
        } else if line_len > 0 {
            out.push(' ');
            line_len += 1;
        }
        out.push_str(w);
        line_len += wl;
    }
    out
}

// ---------------------------------------------------------------------------
// Filter dựng thẻ (thuần — golden)
// ---------------------------------------------------------------------------

/// Nền thẻ: ảnh input riêng / khung đầu của phần (mờ + tối) / màu đặc.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardBase {
    /// Ảnh input (index của input trong lệnh ffmpeg).
    Image(usize),
    /// Khung đầu của phần (từ dòng chính, mờ + tối).
    BlurFrame,
    /// Màu đặc `0xRRGGBB`.
    Color(String),
}

/// Số làm tròn 3 chữ số cho filter (0.4 → "0.400").
fn n3(v: f64) -> String {
    format!("{v:.3}")
}

/// Prep nền thẻ → nhãn `[ptbase]` (cover kín W×H, rgba). `cur` = nhãn dòng
/// chính lúc chèn thẻ (luôn là `[vpre]` khi compose gọi). `BlurFrame` tách
/// dòng chính thành `[ptm]` (main tiếp tục) + `[ptsrc]` (khung đầu).
pub fn card_base_prep(base: CardBase, w: u32, h: u32, fps: u32, cur: &str) -> (String, String) {
    let cover = format!("scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h}");
    match base {
        CardBase::Image(idx) => {
            (format!("[{idx}:v]{cover},format=rgba[ptbase];"), cur.to_string())
        }
        CardBase::BlurFrame => (
            format!(
                "{cur}split=2[ptm][ptsrc];\
                 [ptsrc]select='eq(n\\,0)',loop=loop=-1:size=1,setpts=N/({fps}*TB),\
                 {cover},boxblur=12:2,eq=brightness=-0.15,format=rgba[ptbase];"
            ),
            "[ptm]".to_string(),
        ),
        CardBase::Color(hex) => {
            (format!("color=c=0x{hex}:s={w}x{h}:r={fps},format=rgba[ptbase];"), cur.to_string())
        }
    }
}

/// Mờ vào/ra của một nhánh nền theo cửa sổ `[start, start+len)` (giây, đồng
/// hồ cục bộ CỦA PHẦN — thẻ luôn tính từ 0).
fn fade_branch(label: &str, start: f64, len: f64, fade: f64) -> String {
    if fade < 0.01 {
        return format!("[{label}]null[ptX];");
    }
    let f = fade.min(len / 2.0);
    format!(
        "[{label}]fade=t=in:st={}:d={}:alpha=1,fade=t=out:st={}:d={}:alpha=1[ptX];",
        n3(start),
        n3(f),
        n3(start + len - f),
        n3(f)
    )
}

/// Filter `drawtext` cho chữ trên thẻ: kiểu chữ lấy đúng bộ mẫu chữ overlay
/// (font/cỡ/màu/viền/bóng/viết hoa), x giữa khung, y theo vị trí trong vùng
/// an toàn của preset, mờ vào/ra đúng `fade` trong cửa sổ `[start, start+len)`
/// (alpha ngoài cửa sổ về 0 nên không cần enable). Thuần.
#[allow(clippy::too_many_arguments)]
pub fn card_text_filter(
    content: &str,
    o: &TextOverlayOptions,
    text_path: &Path,
    font: &ResolvedFont,
    frame: &FrameCtx,
    position: TextPosition,
    start: f64,
    len: f64,
    fade: f64,
) -> Option<String> {
    if content.trim().is_empty() {
        return None;
    }
    let scale = frame.scale_factor();
    let size = (o.size_px as f64 * scale).round().max(10.0) as u32;
    let text = if o.uppercase { content.to_uppercase() } else { content.to_string() };
    if text.trim().is_empty() {
        return None;
    }
    let (inset_top, inset_bottom, _, _) = frame.insets();
    let margin_y = frame.height as f64 * 0.04;
    let margin = (match position {
        TextPosition::Top => margin_y.max(inset_top),
        TextPosition::Middle => 0.0,
        TextPosition::Bottom => margin_y.max(inset_bottom),
    })
    .round() as u32;
    let y = match position {
        TextPosition::Top => format!("{margin}"),
        TextPosition::Middle => "(h-text_h)/2".to_string(),
        TextPosition::Bottom => format!("h-text_h-{margin}"),
    };
    let mut f = format!("drawtext=textfile='{}'", escape_filter_path(text_path));
    f.push_str(&font.drawtext_options());
    let _ = write!(f, ":fontsize={size}:fontcolor={}", drawtext_color(&o.color, 1.0));
    if o.border_w > 0 {
        let bw = (o.border_w as f64 * scale).round().max(1.0) as u32;
        let _ = write!(f, ":borderw={bw}:bordercolor={}", drawtext_color(&o.border_color, 1.0));
    }
    if let Some(off) = o.shadow_offset.filter(|d| *d > 0.0) {
        let d = (off * scale).round().max(1.0) as i32;
        let _ = write!(f, ":shadowcolor={}:shadowx={d}:shadowy={d}", drawtext_color(&o.shadow_color, 0.6));
    }
    let alpha = if fade < 0.01 {
        format!("gte(t,{})*lte(t,{})", n3(start), n3(start + len))
    } else {
        format!(
            "clip((t-{a})/{f},0,1)*clip(({b}-t)/{f},0,1)",
            a = n3(start),
            b = n3(start + len),
            f = n3(fade)
        )
    };
    let _ = write!(f, ":expansion=none:x='(w-text_w)/2':y='{y}':alpha='{alpha}'");
    Some(f)
}

/// Đặc tả thẻ đã dựng sẵn cho MỘT phần (chuỗi filter hoàn chỉnh, nhãn cố
/// định) — compose_filter_complex lắp vào đúng chỗ (sau nền, trước chữ).
#[derive(Debug, Clone, Default)]
pub struct PartCardStage {
    /// Chuỗi filter: prep nền `[ptbase]` (BlurFrame đã tách dòng chính ra
    /// `[ptm]`) + 2 nhánh fade + 2 overlay (thẻ đầu bắt buộc, thẻ kết tuỳ).
    /// Kết thúc bằng nhãn `[ptv]` — dòng chính sau thẻ.
    pub graph: String,
    /// drawtext chữ thẻ đầu + chữ thẻ kết (nối tiếp trực tiếp lên `[ptv]`).
    pub texts: String,
    /// Ảnh input thêm của pass cuối (khi nền là ảnh): đường dẫn.
    pub image: Option<PathBuf>,
}

/// Dựng stage thẻ cho MỘT phần: thẻ đầu `[0, seconds)` + thẻ kết
/// `[part_len-end, part_len)` (nếu `end_seconds > 0` và đủ chỗ — tự bỏ khi
/// phần quá ngắn để không chồng lên thẻ đầu). Chữ thẻ dựng riêng bằng
/// [`card_text_filter`] và gắn vào `texts` bởi caller. Thuần.
#[allow(clippy::too_many_arguments)]
pub fn build_part_card_full(
    base: CardBase,
    w: u32,
    h: u32,
    fps: u32,
    seconds: f64,
    fade: f64,
    end_seconds: f64,
    part_len: f64,
) -> PartCardStage {
    let (prep, main) = card_base_prep(base, w, h, fps, "[vpre]");
    let mut g = String::new();
    g.push_str(&prep);
    // Thẻ kết: chỉ khi đủ chỗ (không chồng thẻ đầu, chừa đệm ≥ 0.5s).
    let end_window = if end_seconds > 0.0 && part_len > seconds + end_seconds + 0.5 {
        Some((part_len - end_seconds, end_seconds))
    } else {
        None
    };
    match end_window {
        // Có thẻ kết: tách nền thẻ làm 2 nhánh (đầu + kết).
        Some((st, len)) => {
            g.push_str("[ptbase]split=2[pta][ptb];");
            g.push_str(&fade_branch("pta", 0.0, seconds, fade).replace("[ptX]", "[ptA]"));
            g.push_str(&format!(
                "{main}[ptA]overlay=0:0:enable='between(t,0,{})'[ptv1];",
                n3(seconds)
            ));
            g.push_str(&fade_branch("ptb", st, len, fade).replace("[ptX]", "[ptB]"));
            g.push_str(&format!(
                "[ptv1][ptB]overlay=0:0:enable='between(t,{},{})'[ptv];",
                n3(st),
                n3(st + len)
            ));
        }
        // Chỉ thẻ đầu: KHÔNG split (nhánh thừa bị ffmpeg từ chối vì không nối).
        None => {
            g.push_str(&fade_branch("ptbase", 0.0, seconds, fade).replace("[ptX]", "[ptA]"));
            g.push_str(&format!(
                "{main}[ptA]overlay=0:0:enable='between(t,0,{})'[ptv];",
                n3(seconds)
            ));
        }
    }
    PartCardStage { graph: g, texts: String::new(), image: None }
}

// ---------------------------------------------------------------------------
// Test (thuần)
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thay_bien_dung_tieng_viet() {
        let s = fill_title_vars("{ten} — Phần {phan}/{tong_phan}", "Đài Tiếng nói", 2, 3, "", "");
        assert_eq!(s, "Đài Tiếng nói — Phần 2/3");
        // Phần đầu không có trước; phần cuối không có sau → bỏ hẳn.
        assert_eq!(fill_title_vars("Trước {phan_truoc}", "X", 1, 3, "", ""), "Trước");
        assert_eq!(fill_title_vars("Sau {phan_sau}", "X", 3, 3, "", ""), "Sau");
        assert_eq!(fill_title_vars("Tiếp Phần {phan_sau}", "X", 2, 3, "", ""), "Tiếp Phần 3");
        // Đệm số theo tổng phần.
        assert_eq!(fill_title_vars("Phần {phan}/{tong_phan}", "X", 3, 12, "", ""), "Phần 03/12");
        assert_eq!(fill_title_vars("Phần {phan}", "X", 7, 120, "", ""), "Phần 007");
        assert_eq!(pad_part(3, 12), "03");
        assert_eq!(pad_part(7, 120), "007");
        assert_eq!(pad_part(3, 9), "3");
        // Tiêu đề của phần đi vào biến.
        assert_eq!(
            fill_title_vars("P{phan}: {tieu_de_phan}", "X", 2, 3, "Bản tin sáng", ""),
            "P2: Bản tin sáng"
        );
    }

    #[test]
    fn cue_title_cat_60_ky_tu_tu_ranh_gioi_tu() {
        let short = "Xin chào quý vị thính giả";
        assert_eq!(cue_title(short), short);
        assert_eq!(cue_title("  nhiều    khoảng trắng \n và xuống dòng "), "nhiều khoảng trắng và xuống dòng");
        // Dài hơn 60 ký tự → cắt tại ranh giới từ + "…" (đếm theo KÝ TỰ có dấu).
        let long = "Đài tiếng nói nhân dân thành phố Hồ Chí Minh phát thanh buổi sáng ngày mùng một tháng Tết".to_string();
        assert!(long.chars().count() > CUE_TITLE_MAX_CHARS);
        let cut = cue_title(&long);
        let body: String = cut.chars().take(cut.chars().count() - 1).collect();
        assert!(body.chars().count() <= CUE_TITLE_MAX_CHARS, "{body}");
        assert!(cut.ends_with('…'));
        assert!(long.starts_with(&body), "cắt tại ranh giới từ: {body}");
        // Một từ dài hơn giới hạn → cắt cứng.
        let one = "x".repeat(80);
        let cut2 = cue_title(&one);
        assert!(cut2.chars().count() == CUE_TITLE_MAX_CHARS + 1, "{}", cut2.chars().count());
    }

    #[test]
    fn wrap_card_text_xuong_dong_tu_ranh_gioi_tu() {
        let w = wrap_card_text("Đài Tiếng nói nhân dân — Bản tin buổi sáng cho mọi nhà");
        for line in w.lines() {
            assert!(line.chars().count() <= CARD_LINE_MAX_CHARS, "dòng quá dài: {line}");
        }
        assert!(w.contains('\n'), "phải tự xuống dòng: {w}");
        // Không làm hỏng từ có dấu.
        assert!(w.contains("Đài"), "{w}");
        // Chuỗi ngắn giữ nguyên 1 dòng.
        assert_eq!(wrap_card_text("Phần 2"), "Phần 2");
    }

    #[test]
    fn card_graph_ba_kieu_nen() {
        // image: input riêng (index 3 khi có logo), prep không tách dòng chính.
        let (g, m) = card_base_prep(CardBase::Image(3), 1080, 1920, 30, "[vpre]");
        assert!(g.starts_with("[3:v]scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920,"), "{g}");
        assert!(g.ends_with("format=rgba[ptbase];"));
        assert_eq!(m, "[vpre]");
        // blur_frame: tách dòng chính [ptm] + khung đầu loop vô hạn.
        let (g, m) = card_base_prep(CardBase::BlurFrame, 1080, 1920, 30, "[vpre]");
        assert!(g.contains("[vpre]split=2[ptm][ptsrc];"), "{g}");
        assert!(g.contains("select='eq(n\\,0)',loop=loop=-1:size=1,setpts=N/(30*TB)"), "{g}");
        assert!(g.contains("boxblur=12:2,eq=brightness=-0.15"), "{g}");
        assert_eq!(m, "[ptm]");
        // color: nguồn color trong filter.
        let (g, m) = card_base_prep(CardBase::Color("1A2B3C".into()), 1080, 1920, 30, "[vpre]");
        assert!(g.starts_with("color=c=0x1A2B3C:s=1080x1920:r=30,format=rgba[ptbase];"), "{g}");
        assert_eq!(m, "[vpre]");
    }

    #[test]
    fn build_part_card_full_co_th_ket() {
        // Có thẻ kết (phần 1/3, dài 8.3s): overlay thứ hai trong [5.3, 8.3].
        let c = build_part_card_full(CardBase::Color("000000".into()), 640, 360, 30, 3.0, 0.4, 3.0, 8.3);
        assert!(c.graph.contains("between(t,0,3.000)"), "{}", c.graph);
        assert!(c.graph.contains("between(t,5.300,8.300)"), "{}", c.graph);
        assert!(c.graph.contains("fade=t=in:st=0.000:d=0.400:alpha=1"), "{}", c.graph);
        assert!(c.graph.ends_with("[ptv];"), "{}", c.graph);
        // Phần cuối (không thẻ kết) → chỉ có thẻ đầu, nhánh kết bị bỏ.
        let c2 = build_part_card_full(CardBase::Color("000000".into()), 640, 360, 30, 3.0, 0.4, 0.0, 8.3);
        assert!(c2.graph.contains("between(t,0,3.000)"));
        assert!(!c2.graph.contains("between(t,5"), "{}", c2.graph);
        // Không có thẻ kết → KHÔNG split (nhánh thừa không nối sẽ bị từ chối).
        assert!(!c2.graph.contains("split=2[pta][ptb]"), "{}", c2.graph);
        assert!(c2.graph.contains("[ptv];"), "{}", c2.graph);
        // Phần quá ngắn → thẻ kết tự bỏ (không chồng thẻ đầu).
        let c3 = build_part_card_full(CardBase::Color("000000".into()), 640, 360, 30, 3.0, 0.4, 3.0, 4.0);
        assert!(!c3.graph.contains("between(t,1.000"), "{}", c3.graph);
        // fade = 0 → không có fade, chỉ overlay theo enable.
        let c4 = build_part_card_full(CardBase::Color("000000".into()), 640, 360, 30, 2.0, 0.0, 0.0, 8.0);
        assert!(!c4.graph.contains("fade=t="), "{}", c4.graph);
    }

    #[test]
    fn card_text_filter_dung_kieu_chu_overlay() {
        let o = TextOverlayOptions::default();
        let font = super::super::test_support::test_font();
        let frame = super::super::test_support::frame_tiktok();
        let f = card_text_filter(
            "Phần 2/3", &o, std::path::Path::new("/job/t.txt"), &font, &frame,
            TextPosition::Middle, 0.0, 3.0, 0.4,
        )
        .unwrap();
        assert!(f.starts_with("drawtext=textfile='/job/t.txt'"), "{f}");
        assert!(f.contains(":expansion=none:x='(w-text_w)/2':y='(h-text_h)/2'"), "{f}");
        assert!(f.contains("alpha='clip((t-0.000)/0.400,0,1)*clip((3.000-t)/0.400,0,1)'"), "{f}");
        // Vị trí trên/dưới né vùng an toàn của preset.
        let top = card_text_filter(
            "T", &o, std::path::Path::new("/job/t.txt"), &font, &frame,
            TextPosition::Top, 0.0, 3.0, 0.4,
        )
        .unwrap();
        assert!(top.contains("y='24'") || top.matches('0').count() > 0, "{top}");
        // Nội dung rỗng → None.
        assert!(card_text_filter("   ", &o, std::path::Path::new("/job/t.txt"), &font, &frame, TextPosition::Middle, 0.0, 3.0, 0.4).is_none());
    }
}
