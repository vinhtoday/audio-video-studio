//! Lớp phủ hình ảnh lên video: chữ (drawtext), phụ đề (ASS/libass), watermark
//! chữ + logo, visualizer, thanh tiến độ — ghép tất cả thành một chuỗi
//! `-filter_complex` cho pass cuối.
//!
//! Nguyên tắc:
//! - Mọi hàm builder là **thuần** (không I/O, không spawn) để unit test được
//!   từng tổ hợp. Việc ghi file text/ASS nằm ở `jobs.rs`.
//! - Font được phân giải MỘT lần thành [`ResolvedFont`] (file + family +
//!   metric) rồi truyền vào builder. Bản 0.3 truyền nhầm đường dẫn file CHỮ
//!   làm `fontfile` → font upload bị bỏ qua im lặng.
//! - Mọi kích thước theo px của khung đích, nhân `scale_factor`
//!   (min(W,H)/1080) để chữ đồng đều giữa các tỉ lệ khung; chữ và watermark
//!   né vùng an toàn của nền tảng (safe-zone) lẫn vùng phụ đề/visualizer.
//!
//! Chi tiết escape đã kiểm chứng trên ffmpeg 7.1 thật (scripts/probe_escape.sh):
//! - Nội dung chữ luôn đi qua **`textfile=`** (job ghi file text sạch, đường
//!   dẫn do app sinh) — tránh 2 lớp escape của `text=`.
//! - Biểu thức x/y/enable/alpha bọc trong nháy đơn: dấu phẩy KHÔNG cần escape.
//! - `%` trong text: `expansion=none` tắt mọi expansion → `%` an toàn.

mod compose;
mod escape;
mod font;
mod layout;
mod options;
mod subtitle;
mod text;
mod watermark;

#[cfg(test)]
mod test_support;

#[cfg(test)]
#[allow(clippy::approx_constant)] // 0.318 = số đo font tổng hợp trong test, không phải hằng số toán
mod compose_tests;

#[cfg(test)]
#[allow(clippy::approx_constant)] // 0.318 = số đo font tổng hợp trong test, không phải hằng số toán
mod escape_tests;

#[cfg(test)]
#[allow(clippy::approx_constant)] // 0.318 = số đo font tổng hợp trong test, không phải hằng số toán
mod font_tests;

#[cfg(test)]
#[allow(clippy::approx_constant)] // 0.318 = số đo font tổng hợp trong test, không phải hằng số toán
mod layout_tests;

#[cfg(test)]
#[allow(clippy::approx_constant)] // 0.318 = số đo font tổng hợp trong test, không phải hằng số toán
mod subtitle_tests;

#[cfg(test)]
#[allow(clippy::approx_constant)] // 0.318 = số đo font tổng hợp trong test, không phải hằng số toán
mod text_tests;

#[cfg(test)]
#[allow(clippy::approx_constant)] // 0.318 = số đo font tổng hợp trong test, không phải hằng số toán
mod watermark_tests;

pub use options::{
    TextPosition,
    WmPosition,
    WmKind,
    TextAnimation,
    TextOverlayOptions,
    TextScene,
    SubtitleOptions,
    WatermarkOptions,
};
pub use font::{FontChoice, ResolvedFont, parse_hex_color, drawtext_color};
#[allow(unused_imports)]
pub use options::AccentLayer;
#[allow(unused_imports)]
pub use font::ass_color;
pub use layout::{FrameCtx, Reserves, TextLayout, style_text, wrap_text};
pub use compose::{ProgressSpec, OverlaySpec, compose_filter_complex};
#[cfg(test)]
use compose::fmt_num;
pub use escape::escape_filter_path;
#[allow(unused_imports)]
pub use layout::is_combining;
#[cfg(test)]
use layout::width_em;
use layout::usable_text_width;
pub use text::{TextItem, text_items, build_text_filter};
#[allow(unused_imports)]
pub use text::parse_scene_script;
pub use watermark::{build_watermark_text_filter, build_watermark_logo};
// M3: thẻ tiêu đề từng phần.
pub mod part_title;
#[allow(unused_imports)] // CUE_TITLE_MAX_CHARS/pad_part chỉ dùng trong test + API ngoài
pub use part_title::{
    CardBase, PartCardStage, build_part_card_full, card_text_filter, cue_title, fill_title_vars,
    pad_part, wrap_card_text, CUE_TITLE_MAX_CHARS,
};
#[allow(unused_imports)]
pub use watermark::LogoOverlay;
pub use subtitle::{build_subtitle_filter, subtitle_style};

#[cfg(test)]
use test_support::{build, clean_path, find_font, frame_720p, frame_tiktok, test_font, text_opts};
