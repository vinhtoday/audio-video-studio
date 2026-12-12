//! C4 — "Chế độ ghép": cách xử lý khi có nhiều file audio/video.
//!
//! Toàn bộ hàm ở đây THUẦN (không IO, không async) để unit test dễ; routes.rs
//! gọi [`plan_variants`] sau khi `read_multipart` ghi xong các file input.
//!
//! Ba chế độ:
//! - [`MergeMode::Sequential`] (mặc định, đúng hành vi cũ): mọi audio nối
//!   tiếp thành 1 audio chung, mọi video ghép thành 1 chuỗi → 1 bộ output.
//! - [`MergeMode::AudioPerVideo`] "1 audio × N video": audio (nếu nhiều file
//!   thì nối tiếp như cũ) giữ nguyên cho MỖI video → N bộ output.
//! - [`MergeMode::VideoPerAudio`] "N audio × 1 video (hoặc N video)": mỗi
//!   audio ra 1 bộ output riêng, video ghép cặp theo thứ tự (audio i × video
//!   i; thiếu video thì video lặp vòng).
//!
//! Đặt tên mỗi bộ output: "Tên sản phẩm" chung + số thứ tự `{stt}`, hoặc
//! bảng "tên file nguồn → tên sản phẩm" (CSV/TSV, 1 dòng 1 mục); không khớp
//! thì dùng tên file nguồn đã làm sạch. Có bảng → mỗi bộ dùng đúng TÊN RIÊNG
//! của nó, không thêm `_{stt}`; hai tên sau khi làm sạch mà trùng nhau thì
//! tên đi sau nhận ` (2)`, ` (3)`… (xem [`plan_variants`]).

use std::path::{Path, PathBuf};

use crate::jobs::AudioTrim;

// ---------------------------------------------------------------------------
// Chế độ ghép
// ---------------------------------------------------------------------------

/// Chế độ xử lý nhiều file (`options.merge_mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MergeMode {
    /// Nối tiếp (mặc định): nhiều audio nối thành 1 video.
    #[default]
    Sequential,
    /// 1 audio × N video: mỗi video ghép với cùng audio.
    AudioPerVideo,
    /// N audio × 1 video (hoặc N video): mỗi audio ra 1 video riêng.
    VideoPerAudio,
}

impl MergeMode {
    /// Nhận từ JSON: cả 2 cách đặt tên ngắn/đầy đủ cho dễ nhớ.
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "" | "sequential" | "noi_tiep" => Ok(MergeMode::Sequential),
            "audio_per_video" | "1_audio_n_video" => Ok(MergeMode::AudioPerVideo),
            "video_per_audio" | "n_audio_1_video" => Ok(MergeMode::VideoPerAudio),
            other => Err(format!(
                "Chế độ ghép không hợp lệ \"{other}\" (chỉ nhận: sequential, audio_per_video, video_per_audio)."
            )),
        }
    }

    /// Nhãn tiếng Việt cho UI/log.
    pub fn label(self) -> &'static str {
        match self {
            MergeMode::Sequential => "Nối tiếp",
            MergeMode::AudioPerVideo => "1 audio × N video",
            MergeMode::VideoPerAudio => "N audio × video",
        }
    }
}

// ---------------------------------------------------------------------------
// Bảng "tên file nguồn → tên sản phẩm" (CSV/TSV)
// ---------------------------------------------------------------------------

