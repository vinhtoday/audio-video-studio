//! Preset nền tảng (giai đoạn 2): tỷ lệ / độ phân giải / fps / safe-zone /
//! giới hạn thời lượng khi đăng bài.
//!
//! - Danh sách gốc nằm trong hằng số [`PRESET_DEFS`] để dễ sửa.
//! - K2: mỗi preset có thêm (tuỳ chọn, thiếu = không giới hạn) `tiers`
//!   (các mức giới hạn theo loại tài khoản) + `default_tier`,
//!   `recommended_sec` (mức khuyến nghị, mềm), `limit_note` (một câu giải
//!   thích) và `verified_at` (YYYY-MM-DD, `None` = chưa xác minh).
//! - Khi khởi động, [`Registry::load`] gộp thêm override từ file
//!   `presets_config.json` (nếu có) — chỉnh cấu hình mà không cần build lại.
//!   File lỗi (parse, tier lạ, giá trị ngoài khoảng, ngày sai) → cảnh báo rồi
//!   dùng nguyên bảng builtin, KHÔNG áp một nửa file. File được tìm bằng
//!   [`find_config_file`]: thư mục chạy trước, rồi thư mục chứa file exe
//!   (bản phát hành để file mẫu cạnh file chạy).
//! - Giới hạn mà JOB mang theo (`resolve_with_limit`) luôn thắng giá trị
//!   cấu hình: server không đọc lại file lúc chạy job, project.json tự đủ
//!   thông tin và render CLI cho kết quả giống UI.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

/// Trần trên của mọi giá trị giới hạn (một ngày) — K2.
pub const MAX_PRESET_LIMIT_SEC: u64 = 86400;

/// Vùng an toàn (safe-zone): khoảng mép có thể bị UI của app che, tính theo
/// pixel TẠI độ phân giải của preset. Là ước lượng — chỉnh tại [`PRESET_DEFS`]
/// hoặc trong `presets_config.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SafeZone {
    pub top: u32,
    pub bottom: u32,
    pub left: u32,
    pub right: u32,
}

/// Một mức giới hạn (tier) của preset — bản const để khai báo trong mã.
#[derive(Debug, Clone, Copy)]
pub struct TierDef {
    id: &'static str,
    label: &'static str,
    /// 0 = không giới hạn.
    max_sec: u64,
}

/// TikTok: 3 / 5 / 10 / 30 / 60 phút — tuỳ tài khoản.
const TIERS_TIKTOK: &[TierDef] = &[
    TierDef { id: "3m", label: "3 phút", max_sec: 180 },
    TierDef { id: "5m", label: "5 phút", max_sec: 300 },
    TierDef { id: "10m", label: "10 phút", max_sec: 600 },
    TierDef { id: "30m", label: "30 phút", max_sec: 1800 },
    TierDef { id: "60m", label: "60 phút", max_sec: 3600 },
];

/// Facebook / YouTube: theo trạng thái xác minh của kênh YouTube, hoặc Facebook.
const TIERS_FB_YT: &[TierDef] = &[
    TierDef { id: "yt_unverified", label: "YouTube chưa xác minh 15 phút", max_sec: 900 },
    TierDef { id: "yt_verified", label: "YouTube đã xác minh 12 giờ", max_sec: 43200 },
    TierDef { id: "fb_240m", label: "Facebook 240 phút", max_sec: 14400 },
];

/// X: miễn phí 2:20, Premium theo nền tảng.
const TIERS_X: &[TierDef] = &[
    TierDef { id: "free", label: "Miễn phí 2:20", max_sec: 140 },
    TierDef { id: "premium_web", label: "Premium web/iOS 4 giờ", max_sec: 14400 },
    TierDef { id: "premium_android", label: "Premium Android 10 phút", max_sec: 600 },
];

/// Safe-zone dọc 9:16 dùng chung cho các preset Reels / Shorts (tại 1080×1920).
const SAFE_PORTRAIT: Option<SafeZone> =
    Some(SafeZone { top: 140, bottom: 440, left: 40, right: 180 });

/// Bản định nghĩa const của 1 preset (dữ liệu tĩnh, dễ sửa một chỗ).
#[derive(Debug, Clone, Copy)]
pub struct PresetDef {
    pub id: &'static str,
    pub name: &'static str,
    /// Tỷ lệ khung hiển thị trên UI, ví dụ "9:16"; "-" nếu không cố định.
    pub ratio: &'static str,
    /// 0 = không cố định (giữ nguyên gốc / tuỳ chỉnh).
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub note: &'static str,
    pub safe_zone: Option<SafeZone>,
    /// 0 = không giới hạn. Preset có `tiers` thì giá trị này luôn đồng bộ với
    /// tier mặc định (xem `Preset::sync_default_limit`).
    pub max_duration_sec: u32,
    /// K2: các mức giới hạn theo loại tài khoản; rỗng = chỉ một giới hạn.
    pub tiers: &'static [TierDef],
    /// K2: tier mặc định trong `tiers` (None = lấy tier đầu).
    pub default_tier: Option<&'static str>,
    /// K2: mức khuyến nghị (mềm), 0 = không có.
    pub recommended_sec: u32,
    /// K2: một câu giải thích giới hạn; rỗng = không có.
    pub limit_note: &'static str,
    /// K2: ngày xác minh giới hạn (YYYY-MM-DD); None = chưa xác minh.
    pub verified_at: Option<&'static str>,
}