/// Phân tích bảng đặt tên: mỗi dòng `tên file nguồn<TAB hoặc ,>tên sản phẩm`.
///
/// - Dấu phân cách: dấu phẩy HOẶC tab đầu tiên của dòng (dùng cái nào xuất
///   hiện trước) — dán từ CSV hoặc copy từ bảng tính đều chạy được.
/// - Dòng rỗng bị bỏ qua; hai vế được trim.
/// - Sai dòng: thiếu dấu phân cách, thiếu tên sản phẩm → lỗi kèm số dòng.
/// - Trùng tên file nguồn (2 dòng cùng nguồn) hoặc trùng tên sản phẩm (2
///   nguồn khác nhau ra cùng tên → output sẽ đè nhau) → lỗi kèm số dòng.
pub fn parse_name_table(text: &str) -> Result<Vec<(String, String)>, String> {
    let mut rows: Vec<(String, String)> = Vec::new();
    for (idx, raw) in text.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        // Dấu phân cách = dấu phẩy/tab XUẤT HIỆN TRƯỚC.
        let sep = [',', '\t']
            .iter()
            .filter_map(|c| line.find(*c))
            .min();
        let Some(at) = sep else {
            return Err(format!(
                "Bảng đặt tên dòng {line_no} thiếu dấu phẩy/tab giữa tên file nguồn và tên sản phẩm: \"{line}\"."
            ));
        };
        let (source, product) = line.split_at(at);
        let product = &product[1..]; // bỏ dấu phân cách
        let source = source.trim();
        let product = product.trim();
        if source.is_empty() {
            return Err(format!("Bảng đặt tên dòng {line_no} thiếu tên file nguồn."));
        }
        if product.is_empty() {
            return Err(format!("Bảng đặt tên dòng {line_no} thiếu tên sản phẩm."));
        }
        if let Some((i, _)) = rows.iter().enumerate().find(|(_, (s, _))| s.eq_ignore_ascii_case(source)) {
            return Err(format!(
                "Bảng đặt tên dòng {line_no}: tên file nguồn \"{source}\" đã có ở dòng {}.",
                i + 1
            ));
        }
        if let Some((i, _)) = rows.iter().enumerate().find(|(_, (_, p))| p.eq_ignore_ascii_case(product)) {
            return Err(format!(
                "Bảng đặt tên dòng {line_no}: tên sản phẩm \"{product}\" trùng dòng {} (hai output sẽ trùng tên).",
                i + 1
            ));
        }
        rows.push((source.to_string(), product.to_string()));
    }
    Ok(rows)
}

/// Tên trong bảng khớp tên file nguồn: khớp cả khi bảng ghi có/không đuôi mở
/// rộng (case-insensitive để copy từ Windows không chết).
fn table_lookup<'a>(rows: &'a [(String, String)], file_name: &str) -> Option<&'a str> {
    let base = Path::new(file_name).file_name()?.to_string_lossy().to_string();
    let stem = Path::new(&base).file_stem()?.to_string_lossy().to_string();
    for (s, p) in rows {
        let s = s.trim();
        if s.eq_ignore_ascii_case(&base) || s.eq_ignore_ascii_case(&stem) {
            return Some(p.as_str());
        }
    }
    None
}

/// "Tên sản phẩm" của một biến thể theo bảng + tên chung: khớp bảng → tên của
/// dòng; có bảng mà không khớp → tên file nguồn đã làm sạch; không có bảng →
/// tên chung (nếu có), không có gì → tên file nguồn đã làm sạch.
fn variant_name(
    rows: Option<&[(String, String)]>,
    common: Option<&str>,
    source_file: &str,
    strip: bool,
) -> String {
    if let Some(rows) = rows {
        return match table_lookup(rows, source_file) {
            Some(p) => p.to_string(),
            None => clean_source_name(source_file, strip),
        };
    }
    match common.map(str::trim).filter(|s| !s.is_empty()) {
        Some(c) => c.to_string(),
        None => clean_source_name(source_file, strip),
    }
}

/// Tên file nguồn đã làm sạch (bỏ đường dẫn, bỏ đuôi, sanitize + bỏ dấu nếu
/// `strip`); không làm sạch được → rỗng (rơi về tên mặc định `radio_<preset>`).
pub fn clean_source_name(file: &str, strip: bool) -> String {
    let stem = Path::new(file)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    crate::naming::resolve_stem(&stem, strip).unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Kế hoạch biến thể
// ---------------------------------------------------------------------------

/// Một "biến thể" của job: bộ audio + bộ video + tên sản phẩm + số thứ tự.
/// create_job biến mỗi biến thể thành 1 job trong hàng đợi (chạy song song
/// theo `RVM_MAX_JOBS`, huỷ/thử lại độc lập).
#[derive(Debug, Clone, PartialEq)]
pub struct MergeVariant {
    /// Audio dùng cho biến thể này (nhiều file → nối tiếp như cũ).
    pub audio: Vec<PathBuf>,
    /// Trim đã chiếu lại index theo `audio` của biến thể (index 0-based trên
    /// danh sách con; giữ nguyên `start`/`end`).
    pub audio_trims: Vec<AudioTrim>,
    /// Video dùng cho biến thể này.
    pub videos: Vec<PathBuf>,
    /// "Tên sản phẩm" của biến thể (rỗng → dùng tên mặc định `radio_<preset>`).
    pub ten: String,
    /// Số thứ tự 1-based khi có nhiều biến thể (thẻ `{stt}`).
    pub stt: usize,
    /// `true` khi biến thể mang TÊN RIÊNG đã duy nhất trong job (bảng đặt tên):
    /// tên ghi trong bảng, hoặc tên nguồn đã làm sạch khi không khớp dòng nào.
    /// Khi đó KHÔNG thêm `_{stt}` vào tên file — xem [`MergeVariant::naming_stt`].
    pub ten_rieng: bool,
    /// Tên hiển thị (label) cho hàng đợi: nguồn quyết định biến thể này.
    pub label: String,
}

impl MergeVariant {
    /// Số thứ tự (`{stt}`) cần gắn cho job của biến thể này; `None` = không gắn.
    ///
    /// Không gắn khi biến thể có TÊN RIÊNG (bảng đặt tên — tên đã duy nhất trong
    /// job) và mẫu đặt tên có thẻ `{ten}` nhưng không có `{stt}`: thêm `_{stt}`
    /// lúc đó sẽ làm sai tên người dùng vừa khai trong bảng ("Hè 2026_1"). Mẫu
    /// không có `{ten}` (tên riêng không hiện ra file → cần số để không trùng)
    /// hoặc có `{stt}` (người dùng muốn số thứ tự) → vẫn gắn như cũ.
    pub fn naming_stt(&self, nhieu_bien_the: bool, pattern: Option<&str>) -> Option<usize> {
        let p = pattern.map(str::trim).unwrap_or_default();
        let co_ten = crate::naming::is_default_pattern(pattern) || p.contains("{ten}");
        let giu = !self.ten_rieng || !co_ten || p.contains("{stt}");
        (nhieu_bien_the && giu).then_some(self.stt)
    }
}

/// Dựng danh sách biến thể từ input đã upload. Trả về `(variants, notes)`;
/// lỗi (bảng sai, trùng tên giữa các biến thể) → Err cho create_job trả 400.
///
/// - Sequential: đúng 1 biến thể chứa tất cả (hành vi cũ).
/// - AudioPerVideo: mỗi video 1 biến thể, audio giữ nguyên cho mọi biến thể.
/// - VideoPerAudio: mỗi audio 1 biến thể, video ghép cặp theo thứ tự và lặp
///   vòng khi video ít hơn audio.
#[allow(clippy::too_many_arguments)] // đầu vào của bài toán ghép, mỗi tham số 1 vai trò riêng
pub fn plan_variants(
    mode: MergeMode,
    audios: &[PathBuf],
    audio_names: &[String],
    videos: &[PathBuf],
    video_names: &[String],
    trims: &[AudioTrim],
    common_name: Option<&str>,
    name_table: Option<&str>,
    strip: bool,
) -> Result<(Vec<MergeVariant>, Vec<String>), String> {
    if audios.is_empty() {
        return Err("Cần ít nhất 1 file audio.".into());
    }
    let rows = match name_table.map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) => Some(parse_name_table(t)?),
        None => None,
    };
    // Trim chỉ giữ lại index hợp lệ (giữ nguyên thứ tự theo index).
    let valid_trims = |audio: &[PathBuf]| -> Vec<AudioTrim> {
        let n = audio.len();
        trims
            .iter()
            .filter(|t| t.index < n)
            .cloned()
            .collect()
    };
    // Tên hiển thị của file thứ i: tên gốc người dùng upload (nếu có), không
    // thì tên của đường dẫn server ("input_audio_000" — không đẹp, chỉ là dữ phòng).
    let disp = |names: &[String], paths: &[PathBuf], i: usize| -> String {
        names
            .get(i)
            .cloned()
            .or_else(|| paths.get(i).and_then(|p| p.file_name()).map(|s| s.to_string_lossy().to_string()))
            .unwrap_or_default()
    };

    let mut notes: Vec<String> = Vec::new();
    let mut out: Vec<MergeVariant> = Vec::new();
    match mode {
        MergeMode::Sequential => {
            out.push(MergeVariant {
                audio: audios.to_vec(),
                audio_trims: valid_trims(audios),
                videos: videos.to_vec(),
                ten: common_name.map(str::trim).filter(|s| !s.is_empty()).unwrap_or("").to_string(),
                stt: 1,
                ten_rieng: false,
                label: "Xuất video".into(),
            });
        }
        MergeMode::AudioPerVideo => {
            if videos.len() > 1 && audios.len() > 1 {
                notes.push(format!(
                    "Chế độ 1 audio × N video: {} file audio được nối tiếp thành 1 audio dùng chung cho mọi video.",
                    audios.len()
                ));
            }
            for (j, v) in videos.iter().enumerate() {
                let name_j = disp(video_names, videos, j);
                out.push(MergeVariant {
                    audio: audios.to_vec(),
                    audio_trims: valid_trims(audios),
                    videos: vec![v.clone()],
                    ten: variant_name(rows.as_deref(), common_name, &name_j, strip),
                    stt: j + 1,
                    ten_rieng: false,
                    label: name_j,
                });
            }
        }
        MergeMode::VideoPerAudio => {
            if videos.is_empty() {
                // Chỉ preset "Tách âm thanh" chạy được — để run_job validate.
            } else if audios.len() > videos.len() {
                notes.push(format!(
                    "Chế độ N audio × video: {} audio với {} video — video lặp vòng (audio {} dùng lại video 1).",
                    audios.len(),
                    videos.len(),
                    videos.len() + 1
                ));
            } else if videos.len() > audios.len() {
                notes.push(format!(
                    "Chế độ N audio × video: {} video nhưng chỉ có {} audio — các video dư bị bỏ qua.",
                    videos.len(),
                    audios.len()
                ));
            }
            for (i, a) in audios.iter().enumerate() {
                let video = videos.get(i % videos.len().max(1)).cloned();
                let name_i = disp(audio_names, audios, i);
                out.push(MergeVariant {
                    audio: vec![a.clone()],
                    // Trim đã lọc theo index i → chiếu về index 0 của biến thể.
                    audio_trims: trims
                        .iter()
                        .filter(|t| t.index == i)
                        .map(|t| AudioTrim { index: 0, start: t.start, end: t.end })
                        .collect(),
                    videos: video.into_iter().collect(),
                    ten: variant_name(rows.as_deref(), common_name, &name_i, strip),
                    stt: i + 1,
                    ten_rieng: false,
                    label: name_i,
                });
            }
        }
    }
    // Bảng đặt tên → mỗi biến thể mang TÊN RIÊNG (tên trong bảng, hoặc tên
    // nguồn đã làm sạch khi không khớp dòng nào) nên không cần số thứ tự
    // {stt}. Hai tên sau khi làm sạch mà ra cùng một thân tên file (khác nhau
    // chỉ ở ký tự bị xoá, hoặc tên nguồn trùng tên trong bảng) → tên đi sau
    // nhận " (2)", " (3)"… như quy tắc chống trùng của kho. Tên không làm sạch
    // được (rỗng) → giữ tên mặc định + số thứ tự như cũ.
    if rows.is_some() {
        let than_ten = |s: &str| crate::naming::resolve_stem(s, strip).unwrap_or_default();
        let mut da_dung: Vec<String> = Vec::new();
        for v in &mut out {
            if crate::naming::resolve_stem(&v.ten, strip).is_none() {
                continue;
            }
            let goc = v.ten.clone();
            let mut n = 1;
            while n < 1000 && da_dung.iter().any(|d| *d == than_ten(&v.ten)) {
                n += 1;
                v.ten = format!("{goc} ({n})");
            }
            if n > 1 {
                notes.push(format!(
                    "Tên \"{}\" sau khi làm sạch trùng với tên của một file khác trong lần xuất này → file này đặt thành \"{}\".",
                    goc, v.ten
                ));
            }
            da_dung.push(than_ten(&v.ten));
            v.ten_rieng = true;
        }
    }
    // Lưu ý: hai biến thể CÓ THỂ cùng "Tên sản phẩm" (không bảng + tên chung)
    // — số thứ tự {stt} (luôn gắn khi >1 biến thể) đảm bảo file không trùng tên.
    if out.len() > 1 && rows.is_none() && common_name.map(str::trim).filter(|s| !s.is_empty()).is_some() {
        notes.push(format!(
            "Chế độ {} ra {} bộ output — tên dùng chung \"{}\" phân biệt bằng số thứ tự.",
            mode.label(),
            out.len(),
            common_name.unwrap_or_default().trim()
        ));
    }
    Ok((out, notes))
}