/// Bảng preset gốc. Giữ nguyên thứ tự này trên UI; 9 id cũ luôn đứng đầu
/// (tương thích project.json / template đã lưu), 3 preset mới nối sau.
pub const PRESET_DEFS: &[PresetDef] = &[
    PresetDef {
        id: "tiktok_9x16",
        name: "TikTok / Reels / Shorts",
        ratio: "9:16",
        width: 1080,
        height: 1920,
        fps: 30,
        note: "Video dọc toàn màn hình, feed TikTok / Instagram Reels / YouTube Shorts.",
        // Ước lượng theo UI TikTok: cột nút bên phải, caption + nhạc dưới đáy,
        // thanh tài khoản trên đỉnh.
        safe_zone: Some(SafeZone { top: 140, bottom: 440, left: 40, right: 180 }),
        max_duration_sec: 600,
        tiers: TIERS_TIKTOK,
        default_tier: Some("10m"),
        recommended_sec: 0,
        limit_note: "tuỳ tài khoản, hãy thử tải lên để xác nhận",
        verified_at: None,
    },
    PresetDef {
        id: "fb_feed_4x5",
        name: "Facebook Feed",
        ratio: "4:5",
        width: 1080,
        height: 1350,
        fps: 30,
        note: "Chiếm nhiều diện tích nhất trên newsfeed Facebook.",
        safe_zone: Some(SafeZone { top: 60, bottom: 160, left: 60, right: 60 }),
        max_duration_sec: 0,
        tiers: &[],
        default_tier: None,
        recommended_sec: 0,
        limit_note: "kiểm tra lại theo tài khoản",
        verified_at: None,
    },
    PresetDef {
        id: "fb_yt_16x9",
        name: "Facebook / YouTube",
        ratio: "16:9",
        width: 1920,
        height: 1080,
        fps: 30,
        note: "Khung ngang chuẩn cho YouTube và link video Facebook.",
        safe_zone: None,
        max_duration_sec: 900,
        tiers: TIERS_FB_YT,
        default_tier: Some("yt_unverified"),
        recommended_sec: 0,
        limit_note: "",
        verified_at: None,
    },
    PresetDef {
        id: "ig_feed_1x1",
        name: "Instagram Feed",
        ratio: "1:1",
        width: 1080,
        height: 1080,
        fps: 30,
        note: "Ảnh vuông trên lưới profile Instagram.",
        safe_zone: Some(SafeZone { top: 40, bottom: 140, left: 40, right: 40 }),
        max_duration_sec: 90,
        tiers: &[],
        default_tier: None,
        recommended_sec: 0,
        limit_note: "kiểm tra lại theo tài khoản",
        verified_at: None,
    },
    PresetDef {
        id: "threads_4x5",
        name: "Threads",
        ratio: "4:5",
        width: 1080,
        height: 1350,
        fps: 30,
        note: "Bài video trên Threads.",
        safe_zone: Some(SafeZone { top: 60, bottom: 140, left: 60, right: 60 }),
        max_duration_sec: 300,
        tiers: &[],
        default_tier: None,
        recommended_sec: 0,
        limit_note: "",
        verified_at: None,
    },
    PresetDef {
        id: "x_16x9",
        name: "X (Twitter)",
        ratio: "16:9",
        width: 1280,
        height: 720,
        fps: 30,
        note: "Video trên X dùng khung 16:9 nhẹ hơn để tải nhanh.",
        safe_zone: Some(SafeZone { top: 40, bottom: 80, left: 0, right: 0 }),
        max_duration_sec: 140,
        tiers: TIERS_X,
        default_tier: Some("free"),
        recommended_sec: 0,
        limit_note: "",
        verified_at: None,
    },
    PresetDef {
        id: "original",
        name: "Giữ nguyên gốc",
        ratio: "-",
        width: 0,
        height: 0,
        fps: 30,
        note: "Không co giãn: giữ nguyên độ phân giải video nguồn.",
        safe_zone: None,
        max_duration_sec: 0,
        tiers: &[],
        default_tier: None,
        recommended_sec: 0,
        limit_note: "kiểm tra lại theo tài khoản",
        verified_at: None,
    },
    PresetDef {
        id: "custom",
        name: "Tuỳ chỉnh",
        ratio: "-",
        width: 0,
        height: 0,
        fps: 30,
        note: "Nhập kích thước riêng (W × H, chẵn).",
        safe_zone: None,
        max_duration_sec: 0,
        tiers: &[],
        default_tier: None,
        recommended_sec: 0,
        limit_note: "kiểm tra lại theo tài khoản",
        verified_at: None,
    },
    PresetDef {
        id: "audio_only",
        name: "Tách âm thanh (MP3)",
        ratio: "audio",
        width: 0,
        height: 0,
        fps: 0,
        note: "Xuất MP3 320 kbps từ audio đã ghép (áp dụng âm lượng + fade-out), không kèm video.",
        safe_zone: None,
        max_duration_sec: 0,
        tiers: &[],
        default_tier: None,
        recommended_sec: 0,
        limit_note: "kiểm tra lại theo tài khoản",
        verified_at: None,
    },
    // ----- K2: preset mới, nối sau để không đổi thứ tự id cũ -----
    PresetDef {
        id: "ig_reels_9x16",
        name: "Instagram Reels",
        ratio: "9:16",
        width: 1080,
        height: 1920,
        fps: 30,
        note: "Video dọc Instagram Reels.",
        safe_zone: SAFE_PORTRAIT,
        max_duration_sec: 1200,
        tiers: &[],
        default_tier: None,
        recommended_sec: 180,
        limit_note: "chỉ Reels ≤ 3 phút được đề xuất cho người chưa theo dõi",
        verified_at: None,
    },
    PresetDef {
        id: "yt_shorts_9x16",
        name: "YouTube Shorts",
        ratio: "9:16",
        width: 1080,
        height: 1920,
        fps: 30,
        note: "Video dọc YouTube Shorts (tối đa 3 phút).",
        safe_zone: SAFE_PORTRAIT,
        max_duration_sec: 180,
        tiers: &[],
        default_tier: None,
        recommended_sec: 0,
        limit_note: "",
        verified_at: None,
    },
    PresetDef {
        id: "fb_reels_9x16",
        name: "Facebook Reels",
        ratio: "9:16",
        width: 1080,
        height: 1920,
        fps: 30,
        note: "Video dọc Facebook Reels.",
        safe_zone: SAFE_PORTRAIT,
        max_duration_sec: 0,
        tiers: &[],
        default_tier: None,
        recommended_sec: 0,
        limit_note: "",
        verified_at: None,
    },
];

/// A1: preset đặc biệt "chỉ audio" — output là MP3, không phải video.
/// Mọi nơi rẽ nhánh theo preset đều hỏi hàm này trước.
pub fn is_audio_only(preset_id: &str) -> bool {
    preset_id == "audio_only"
}

/// Một mức giới hạn (tier) của preset — bản runtime (đã gộp config).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresetTier {
    pub id: String,
    /// Tên hiển thị; thiếu trong config thì dùng id.
    #[serde(default)]
    pub label: String,
    /// 0 = không giới hạn.
    pub max_sec: u64,
}

/// Preset tại runtime (đã gộp override từ config, dữ liệu owned để chỉnh sửa).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub ratio: String,
    /// None = không cố định (giữ nguyên gốc / tuỳ chỉnh).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    pub fps: u32,
    pub note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub safe_zone: Option<SafeZone>,
    /// None = không giới hạn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_duration_sec: Option<u64>,
    /// K2: các mức giới hạn theo loại tài khoản; rỗng = một giới hạn duy nhất.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tiers: Vec<PresetTier>,
    /// K2: tier mặc định trong `tiers` (None = tier đầu).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_tier: Option<String>,
    /// K2: mức khuyến nghị (mềm); None = không có.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommended_sec: Option<u64>,
    /// K2: một câu giải thích giới hạn; rỗng = không có.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub limit_note: String,
    /// K2: ngày xác minh giới hạn (YYYY-MM-DD); None = chưa xác minh.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verified_at: Option<String>,
}

impl Preset {
    fn from_def(def: &PresetDef) -> Self {
        let mut p = Self {
            id: def.id.to_string(),
            name: def.name.to_string(),
            ratio: def.ratio.to_string(),
            width: (def.width > 0).then_some(def.width),
            height: (def.height > 0).then_some(def.height),
            fps: def.fps,
            note: def.note.to_string(),
            safe_zone: def.safe_zone,
            max_duration_sec: (def.max_duration_sec > 0).then_some(def.max_duration_sec as u64),
            tiers: def
                .tiers
                .iter()
                .map(|t| PresetTier {
                    id: t.id.to_string(),
                    label: if t.label.is_empty() { t.id.to_string() } else { t.label.to_string() },
                    max_sec: t.max_sec,
                })
                .collect(),
            default_tier: def.default_tier.map(str::to_string),
            recommended_sec: (def.recommended_sec > 0).then_some(def.recommended_sec as u64),
            limit_note: def.limit_note.to_string(),
            verified_at: def.verified_at.map(str::to_string),
        };
        // Có tiers → giới hạn mặc định luôn là tier mặc định (một nguồn sự thật).
        p.sync_default_limit();
        p
    }

    /// Tier đang có hiệu lực: tier mặc định nếu có, không thì tier đầu.
    pub fn active_tier(&self) -> Option<&PresetTier> {
        if self.tiers.is_empty() {
            return None;
        }
        self.tiers
            .iter()
            .find(|t| Some(&t.id) == self.default_tier.as_ref())
            .or_else(|| self.tiers.first())
    }

    /// Đồng bộ `max_duration_sec` theo tier đang có hiệu lực (0 = không giới hạn).
    fn sync_default_limit(&mut self) {
        if let Some(t) = self.active_tier() {
            self.max_duration_sec = (t.max_sec > 0).then_some(t.max_sec);
        }
    }

    /// K2: kiểm tra nhất quán sau khi gộp cấu hình — mọi giá trị trong khoảng
    /// 0–86400 giây, id tier không rỗng/không trùng, tier mặc định phải có
    /// trong danh sách, ngày xác minh dạng YYYY-MM-DD thật.
    fn validate(&self) -> Result<(), String> {
        for n in [self.max_duration_sec, self.recommended_sec].into_iter().flatten() {
            if n > MAX_PRESET_LIMIT_SEC {
                return Err(format!(
                    "preset \"{}\" có giá trị giới hạn {n} > {MAX_PRESET_LIMIT_SEC} giây.",
                    self.id
                ));
            }
        }
        let mut seen = std::collections::BTreeSet::new();
        for t in &self.tiers {
            if t.id.trim().is_empty() {
                return Err(format!("preset \"{}\" có tier thiếu id.", self.id));
            }
            if t.max_sec > MAX_PRESET_LIMIT_SEC {
                return Err(format!(
                    "tier \"{}\" của preset \"{}\" có max_sec {} > {MAX_PRESET_LIMIT_SEC} giây.",
                    t.id, self.id, t.max_sec
                ));
            }
            if !seen.insert(t.id.as_str()) {
                return Err(format!("preset \"{}\" có 2 tier trùng id \"{}\".", self.id, t.id));
            }
        }
        if let Some(d) = &self.default_tier {
            if self.tiers.is_empty() {
                return Err(format!(
                    "preset \"{}\" đặt default_tier nhưng không có tier nào.",
                    self.id
                ));
            }
            if !self.tiers.iter().any(|t| &t.id == d) {
                return Err(format!(
                    "default_tier \"{d}\" không có trong tiers của preset \"{}\".",
                    self.id
                ));
            }
        }
        if let Some(v) = &self.verified_at {
            if !valid_ymd(v) {
                return Err(format!(
                    "verified_at của preset \"{}\" phải dạng YYYY-MM-DD, nhận \"{v}\".",
                    self.id
                ));
            }
        }
        Ok(())
    }
}

/// Ngày dạng YYYY-MM-DD thật (tháng 01–12, ngày 01–31) — cho `verified_at`.
fn valid_ymd(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10 || !s.is_ascii() {
        return false;
    }
    let dig = |a: usize, z: usize| (a..z).all(|i| b[i].is_ascii_digit());
    if !dig(0, 4) || !dig(5, 7) || !dig(8, 10) || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let m = s[5..7].parse::<u32>().unwrap_or(0);
    let d = s[8..10].parse::<u32>().unwrap_or(0);
    (1..=12).contains(&m) && (1..=31).contains(&d)
}

/// Đích render đã chọn của 1 job con (1 preset cụ thể hoá).
#[derive(Debug, Clone, PartialEq)]
pub struct RenderTarget {
    pub preset_id: String,
    /// Tên hiển thị trên UI.
    pub label: String,
    /// None = giữ nguyên kích thước nguồn.
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: u32,
    /// Giới hạn thời lượng output của nền tảng (TikTok 3:00, IG 1:30…).
    /// None = không giới hạn. Pass cuối cắt `-t min(audio, max)`.
    pub max_duration_sec: Option<u64>,
}