// ---------------------------------------------------------------------------
// Ước tính số file / dung lượng trước khi xuất
// ---------------------------------------------------------------------------

/// Ước tính số file output và dung lượng (thô) trước khi vào hàng đợi — để
/// cảnh báo cho người dùng, KHÔNG dùng để chặn job (trừ giới hạn số file kho).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MergeEstimate {
    /// Số file output ước tính (chưa tính chia phần — chia phần có thể tăng).
    pub files: usize,
    /// Dung lượng ước tính (byte) — đầu vào × số preset video + audio MP3.
    pub bytes: u64,
}

/// `audio_bytes`/`video_bytes`: tổng dung lượng các file input của CẢ job.
/// `video_presets`/`audio_presets`: số preset có video / preset "Tách âm thanh"
/// đang chọn. Ước tính thô (output re-encode ≈ dung lượng input; MP3 ≈ 20%
/// dung lượng audio gốc) — chỉ để cảnh báo, không dùng để chặn.
pub fn estimate(
    variants: &[MergeVariant],
    audio_bytes: u64,
    video_bytes: u64,
    video_presets: usize,
    audio_presets: usize,
) -> MergeEstimate {
    let n = variants.len().max(1);
    let video_out = audio_bytes.saturating_add(video_bytes).saturating_mul(video_presets as u64);
    let audio_out = (audio_bytes / 5).saturating_mul(audio_presets as u64);
    MergeEstimate {
        files: n * (video_presets + audio_presets),
        bytes: video_out.saturating_add(audio_out),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    /// Tên hiển thị theo tên file của đường dẫn (đúng như read_multipart trả về).
    fn names(paths: &[PathBuf]) -> Vec<String> {
        paths
            .iter()
            .map(|x| x.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default())
            .collect()
    }

    #[test]
    fn che_do_parse_va_wire() {
        assert_eq!(MergeMode::parse(""), Ok(MergeMode::Sequential));
        assert_eq!(MergeMode::parse(" sequential "), Ok(MergeMode::Sequential));
        assert_eq!(MergeMode::parse("audio_per_video"), Ok(MergeMode::AudioPerVideo));
        assert_eq!(MergeMode::parse("Video_Per_Audio"), Ok(MergeMode::VideoPerAudio));
        assert!(MergeMode::parse("noi_chuoi").is_err());
        assert_eq!(MergeMode::Sequential.label(), "Nối tiếp");
        assert_eq!(MergeMode::AudioPerVideo.label(), "1 audio × N video");
        assert_eq!(MergeMode::VideoPerAudio.label(), "N audio × video");
    }

    #[test]
    fn bang_csv_tsv_hop_le() {
        let rows = parse_name_table("a.mp4, Kem chống nắng\nb.mp4\tSon dưỡng\n\n  c.mp3 , Sữa rửa mặt  ").unwrap();
        assert_eq!(rows[0], ("a.mp4".into(), "Kem chống nắng".into()));
        assert_eq!(rows[1], ("b.mp4".into(), "Son dưỡng".into()));
        assert_eq!(rows[2], ("c.mp3".into(), "Sữa rửa mặt".into()));
        // Khớp tên nguồn kể cả khi bảng thiếu đuôi / khác hoa-thường.
        assert_eq!(table_lookup(&rows, "a.mp4"), Some("Kem chống nắng"));
        assert_eq!(table_lookup(&rows, "/upload/A.MP4"), Some("Kem chống nắng"));
        // Bảng ghi KHÔNG đuôi → khớp theo stem của file nguồn.
        assert_eq!(table_lookup(&[("b".into(), "Son dưỡng".into())], "b.mp4"), Some("Son dưỡng"));
        assert_eq!(table_lookup(&rows, "zz.mp4"), None);
    }

    #[test]
    fn bang_sai_dong_thong_bao_ro() {
        let e = parse_name_table("a.mp4 Kem chống nắng").unwrap_err();
        assert!(e.contains("dòng 1") && e.contains("thiếu dấu phẩy/tab"), "{e}");
        let e = parse_name_table("a.mp4,").unwrap_err();
        assert!(e.contains("dòng 1") && e.contains("thiếu tên sản phẩm"), "{e}");
        let e = parse_name_table("ok.mp4, Tên 1\nx.mp4, Tên 2\n, Tên 3").unwrap_err();
        assert!(e.contains("dòng 3") && e.contains("thiếu tên file nguồn"), "{e}");
    }

    #[test]
    fn bang_trung_ten_bao_loi() {
        // Trùng tên nguồn.
        let e = parse_name_table("a.mp4, Tên 1\nA.MP4, Tên 2").unwrap_err();
        assert!(e.contains("dòng 2") && e.contains("\"A.MP4\""), "{e}");
        // Hai nguồn khác nhau ra cùng tên sản phẩm.
        let e = parse_name_table("a.mp4, Tên 1\nb.mp4, tên 1").unwrap_err();
        assert!(e.contains("dòng 2") && e.contains("trùng dòng 1"), "{e}");
    }

    #[test]
    fn ghep_cap_video_theo_thu_tu_va_lap_vong() {
        let audios = vec![p("/in/a1.wav"), p("/in/a2.wav"), p("/in/a3.wav")];
        let videos = vec![p("/in/v1.mp4")];
        let (vs, notes) =
            plan_variants(MergeMode::VideoPerAudio, &audios, &names(&audios), &videos, &names(&videos), &[], None, None, false).unwrap();
        assert_eq!(vs.len(), 3, "3 audio → 3 biến thể");
        // Mỗi audio đúng 1 video; thiếu video → lặp video đầu.
        for (i, v) in vs.iter().enumerate() {
            assert_eq!(v.audio, vec![audios[i].clone()]);
            assert_eq!(v.videos, videos, "audio {i} dùng lại video 1");
            assert_eq!(v.stt, i + 1);
        }
        assert!(notes.iter().any(|n| n.contains("lặp vòng")), "{notes:?}");
        // N video → ghép cặp theo thứ tự.
        let videos3 = vec![p("/in/v1.mp4"), p("/in/v2.mp4"), p("/in/v3.mp4")];
        let (vs, _) =
            plan_variants(MergeMode::VideoPerAudio, &audios, &names(&audios), &videos3, &names(&videos3), &[], None, None, false).unwrap();
        assert_eq!(vs[0].videos, vec![p("/in/v1.mp4")]);
        assert_eq!(vs[2].videos, vec![p("/in/v3.mp4")]);
        // Video nhiều hơn audio → video dư bỏ qua + note.
        let videos4 = [videos3.clone(), vec![p("/in/v4.mp4")]].concat();
        let (vs, notes) =
            plan_variants(MergeMode::VideoPerAudio, &audios, &names(&audios), &videos4, &names(&videos4), &[], None, None, false).unwrap();
        assert_eq!(vs.len(), 3);
        assert!(notes.iter().any(|n| n.contains("bị bỏ qua")), "{notes:?}");
    }

    #[test]
    fn mot_audio_n_video() {
        let audios = vec![p("/in/radio.wav")];
        let videos = vec![p("/in/v1.mp4"), p("/in/v2.mp4"), p("/in/v3.mp4")];
        let (vs, _) =
            plan_variants(MergeMode::AudioPerVideo, &audios, &names(&audios), &videos, &names(&videos), &[], Some("Hè sale"), None, false).unwrap();
        assert_eq!(vs.len(), 3, "mỗi video 1 biến thể");
        for (j, v) in vs.iter().enumerate() {
            assert_eq!(v.audio, audios, "audio giữ nguyên cho mọi video");
            assert_eq!(v.videos, vec![videos[j].clone()]);
            assert_eq!(v.ten, "Hè sale", "không bảng → tên chung");
            assert_eq!(v.stt, j + 1);
        }
        // Không tên chung, không bảng → tên từ video.
        let (vs, _) = plan_variants(MergeMode::AudioPerVideo, &audios, &names(&audios), &videos, &names(&videos), &[], None, None, false).unwrap();
        assert_eq!(vs[1].ten, "v2");
        // Nhiều audio → nối tiếp thành 1 audio chung + note.
        let audios2 = vec![p("/in/a1.wav"), p("/in/a2.wav")];
        let (_, notes) =
            plan_variants(MergeMode::AudioPerVideo, &audios2, &names(&audios2), &videos, &names(&videos), &[], None, None, false).unwrap();
        assert!(notes.iter().any(|n| n.contains("nối tiếp")), "{notes:?}");
    }

    #[test]
    fn bang_dat_ten_theo_nguon() {
        let audios = vec![p("/in/tap-1-mua-he.mp3"), p("/in/tap-2-mua-dong.mp3")];
        let videos = vec![p("/in/bg.mp4")];
        let table = "tap-1-mua-he.mp3, Hè 2026\ntap-2-mua-dong.mp3, Đông 2026\n";
        let (vs, _) =
            plan_variants(MergeMode::VideoPerAudio, &audios, &names(&audios), &videos, &names(&videos), &[], Some("Bỏ qua"), Some(table), false)
                .unwrap();
        assert_eq!(vs[0].ten, "Hè 2026");
        assert_eq!(vs[1].ten, "Đông 2026");
        // Không khớp bảng → tên nguồn đã làm sạch.
        let table2 = "khac.mp3, Tên khác";
        let (vs, _) =
            plan_variants(MergeMode::VideoPerAudio, &audios, &names(&audios), &videos, &names(&videos), &[], Some("Chung"), Some(table2), false)
                .unwrap();
        assert_eq!(vs[0].ten, "tap-1-mua-he");
        assert_eq!(vs[1].ten, "tap-2-mua-dong");
    }

    /// Tên file (chưa đuôi) của job sinh ra từ biến thể — đúng các bước
    /// create_job làm: gắn output_name / mẫu / naming_stt rồi gọi name_plan().
    fn ten_file(v: &MergeVariant, pattern: Option<&str>, strip: bool) -> Option<String> {
        let mut o: crate::jobs::JobOptions = serde_json::from_str(r#"{"presets":[{"id":"x_16x9"}]}"#).expect("options");
        o.output_name = (!v.ten.is_empty()).then(|| v.ten.clone());
        o.output_pattern = pattern.map(str::to_string);
        o.output_name_strip = strip;
        o.naming_date = Some("2026-12-03".into());
        o.naming_stt = v.naming_stt(true, pattern);
        o.name_plan().render("x_16x9", false, None, 0)
    }

    #[test]
    fn bang_dat_ten_ten_rieng_khong_them_stt_trung_ten_moi_them_so() {
        let audios = vec![p("/in/a5.wav"), p("/in/a7.wav"), p("/in/a9.wav")];
        let videos = vec![p("/in/v1.mp4")];
        let plan = |table: &str, strip: bool| {
            plan_variants(MergeMode::VideoPerAudio, &audios, &names(&audios), &videos, &names(&videos), &[], None, Some(table), strip)
                .unwrap()
        };
        fn tens(vs: &[MergeVariant]) -> Vec<&str> {
            vs.iter().map(|v| v.ten.as_str()).collect()
        }
        fn files(vs: &[MergeVariant], strip: bool) -> Vec<String> {
            vs.iter().map(|v| ten_file(v, None, strip).unwrap()).collect()
        }

        // 2 dòng có tên riêng + 1 file không có dòng → 2 file đúng tên trong
        // bảng + 1 file theo tên nguồn đã làm sạch; KHÔNG thêm "_1"/"_2"/"_3".
        let (vs, notes) = plan("a5.wav, Hè năm\na7.wav\tĐông 2026\n", false);
        assert_eq!(tens(&vs), vec!["Hè năm", "Đông 2026", "a9"]);
        assert_eq!(files(&vs, false), vec!["Hè năm", "Đông 2026", "a9"]);
        assert!(vs.iter().all(|v| v.ten_rieng), "mọi biến thể có tên riêng");
        assert!(!notes.iter().any(|n| n.contains("trùng")), "không trùng tên thì không có ghi chú trùng tên: {notes:?}");

        // Trùng tên: tên nguồn của file không có dòng trùng tên trong bảng →
        // tên đi sau nhận " (2)" (quy tắc chống trùng của kho).
        let (vs, notes) = plan("a5.wav, a9\na7.wav, Đông 2026\n", false);
        assert_eq!(tens(&vs), vec!["a9", "Đông 2026", "a9 (2)"]);
        assert_eq!(files(&vs, false), vec!["a9", "Đông 2026", "a9 (2)"]);
        assert!(notes.iter().any(|n| n.contains("a9 (2)")), "{notes:?}");
        // Khác nhau chỉ ở ký tự bị XOÁ khi làm sạch ("Hè: năm" → "Hè năm"; ký tự
        // cấm bị xoá chứ không đổi thành khoảng trắng, nên "Hè/năm" → "Hè năm").
        let (vs, notes) = plan("a5.wav, Hè: năm\na7.wav, Hè năm\n", false);
        assert_eq!(tens(&vs), vec!["Hè: năm", "Hè năm (2)", "a9"]);
        assert!(notes.iter().any(|n| n.contains("Hè năm (2)")), "{notes:?}");
        let (vs, notes) = plan("a5.wav, Hè/năm\na7.wav, Hè năm\n", false);
        assert_eq!(tens(&vs), vec!["Hè/năm", "Hè năm", "a9"], "không trùng thì không đổi tên");
        assert!(!notes.iter().any(|n| n.contains("trùng")), "{notes:?}");
        // Bật "bỏ dấu": "Hè", "Hé", "Hẻ" cùng ra "He" → (2), (3).
        let (vs, _) = plan("a5.wav, Hè\na7.wav, Hé\na9.wav, Hẻ", true);
        assert_eq!(tens(&vs), vec!["Hè", "Hé (2)", "Hẻ (3)"]);
        assert_eq!(files(&vs, true), vec!["He", "He-(2)", "He-(3)"]);

        // Mẫu có thẻ {stt} (người dùng muốn số) hoặc không có {ten} (tên riêng
        // không hiện ra file) → vẫn gắn số thứ tự như trước.
        let (vs, _) = plan("a5.wav, Hè năm\na7.wav, Đông 2026\n", false);
        assert_eq!(ten_file(&vs[0], Some("{stt}_{ten}"), false).as_deref(), Some("1_Hè năm"));
        assert_eq!(ten_file(&vs[1], Some("{ten}_{ngay}"), false).as_deref(), Some("Đông 2026_2026-12-03"));
        assert_eq!(ten_file(&vs[1], Some("{ngay}"), false).as_deref(), Some("2026-12-03_2"));
        // Chỉ 1 biến thể → không có số thứ tự (như trước).
        assert_eq!(vs[0].naming_stt(false, None), None);
        // Tên trong bảng không làm sạch được → tên mặc định + số thứ tự như cũ.
        let (vs, _) = plan("a5.wav, ???\na7.wav, Đông 2026\n", false);
        assert!(!vs[0].ten_rieng && vs[1].ten_rieng);
        assert_eq!(vs[0].naming_stt(true, None), Some(1));
        assert!(ten_file(&vs[0], None, false).is_none(), "rỗng → tên mặc định của preset");

        // Không có bảng → giữ nguyên hành vi cũ: tên chung + số thứ tự.
        let (vs, _) = plan_variants(MergeMode::VideoPerAudio, &audios, &names(&audios), &videos, &names(&videos), &[], Some("Hè sale"), None, false).unwrap();
        assert!(vs.iter().all(|v| !v.ten_rieng));
        assert_eq!(files(&vs, false), vec!["Hè sale_1", "Hè sale_2", "Hè sale_3"]);
    }

    #[test]
    fn hai_nguon_cung_ten_phan_biet_bang_stt() {
        // Hai nguồn khác nhau nhưng cùng tên sau làm sạch (không bảng, không
        // tên chung) → cùng "Tên sản phẩm" được CHẤP NHẬN: số thứ tự {stt}
        // đảm bảo 2 file không trùng tên (Ten_1.mp4 / Ten_2.mp4).
        let audios = vec![p("/hop/a/tap 1.wav"), p("/hop/b/tap 1.wav")];
        let videos = vec![p("/in/v.mp4")];
        let (vs, _) =
            plan_variants(MergeMode::VideoPerAudio, &audios, &names(&audios), &videos, &names(&videos), &[], None, None, false).unwrap();
        assert_eq!(vs.len(), 2);
        assert_eq!(vs[0].ten, "tap 1");
        assert_eq!(vs[1].ten, "tap 1");
        assert_ne!(vs[0].stt, vs[1].stt);
        // Có tên chung → mọi biến thể dùng tên chung, stt vẫn phân biệt.
        let (vs, _) =
            plan_variants(MergeMode::VideoPerAudio, &audios, &names(&audios), &videos, &names(&videos), &[], Some("Tên chung"), None, false).unwrap();
        assert_eq!(vs.len(), 2);
        assert_eq!(vs[0].ten, "Tên chung");
        // Bảng sai dòng / trùng tên vẫn bị chặn ở parse_name_table (test riêng).
    }

    #[test]
    fn trim_chieu_lai_theo_bien_the() {
        let audios = vec![p("/in/a1.wav"), p("/in/a2.wav"), p("/in/a3.wav")];
        let videos = vec![p("/in/v.mp4")];
        let trims = vec![
            AudioTrim { index: 0, start: 1.0, end: 5.0 },
            AudioTrim { index: 2, start: 2.0, end: 9.9 },
        ];
        let (vs, _) =
            plan_variants(MergeMode::VideoPerAudio, &audios, &names(&audios), &videos, &names(&videos), &trims, None, None, false).unwrap();
        assert_eq!(vs[0].audio_trims, vec![AudioTrim { index: 0, start: 1.0, end: 5.0 }]);
        assert!(vs[1].audio_trims.is_empty());
        assert_eq!(vs[2].audio_trims, vec![AudioTrim { index: 0, start: 2.0, end: 9.9 }]);
        // Sequential giữ nguyên mọi trim.
        let (vs, _) =
            plan_variants(MergeMode::Sequential, &audios, &names(&audios), &videos, &names(&videos), &trims, None, None, false).unwrap();
        assert_eq!(vs.len(), 1);
        assert_eq!(vs[0].audio_trims.len(), 2);
    }

    #[test]
    fn uoc_tin_so_file_va_bytes() {
        let audios = vec![p("/in/a1.wav"), p("/in/a2.wav"), p("/in/a3.wav")];
        let (vs, _) =
            plan_variants(MergeMode::VideoPerAudio, &audios, &names(&audios), &[p("/in/v.mp4")], &names(&[p("/in/v.mp4")]), &[], None, None, false).unwrap();
        let e = estimate(&vs, 3_000_000, 10_000_000, 2, 1);
        assert_eq!(e.files, 3 * (2 + 1));
        // (audio + video) × 2 preset video + audio/5 × 1 preset MP3 — cùng cấp số liệu.
        assert_eq!(e.bytes, 13_000_000 * 2 + 600_000, "{}", e.bytes);
        // 1 biến thể + không preset → 0.
        let (seq, _) =
            plan_variants(MergeMode::Sequential, &audios, &names(&audios), &[p("/in/v.mp4")], &names(&[p("/in/v.mp4")]), &[], None, None, false).unwrap();
        assert_eq!(estimate(&seq, 100, 100, 0, 0).files, 0);
    }
}