/// Gói các preset builtin + override từ file config, chia sẻ cho mọi request.
#[derive(Clone)]
pub struct Registry {
    presets: Arc<Vec<Preset>>,
}

#[derive(Debug, Default, Deserialize)]
struct ConfigFile {
    #[serde(default)]
    presets: std::collections::BTreeMap<String, PresetOverride>,
}

/// Các field `Some` sẽ đè lên preset builtin cùng id; id chưa có thì thêm mới.
#[derive(Debug, Default, Deserialize)]
struct PresetOverride {
    name: Option<String>,
    ratio: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    fps: Option<u32>,
    note: Option<String>,
    safe_zone: Option<SafeZone>,
    /// None = không đổi; Some(None) = bỏ giới hạn; Some(Some(n)) = đặt n.
    max_duration_sec: Option<Option<u64>>,
    /// K2: None = không đổi; Some(None) = xoá tiers; Some(Some(list)) = đặt lại.
    tiers: Option<Option<Vec<PresetTier>>>,
    /// K2: None = không đổi; Some(None) = bỏ chỉ định; Some(Some(id)) = đặt.
    default_tier: Option<Option<String>>,
    /// K2: None = không đổi; Some(None) = bỏ khuyến nghị.
    recommended_sec: Option<Option<u64>>,
    /// K2: một câu giải thích; Some("") = bỏ ghi chú.
    limit_note: Option<String>,
    /// K2: None = không đổi; Some(None) = bỏ ngày xác minh.
    verified_at: Option<Option<String>>,
}

/// Tìm `presets_config.json` để nạp lúc khởi động (C5): thư mục chạy
/// trước (hành vi cũ), rồi thư mục chứa file exe — chép cả thư mục bản
/// phát hành đi nơi khác và chạy từ thư mục khác vẫn đọc được file mẫu
/// đi kèm. None → chỉ dùng preset builtin.
pub fn find_config_file(cwd: &Path, exe_dir: Option<&Path>) -> Option<PathBuf> {
    let mut candidates = vec![cwd.join("presets_config.json")];
    if let Some(exe) = exe_dir {
        let p = exe.join("presets_config.json");
        if !candidates.contains(&p) {
            candidates.push(p);
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

impl Registry {
    /// Danh sách builtin + gộp `presets_config.json` nếu file tồn tại.
    /// File lỗi (đọc/parse/giá trị sai) không làm app chết: log cảnh báo rồi
    /// dùng nguyên bảng builtin — KHÔNG áp một nửa file.
    pub fn load(config_path: Option<&Path>) -> Self {
        let builtin = || -> Vec<Preset> { PRESET_DEFS.iter().map(Preset::from_def).collect() };
        let presets = match config_path {
            None => builtin(),
            Some(path) => match std::fs::read_to_string(path) {
                Ok(text) => match Self::apply_config_text(builtin(), &text) {
                    Ok(v) => v,
                    Err(e) => {
                        tracing::warn!("presets_config.json không hợp lệ, dùng preset mặc định: {e}");
                        builtin()
                    }
                },
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => builtin(),
                Err(e) => {
                    tracing::warn!("Không đọc được {}: {e}", path.display());
                    builtin()
                }
            },
        };

        Self { presets: Arc::new(presets) }
    }

    /// Áp file cấu hình (text JSON) lên một danh sách preset có sẵn — K2.
    /// Lỗi bất kỳ (parse, tier trùng/lạ, giá trị ngoài khoảng, ngày sai) →
    /// Err với lý do; caller dùng nguyên bảng builtin.
    fn apply_config_text(mut presets: Vec<Preset>, text: &str) -> Result<Vec<Preset>, String> {
        let cfg: ConfigFile = serde_json::from_str(text).map_err(|e| e.to_string())?;
        for (id, ov) in cfg.presets {
            apply_override(&mut presets, &id, ov);
        }
        // Label thiếu → hiển thị bằng id (cho tier khai báo trong config).
        for p in &mut presets {
            for t in &mut p.tiers {
                if t.label.trim().is_empty() {
                    t.label = t.id.clone();
                }
            }
        }
        for p in &presets {
            p.validate()?;
        }
        Ok(presets)
    }

    /// Danh sách preset cho UI (giữ thứ tự khai báo).
    pub fn list(&self) -> &[Preset] {
        &self.presets
    }

    pub fn get(&self, id: &str) -> Option<&Preset> {
        self.presets.iter().find(|p| p.id == id)
    }

    /// K2: kiểm tra lựa chọn giới hạn người dùng gửi lên `/api/preset-limits`:
    /// preset phải có; tier (nếu chọn) phải nằm trong tiers của chính preset đó.
    pub fn check_limit_tier(&self, id: &str, tier: Option<&str>) -> Result<(), String> {
        let p = self.get(id).ok_or_else(|| format!("Không biết preset \"{id}\"."))?;
        match tier {
            None => Ok(()),
            Some(t) => {
                if p.tiers.is_empty() {
                    Err(format!("Preset \"{}\" không có mức (tier) nào để chọn.", p.id))
                } else if p.tiers.iter().any(|x| x.id == t) {
                    Ok(())
                } else {
                    Err(format!("Không biết tier \"{t}\" của preset \"{}\".", p.id))
                }
            }
        }
    }

    /// Hoá 1 lựa chọn của người dùng thành đích render — giống
    /// [`Registry::resolve_target`] nhưng cho phép job chốt sẵn giới hạn
    /// (K2): `Some(0)` = không giới hạn, `None` = mặc định của preset.
    /// Server không đọc lại cấu hình lúc chạy job: project.json tự đủ
    /// thông tin, render CLI cho kết quả giống UI.
    pub fn resolve_with_limit(
        &self,
        id: &str,
        custom_width: Option<u32>,
        custom_height: Option<u32>,
        limit: Option<u64>,
    ) -> Result<RenderTarget, String> {
        let preset = self
            .get(id)
            .ok_or_else(|| format!("Không biết preset \"{id}\"."))?;
        let max = match limit {
            Some(0) => None,
            Some(n) => Some(n),
            None => preset.max_duration_sec,
        };

        match id {
            "original" => Ok(RenderTarget {
                preset_id: preset.id.clone(),
                label: preset.name.clone(),
                width: None,
                height: None,
                fps: preset.fps,
                max_duration_sec: max,
            }),
            // A1: tách audio — không có khung hình, đi nhánh render MP3 riêng.
            "audio_only" => Ok(RenderTarget {
                preset_id: preset.id.clone(),
                label: preset.name.clone(),
                width: None,
                height: None,
                fps: 0,
                max_duration_sec: max,
            }),
            "custom" => {
                let w = custom_width
                    .filter(|v| (16..=7680).contains(v))
                    .ok_or("Preset tuỳ chỉnh cần width từ 16 đến 7680.")?;
                let h = custom_height
                    .filter(|v| (16..=7680).contains(v))
                    .ok_or("Preset tuỳ chỉnh cần height từ 16 đến 7680.")?;
                // yuv420p cần kích thước chẵn.
                let (w, h) = (w & !1, h & !1);
                if w < 16 || h < 16 {
                    return Err("Kích thước tuỳ chỉnh quá nhỏ (sau khi làm tròn chẵn).".into());
                }
                Ok(RenderTarget {
                    preset_id: format!("custom_{w}x{h}"),
                    label: format!("Tuỳ chỉnh {w}×{h}"),
                    width: Some(w),
                    height: Some(h),
                    fps: preset.fps,
                    max_duration_sec: max,
                })
            }
            _ => {
                let (w, h) = (preset.width, preset.height);
                let (Some(w), Some(h)) = (w, h) else {
                    return Err(format!("Preset \"{}\" không cố định độ phân giải.", preset.id));
                };
                Ok(RenderTarget {
                    preset_id: preset.id.clone(),
                    label: preset.name.clone(),
                    width: Some(w),
                    height: Some(h),
                    fps: preset.fps,
                    max_duration_sec: max,
                })
            }
        }
    }

    /// Hoá 1 lựa chọn của người dùng thành đích render.
    /// - "original" → giữ nguyên kích thước nguồn.
    /// - "custom" → cần `custom_width`/`custom_height` (16–7680); số lẻ bị làm
    ///   tròn xuống chẵn (trả về trong warning qua label đã sẵn sàng).
    /// - id khác → lấy đúng độ phân giải của preset.
    pub fn resolve_target(
        &self,
        id: &str,
        custom_width: Option<u32>,
        custom_height: Option<u32>,
    ) -> Result<RenderTarget, String> {
        self.resolve_with_limit(id, custom_width, custom_height, None)
    }
}

fn apply_override(presets: &mut Vec<Preset>, id: &str, ov: PresetOverride) {
    if let Some(p) = presets.iter_mut().find(|p| p.id == id) {
        if let Some(v) = ov.name {
            p.name = v;
        }
        if let Some(v) = ov.ratio {
            p.ratio = v;
        }
        if let Some(v) = ov.width {
            p.width = Some(v);
        }
        if let Some(v) = ov.height {
            p.height = Some(v);
        }
        if let Some(v) = ov.fps {
            p.fps = v;
        }
        if let Some(v) = ov.note {
            p.note = v;
        }
        if let Some(v) = ov.safe_zone {
            p.safe_zone = Some(v);
        }
        // K2: tiers — đặt lại cả bảng (Some(Some)) hoặc xoá (Some(None)).
        let tiers_set = match ov.tiers {
            Some(Some(list)) => {
                p.tiers = list;
                p.default_tier = None;
                true
            }
            Some(None) => {
                p.tiers.clear();
                p.default_tier = None;
                true
            }
            None => false,
        };
        if let Some(d) = ov.default_tier.as_ref() {
            p.default_tier = d.clone();
        }
        // Giới hạn phẳng: đã có tiers thì max_duration_sec bị bỏ (lấy theo
        // tier mặc định) để không có 2 nguồn sự thật cùng lúc; không có
        // tiers thì đó là GIỚI HẠN duy nhất (cấu hình phẳng cũ vẫn chạy).
        if let Some(v) = ov.max_duration_sec {
            if tiers_set {
                tracing::warn!("preset \"{id}\": đã đặt tiers nên bỏ qua max_duration_sec phẳng.");
            } else {
                p.max_duration_sec = v;
                p.tiers.clear();
                p.default_tier = None;
            }
        }
        if tiers_set || ov.default_tier.is_some() {
            p.sync_default_limit();
        }
        if let Some(r) = ov.recommended_sec {
            p.recommended_sec = r;
        }
        if let Some(n) = ov.limit_note {
            p.limit_note = n;
        }
        if let Some(v) = ov.verified_at {
            p.verified_at = v;
        }
    } else {
        // Preset mới: bắt buộc có kích thước.
        match (ov.width, ov.height) {
            (Some(w), Some(h)) => {
                let mut p = Preset {
                    id: id.to_string(),
                    name: ov.name.unwrap_or_else(|| id.to_string()),
                    ratio: ov.ratio.unwrap_or_else(|| "-".to_string()),
                    width: Some(w),
                    height: Some(h),
                    fps: ov.fps.unwrap_or(30),
                    note: ov.note.unwrap_or_default(),
                    safe_zone: ov.safe_zone,
                    max_duration_sec: ov.max_duration_sec.flatten(),
                    tiers: ov.tiers.flatten().unwrap_or_default(),
                    default_tier: ov.default_tier.flatten(),
                    recommended_sec: ov.recommended_sec.flatten(),
                    limit_note: ov.limit_note.unwrap_or_default(),
                    verified_at: ov.verified_at.flatten(),
                };
                p.sync_default_limit();
                presets.push(p);
            }
            _ => tracing::warn!("Bỏ qua preset mới \"{id}\" trong config: thiếu width/height."),
        }
    }
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    // ----- C5: tìm presets_config.json cạnh file chạy / cạnh exe -----

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rvm_presets_test_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn config_file_uu_tien_thu_muc_chay() {
        let cwd = tmp("cwd");
        let exe = tmp("exe");
        std::fs::write(cwd.join("presets_config.json"), "{}").unwrap();
        std::fs::write(exe.join("presets_config.json"), "{}").unwrap();
        assert_eq!(find_config_file(&cwd, Some(&exe)), Some(cwd.join("presets_config.json")));
    }

    #[test]
    fn config_file_canh_exe_khi_thu_muc_chay_khong_co() {
        let cwd = tmp("cwd2");
        let exe = tmp("exe2");
        std::fs::write(exe.join("presets_config.json"), "{}").unwrap();
        assert_eq!(find_config_file(&cwd, Some(&exe)), Some(exe.join("presets_config.json")));
    }

    #[test]
    fn config_file_khong_co_tra_ve_none() {
        let cwd = tmp("cwd3");
        let exe = tmp("exe3");
        assert_eq!(find_config_file(&cwd, Some(&exe)), None);
        assert_eq!(find_config_file(&cwd, None), None);
    }

    #[test]
    fn config_file_cung_thu_muc_khong_trung() {
        let d = tmp("same");
        std::fs::write(d.join("presets_config.json"), "{}").unwrap();
        assert_eq!(find_config_file(&d, Some(&d)), Some(d.join("presets_config.json")));
    }

    #[test]
    fn builtin_matches_spec_table() {
        // Bảng yêu cầu giai đoạn 2 — kiểm tra id, tỷ lệ, độ phân giải.
        let expect = [
            ("tiktok_9x16", "9:16", (1080, 1920)),
            ("fb_feed_4x5", "4:5", (1080, 1350)),
            ("fb_yt_16x9", "16:9", (1920, 1080)),
            ("ig_feed_1x1", "1:1", (1080, 1080)),
            ("threads_4x5", "4:5", (1080, 1350)),
            ("x_16x9", "16:9", (1280, 720)),
        ];
        let reg = Registry::load(None);
        for (id, ratio, (w, h)) in expect {
            let p = reg.get(id).unwrap_or_else(|| panic!("thiếu preset {id}"));
            assert_eq!(p.ratio, ratio, "preset {id}");
            assert_eq!((p.width, p.height), (Some(w), Some(h)), "preset {id}");
        }
        assert!(reg.get("original").is_some());
        assert!(reg.get("custom").is_some());
        assert!(reg.get("audio_only").is_some());
    }

    #[test]
    fn audio_only_preset_resolves_without_frame() {
        // A1: "Tách âm thanh" resolve thành target không kích thước, không fps.
        let reg = Registry::load(None);
        let t = reg.resolve_target("audio_only", None, None).unwrap();
        assert_eq!(t.preset_id, "audio_only");
        assert_eq!((t.width, t.height), (None, None));
        assert_eq!(t.fps, 0);
        assert!(is_audio_only(&t.preset_id));
        assert!(!is_audio_only("tiktok_9x16"));
        // Vẫn override được qua config như preset thường.
        assert!(reg.get("audio_only").unwrap().note.contains("MP3"));
    }

    #[test]
    fn ids_unique_and_order_stable() {
        let ids: Vec<&str> = PRESET_DEFS.iter().map(|p| p.id).collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(ids.len(), sorted.len(), "id preset bị trùng");
        // "original" và "custom" luôn có mặt, thứ tự khai báo giữ nguyên.
        assert_eq!(PRESET_DEFS[0].id, "tiktok_9x16");
        assert!(ids.contains(&"original"));
        assert!(ids.contains(&"custom"));
    }

    #[test]
    fn preset_dims_even_for_yuv420p() {
        for p in PRESET_DEFS {
            if p.width > 0 {
                assert_eq!(p.width % 2, 0, "{} width lẻ", p.id);
                assert_eq!(p.height % 2, 0, "{} height lẻ", p.id);
            }
        }
    }

    #[test]
    fn resolve_original_keeps_source_size() {
        let reg = Registry::load(None);
        let t = reg.resolve_target("original", None, None).unwrap();
        assert_eq!((t.width, t.height), (None, None));
        assert_eq!(t.preset_id, "original");
    }

    #[test]
    fn resolve_custom_rounds_down_to_even() {
        let reg = Registry::load(None);
        let t = reg.resolve_target("custom", Some(1081), Some(1921)).unwrap();
        assert_eq!((t.width, t.height), (Some(1080), Some(1920)));
        assert_eq!(t.preset_id, "custom_1080x1920");
    }

    #[test]
    fn resolve_custom_rejects_out_of_range() {
        let reg = Registry::load(None);
        assert!(reg.resolve_target("custom", None, Some(1080)).is_err());
        assert!(reg.resolve_target("custom", Some(10), Some(1080)).is_err());
        assert!(reg.resolve_target("custom", Some(9000), Some(1080)).is_err());
    }

    #[test]
    fn resolve_unknown_preset_fails() {
        let reg = Registry::load(None);
        assert!(reg.resolve_target("khong_ton_tai", None, None).is_err());
    }

    #[test]
    fn config_override_max_duration_and_safe_zone() {
        let dir = std::env::temp_dir().join("rvm_preset_test");
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = dir.join("presets_config.json");
        std::fs::write(
            &cfg,
            r#"{
              "presets": {
                "tiktok_9x16": { "max_duration_sec": 180, "safe_zone": {"top": 100, "bottom": 400, "left": 30, "right": 200} },
                "kenh_rieng_1x1": { "name": "Kênh riêng", "width": 720, "height": 720, "max_duration_sec": 60 }
              }
            }"#,
        )
        .unwrap();

        let reg = Registry::load(Some(&cfg));
        let tiktok = reg.get("tiktok_9x16").unwrap();
        assert_eq!(tiktok.max_duration_sec, Some(180));
        assert_eq!(
            tiktok.safe_zone,
            Some(SafeZone { top: 100, bottom: 400, left: 30, right: 200 })
        );
        // Không đè field khác.
        assert_eq!(tiktok.width, Some(1080));

        let moi = reg.get("kenh_rieng_1x1").unwrap();
        assert_eq!((moi.width, moi.height), (Some(720), Some(720)));
        assert_eq!(moi.max_duration_sec, Some(60));

        let _ = std::fs::remove_file(&cfg);
    }

    #[test]
    fn config_invalid_json_falls_back_to_builtin() {
        let dir = std::env::temp_dir().join("rvm_preset_test_bad");
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = dir.join("presets_config.json");
        std::fs::write(&cfg, "{ khong hop le").unwrap();

        let reg = Registry::load(Some(&cfg));
        assert_eq!(reg.list().len(), PRESET_DEFS.len());
        let _ = std::fs::remove_file(&cfg);
    }

    // ----- K2: schema giới hạn theo cấu hình -----

    fn from_text(text: &str) -> Result<Vec<Preset>, String> {
        Registry::apply_config_text(PRESET_DEFS.iter().map(Preset::from_def).collect(), text)
    }

    #[test]
    fn k2_gia_tri_mac_dinh_theo_yeu_cau() {
        let reg = Registry::load(None);
        // TikTok: 5 tier 3/5/10/30/60 phút, mặc định 10 phút, có ghi chú tài khoản.
        let tiktok = reg.get("tiktok_9x16").unwrap();
        let tier_list: Vec<(&str, u64)> =
            tiktok.tiers.iter().map(|t| (t.id.as_str(), t.max_sec)).collect();
        assert_eq!(
            tier_list,
            vec![("3m", 180), ("5m", 300), ("10m", 600), ("30m", 1800), ("60m", 3600)]
        );
        assert_eq!(tiktok.default_tier.as_deref(), Some("10m"));
        assert_eq!(tiktok.max_duration_sec, Some(600));
        assert_eq!(tiktok.limit_note, "tuỳ tài khoản, hãy thử tải lên để xác nhận");

        // Preset mới: Reels 20 phút / khuyến nghị 3 phút; Shorts 3 phút; FB Reels không giới hạn.
        let reels = reg.get("ig_reels_9x16").unwrap();
        assert_eq!((reels.width, reels.height), (Some(1080), Some(1920)));
        assert_eq!(reels.max_duration_sec, Some(1200));
        assert_eq!(reels.recommended_sec, Some(180));
        assert_eq!(
            reels.limit_note,
            "chỉ Reels ≤ 3 phút được đề xuất cho người chưa theo dõi"
        );
        assert_eq!(reg.get("yt_shorts_9x16").unwrap().max_duration_sec, Some(180));
        assert_eq!(reg.get("fb_reels_9x16").unwrap().max_duration_sec, None);

        // fb_yt_16x9 mặc định "YouTube chưa xác minh 15 phút"; X mặc định "Miễn phí 2:20".
        let fbyt = reg.get("fb_yt_16x9").unwrap();
        assert_eq!(fbyt.default_tier.as_deref(), Some("yt_unverified"));
        assert_eq!(fbyt.max_duration_sec, Some(900));
        let x = reg.get("x_16x9").unwrap();
        assert_eq!(x.default_tier.as_deref(), Some("free"));
        assert_eq!(x.max_duration_sec, Some(140));

        // Threads 5 phút; 9 id preset cũ giữ nguyên thứ tự, 3 preset mới nối sau.
        assert_eq!(reg.get("threads_4x5").unwrap().max_duration_sec, Some(300));
        let ids: Vec<&str> = reg.list().iter().map(|p| p.id.as_str()).collect();
        let old = [
            "tiktok_9x16",
            "fb_feed_4x5",
            "fb_yt_16x9",
            "ig_feed_1x1",
            "threads_4x5",
            "x_16x9",
            "original",
            "custom",
            "audio_only",
        ];
        assert_eq!(&ids[..old.len()], &old[..], "id preset cũ phải giữ nguyên vị trí");

        // verified_at chưa được xác minh ở đâu → None (không bịa ngày).
        assert!(reg.list().iter().all(|p| p.verified_at.is_none()));
    }

    #[test]
    fn k2_thieu_truong_thi_lay_mac_dinh() {
        // Thiếu default_tier → tier đầu là mặc định; thiếu label → dùng id.
        let presets = from_text(
            r#"{"presets": {"x_16x9": {"tiers": [
                {"id": "a", "label": "A", "max_sec": 5},
                {"id": "b", "max_sec": 7}
            ]}}}"#,
        )
        .unwrap();
        let x = presets.iter().find(|p| p.id == "x_16x9").unwrap();
        // Chưa chỉ định default_tier → None (không bịa), tier có hiệu lực = tier đầu.
        assert_eq!(x.default_tier, None);
        assert_eq!(x.active_tier().map(|t| t.id.as_str()), Some("a"));
        assert_eq!(x.max_duration_sec, Some(5), "giới hạn = tier mặc định (tier đầu)");
        assert_eq!(
            x.tiers.iter().map(|t| t.label.as_str()).collect::<Vec<_>>(),
            vec!["A", "b"],
            "label thiếu → dùng id"
        );
    }

    #[test]
    fn k2_tier_la_bi_tu_choi() {
        // default_tier không có trong tiers → cả file bị từ chối, dùng builtin.
        assert!(from_text(r#"{"presets": {"tiktok_9x16": {"default_tier": "khong_co"}}}"#).is_err());
        assert!(
            from_text(
                r#"{"presets": {"tiktok_9x16": {"tiers": [{"id": "x", "max_sec": 100}], "default_tier": "y"}}}"#
            )
            .is_err()
        );
        // id tier trùng nhau cũng bị từ chối.
        assert!(
            from_text(
                r#"{"presets": {"tiktok_9x16": {"tiers": [{"id": "x", "max_sec": 100}, {"id": "x", "max_sec": 200}]}}}"#
            )
            .is_err()
        );
    }

    #[test]
    fn k2_gia_tri_am_hoac_qua_lon_bi_tu_choi() {
        assert!(from_text(r#"{"presets": {"tiktok_9x16": {"max_duration_sec": -5}}}"#).is_err());
        assert!(from_text(r#"{"presets": {"tiktok_9x16": {"recommended_sec": -1}}}"#).is_err());
        assert!(from_text(r#"{"presets": {"tiktok_9x16": {"recommended_sec": 90000}}}"#).is_err());
        assert!(from_text(r#"{"presets": {"tiktok_9x16": {"max_duration_sec": 90000}}}"#).is_err());
        assert!(
            from_text(r#"{"presets": {"tiktok_9x16": {"tiers": [{"id": "x", "max_sec": 90000}]}}}"#)
                .is_err()
        );
        // verified_at phải là ngày YYYY-MM-DD thật.
        assert!(from_text(r#"{"presets": {"tiktok_9x16": {"verified_at": "2026-13-01"}}}"#).is_err());
        assert!(from_text(r#"{"presets": {"tiktok_9x16": {"verified_at": "11/12/2026"}}}"#).is_err());
        assert!(from_text(r#"{"presets": {"tiktok_9x16": {"verified_at": "2026-12-11"}}}"#).is_ok());
    }

    #[test]
    fn k2_gioi_han_phang_khong_tiers_thanh_gioi_han_mac_dinh() {
        // Chỉ set max_duration_sec → đó là giới hạn duy nhất, tiers builtin bị
        // bỏ (cấu hình phẳng cũ vẫn chạy đúng ý).
        let presets = from_text(r#"{"presets": {"tiktok_9x16": {"max_duration_sec": 180}}}"#).unwrap();
        let t = presets.iter().find(|p| p.id == "tiktok_9x16").unwrap();
        assert_eq!(t.max_duration_sec, Some(180));
        assert!(t.tiers.is_empty());
        assert!(t.default_tier.is_none());
    }

    #[test]
    fn k2_preset_moi_co_tiers_va_ghichu() {
        let presets = from_text(
            r#"{"presets": {"kenh_rieng_1x1": {"name": "Kênh riêng", "width": 720, "height": 720,
                "limit_note": "kiểm tra lại theo tài khoản", "max_duration_sec": 60,
                "tiers": [{"id": "m", "label": "Miễn phí", "max_sec": 60}, {"id": "v", "label": "Vip", "max_sec": 600}]}}}"#,
        )
        .unwrap();
        let p = presets.iter().find(|p| p.id == "kenh_rieng_1x1").unwrap();
        assert_eq!(p.limit_note, "kiểm tra lại theo tài khoản");
        assert_eq!(p.tiers.len(), 2);
        // Có tiers → giới hạn mặc định lấy theo tier đầu (chưa chỉ default_tier).
        assert_eq!(p.max_duration_sec, Some(60));
    }

    #[test]
    fn k2_tuong_thich_id_preset_cu() {
        // 9 id builtin cũ vẫn đúng vị trí + resolve như trước (K1).
        let reg = Registry::load(None);
        for id in [
            "tiktok_9x16",
            "fb_feed_4x5",
            "fb_yt_16x9",
            "ig_feed_1x1",
            "threads_4x5",
            "x_16x9",
            "original",
            "custom",
            "audio_only",
        ] {
            assert!(reg.get(id).is_some(), "mất preset cũ {id}");
        }
        let t = reg.resolve_target("tiktok_9x16", None, None).unwrap();
        assert_eq!(t.preset_id, "tiktok_9x16");
        assert_eq!(t.max_duration_sec, Some(600));
        // project.json cũ không có max_duration_sec vẫn resolve đúng mặc định.
        let old = serde_json::from_str::<PresetChoice>(r#"{"id": "x_16x9"}"#).unwrap();
        assert!(old.max_duration_sec.is_none());
        let t2 = reg
            .resolve_with_limit(&old.id, old.custom_width, old.custom_height, old.max_duration_sec)
            .unwrap();
        assert_eq!(t2.max_duration_sec, Some(140));
    }

    #[test]
    fn k2_resolve_theo_gioi_han_job_gui_kem() {
        let reg = Registry::load(None);
        // None → mặc định preset; Some(0) → không giới hạn; Some(n) → n.
        assert_eq!(
            reg.resolve_with_limit("tiktok_9x16", None, None, None).unwrap().max_duration_sec,
            Some(600)
        );
        assert_eq!(
            reg.resolve_with_limit("tiktok_9x16", None, None, Some(0)).unwrap().max_duration_sec,
            None
        );
        assert_eq!(
            reg.resolve_with_limit("tiktok_9x16", None, None, Some(30)).unwrap().max_duration_sec,
            Some(30)
        );
        // Preset không giới hạn vẫn nhận giới hạn job gửi kèm.
        assert_eq!(
            reg.resolve_with_limit("fb_feed_4x5", None, None, Some(90)).unwrap().max_duration_sec,
            Some(90)
        );
        assert_eq!(
            reg.resolve_with_limit("fb_feed_4x5", None, None, None).unwrap().max_duration_sec,
            None
        );
    }

    #[test]
    fn k2_kiem_tra_tier_cua_nguoi_dung() {
        let reg = Registry::load(None);
        assert!(reg.check_limit_tier("tiktok_9x16", Some("60m")).is_ok());
        assert!(reg.check_limit_tier("tiktok_9x16", None).is_ok());
        assert!(reg.check_limit_tier("tiktok_9x16", Some("10p")).is_err());
        assert!(reg.check_limit_tier("fb_feed_4x5", Some("giay")).is_err(), "không có tier");
        assert!(reg.check_limit_tier("khong_co", None).is_err());
    }

    #[test]
    fn k2_serialise_du_cac_truong_moi() {
        // Preset serialise đủ trường mới; object thiếu trường (project cũ) vẫn
        // nạp được nhờ serde default.
        let reg = Registry::load(None);
        let x = serde_json::to_value(reg.get("x_16x9").unwrap()).unwrap();
        assert_eq!(x["tiers"][0]["id"], "free");
        assert_eq!(x["tiers"][0]["max_sec"], 140);
        assert_eq!(x["default_tier"], "free");
        let plain: Preset = serde_json::from_value(serde_json::json!({
            "id": "x",
            "name": "X",
            "ratio": "16:9",
            "fps": 30,
            "note": ""
        }))
        .unwrap();
        assert!(plain.tiers.is_empty());
        assert_eq!(plain.max_duration_sec, None);
        assert_eq!(plain.limit_note, "");
    }

    use crate::jobs::PresetChoice;
}
