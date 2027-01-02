//! Bảng tài nguyên tĩnh: toàn bộ `static/` nhúng vào binary lúc build qua
//! `include_bytes!` — chạy được khi chép file exe sang thư mục khác (không
//! đọc file từ đĩa lúc chạy). Phục vụ ở `/static/<đường_dẫn>` với MIME đúng,
//! `Cache-Control` và `ETag` theo hash fnv1a-64 của nội dung.
//!
//! Kiểm thử `bang_khop_moi_file_trong_static`: bảng phải liệt kê đúng mọi
//! file dưới `static/` — thêm/bớt file mà quên cập nhật bảng là đỏ ngay.

/// Một tài nguyên tĩnh nhúng: đường dẫn (theo `static/…`), nội dung, MIME.
pub struct Asset {
    /// Đường dẫn tương đối trong `static/`, ví dụ `"css/base.css"`.
    pub path: &'static str,
    /// Nội dung nhúng lúc build.
    pub body: &'static [u8],
    /// MIME phục vụ cho `Content-Type`.
    pub mime: &'static str,
}

/// Bảng tài nguyên — đường dẫn tương đối theo `static/`.
pub static ASSETS: &[Asset] = &[
    Asset { path: "index.html", body: include_bytes!("../static/index.html"), mime: "text/html; charset=utf-8" },
    Asset { path: "css/base.css", body: include_bytes!("../static/css/base.css"), mime: "text/css; charset=utf-8" },
    Asset { path: "css/layout.css", body: include_bytes!("../static/css/layout.css"), mime: "text/css; charset=utf-8" },
    Asset { path: "css/components.css", body: include_bytes!("../static/css/components.css"), mime: "text/css; charset=utf-8" },
    Asset { path: "css/theme.css", body: include_bytes!("../static/css/theme.css"), mime: "text/css; charset=utf-8" },
    Asset { path: "css/auto.css", body: include_bytes!("../static/css/auto.css"), mime: "text/css; charset=utf-8" },
    Asset { path: "js/boot.js", body: include_bytes!("../static/js/boot.js"), mime: "text/javascript; charset=utf-8" },
    Asset { path: "js/auto.js", body: include_bytes!("../static/js/auto.js"), mime: "text/javascript; charset=utf-8" },
    Asset { path: "js/auto_rules.js", body: include_bytes!("../static/js/auto_rules.js"), mime: "text/javascript; charset=utf-8" },
    Asset { path: "js/auto_ui.js", body: include_bytes!("../static/js/auto_ui.js"), mime: "text/javascript; charset=utf-8" },
    Asset { path: "js/auto_controls.js", body: include_bytes!("../static/js/auto_controls.js"), mime: "text/javascript; charset=utf-8" },
    Asset { path: "js/api.js", body: include_bytes!("../static/js/api.js"), mime: "text/javascript; charset=utf-8" },
    Asset { path: "js/ui.js", body: include_bytes!("../static/js/ui.js"), mime: "text/javascript; charset=utf-8" },
    Asset { path: "js/state.js", body: include_bytes!("../static/js/state.js"), mime: "text/javascript; charset=utf-8" },
    Asset { path: "js/presets.js", body: include_bytes!("../static/js/presets.js"), mime: "text/javascript; charset=utf-8" },
    Asset { path: "js/split.js", body: include_bytes!("../static/js/split.js"), mime: "text/javascript; charset=utf-8" },
    Asset { path: "js/clips.js", body: include_bytes!("../static/js/clips.js"), mime: "text/javascript; charset=utf-8" },
    Asset { path: "js/trim.js", body: include_bytes!("../static/js/trim.js"), mime: "text/javascript; charset=utf-8" },
    Asset { path: "js/preview.js", body: include_bytes!("../static/js/preview.js"), mime: "text/javascript; charset=utf-8" },
    Asset { path: "js/mix.js", body: include_bytes!("../static/js/mix.js"), mime: "text/javascript; charset=utf-8" },
    Asset { path: "js/templates.js", body: include_bytes!("../static/js/templates.js"), mime: "text/javascript; charset=utf-8" },
    Asset { path: "js/export.js", body: include_bytes!("../static/js/export.js"), mime: "text/javascript; charset=utf-8" },
    Asset { path: "js/progress.js", body: include_bytes!("../static/js/progress.js"), mime: "text/javascript; charset=utf-8" },
    Asset { path: "js/projects_ui.js", body: include_bytes!("../static/js/projects_ui.js"), mime: "text/javascript; charset=utf-8" },
    Asset { path: "js/batch.js", body: include_bytes!("../static/js/batch.js"), mime: "text/javascript; charset=utf-8" },
    Asset { path: "js/queue.js", body: include_bytes!("../static/js/queue.js"), mime: "text/javascript; charset=utf-8" },
    Asset { path: "js/overlay.js", body: include_bytes!("../static/js/overlay.js"), mime: "text/javascript; charset=utf-8" },
    Asset { path: "js/post.js", body: include_bytes!("../static/js/post.js"), mime: "text/javascript; charset=utf-8" },
    Asset { path: "js/fonts.js", body: include_bytes!("../static/js/fonts.js"), mime: "text/javascript; charset=utf-8" },
    Asset { path: "js/library.js", body: include_bytes!("../static/js/library.js"), mime: "text/javascript; charset=utf-8" },
    Asset { path: "js/main.js", body: include_bytes!("../static/js/main.js"), mime: "text/javascript; charset=utf-8" },
    Asset { path: "js/part_title.js", body: include_bytes!("../static/js/part_title.js"), mime: "text/javascript; charset=utf-8" },
    Asset { path: "js/ux.js", body: include_bytes!("../static/js/ux.js"), mime: "text/javascript; charset=utf-8" },
    Asset { path: "favicon.svg", body: include_bytes!("../static/favicon.svg"), mime: "image/svg+xml" },
    Asset { path: "fonts/OFL-BeVietnamPro.txt", body: include_bytes!("../static/fonts/OFL-BeVietnamPro.txt"), mime: "text/plain; charset=utf-8" },
    Asset { path: "fonts/OFL-JetBrainsMono.txt", body: include_bytes!("../static/fonts/OFL-JetBrainsMono.txt"), mime: "text/plain; charset=utf-8" },
    Asset { path: "fonts/be-vietnam-pro-400-latin.woff2", body: include_bytes!("../static/fonts/be-vietnam-pro-400-latin.woff2"), mime: "font/woff2" },
    Asset { path: "fonts/be-vietnam-pro-400-vietnamese.woff2", body: include_bytes!("../static/fonts/be-vietnam-pro-400-vietnamese.woff2"), mime: "font/woff2" },
    Asset { path: "fonts/be-vietnam-pro-600-latin.woff2", body: include_bytes!("../static/fonts/be-vietnam-pro-600-latin.woff2"), mime: "font/woff2" },
    Asset { path: "fonts/be-vietnam-pro-600-vietnamese.woff2", body: include_bytes!("../static/fonts/be-vietnam-pro-600-vietnamese.woff2"), mime: "font/woff2" },
    Asset { path: "fonts/be-vietnam-pro-700-latin.woff2", body: include_bytes!("../static/fonts/be-vietnam-pro-700-latin.woff2"), mime: "font/woff2" },
    Asset { path: "fonts/be-vietnam-pro-700-vietnamese.woff2", body: include_bytes!("../static/fonts/be-vietnam-pro-700-vietnamese.woff2"), mime: "font/woff2" },
    Asset { path: "fonts/be-vietnam-pro-800-latin.woff2", body: include_bytes!("../static/fonts/be-vietnam-pro-800-latin.woff2"), mime: "font/woff2" },
    Asset { path: "fonts/be-vietnam-pro-800-vietnamese.woff2", body: include_bytes!("../static/fonts/be-vietnam-pro-800-vietnamese.woff2"), mime: "font/woff2" },
    Asset { path: "fonts/jetbrains-mono-latin.woff2", body: include_bytes!("../static/fonts/jetbrains-mono-latin.woff2"), mime: "font/woff2" },
    Asset { path: "fonts/jetbrains-mono-vietnamese.woff2", body: include_bytes!("../static/fonts/jetbrains-mono-vietnamese.woff2"), mime: "font/woff2" },
];

/// MIME theo phần mở rộng (cho file thêm vào sau này).
#[cfg_attr(not(test), allow(dead_code))]
pub fn mime_for(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// Tra tài nguyên theo đường dẫn tương đối trong `static/`
/// (`"css/base.css"`) hoặc URL (`"/static/css/base.css"`).
pub fn get(path: &str) -> Option<&'static Asset> {
    let p = path.trim_start_matches("/static/").trim_start_matches('/');
    ASSETS.iter().find(|a| a.path == p)
}

/// ETag fnv1a-64 của nội dung — hex 16 ký tự, đủ ổn cho một bản build.
fn fnv1a(data: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in data {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

/// ETag của tài nguyên (dạng `"…"`), tính MỘT lần rồi nhớ lại.
pub fn etag(asset: &Asset) -> String {
    use std::sync::OnceLock;
    static ETAGS: OnceLock<std::sync::Mutex<std::collections::HashMap<&'static str, String>>> =
        OnceLock::new();
    let map = ETAGS.get_or_init(Default::default);
    if let Ok(guard) = map.lock() {
        if let Some(e) = guard.get(asset.path) {
            return e.clone();
        }
    }
    let e = format!("\"{:016x}\"", fnv1a(asset.body));
    if let Ok(mut guard) = map.lock() {
        guard.insert(asset.path, e.clone());
    }
    e
}

/// Header cache cho tài nguyên tĩnh (nhúng theo bản build → cache được).
pub const CACHE_CONTROL: &str = "public, max-age=300";

/// Trang chủ: nội dung index.html trong bảng (bắt buộc tồn tại lúc build).
pub fn index_html() -> &'static [u8] {
    ASSETS.iter().find(|a| a.path == "index.html").map(|a| a.body).unwrap_or(&[])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn static_dir() -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("static")
    }

    /// Gom mọi file dưới `static/` (đệ quy) thành tập đường dẫn tương đối.
    fn walk(dir: &std::path::Path, base: &std::path::Path, out: &mut Vec<String>) {
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, base, out);
                } else if let Ok(rel) = p.strip_prefix(base) {
                    out.push(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }

    /// Mọi file trong static/ đều có trong bảng (và ngược lại — không ôm
    /// file đã xoá): thêm/bớt file mà quên bảng là test đỏ.
    #[test]
    fn bang_khop_moi_file_trong_static() {
        let mut files = Vec::new();
        walk(&static_dir(), &static_dir(), &mut files);
        files.sort();
        let mut table: Vec<&str> = ASSETS.iter().map(|a| a.path).collect();
        table.sort();
        let table: Vec<String> = table.into_iter().map(str::to_string).collect();
        assert_eq!(
            files, table,
            "danh sách file trong static/ và bảng tài nguyên phải khớp nhau 1-1"
        );
    }

    /// index.html chỉ tham chiếu tới tài nguyên có trong bảng (link/script).
    #[test]
    fn index_html_khong_tham_chieu_file_thieu() {
        let html = String::from_utf8_lossy(index_html()).into_owned();
        let mut refs = Vec::new();
        for pat in ["href=\"", "src=\""] {
            let mut i = 0;
            while let Some(p) = html[i..].find(pat) {
                let rest = &html[i + p + pat.len()..];
                let val = rest.split('"').next().unwrap_or("");
                refs.push(val.to_string());
                i += p + pat.len();
            }
        }
        let bad: Vec<String> = refs
            .iter()
            .filter(|r| r.starts_with("/static/"))
            .filter(|r| get(r).is_none())
            .cloned()
            .collect();
        assert!(bad.is_empty(), "index.html tham chiếu file không có trong bảng: {bad:?}");
    }

    /// import JS + url() CSS đều giải được về file có thật trong bảng.
    #[test]
    fn module_va_css_khong_tham_chieu_file_thieu() {
        let mut bad = Vec::new();
        for a in ASSETS {
            let text = String::from_utf8_lossy(a.body);
            if a.path.ends_with(".js") {
                let dir = std::path::Path::new(a.path).parent().unwrap_or(std::path::Path::new(""));
                let mut i = 0;
                while let Some(p) = text[i..].find("from \"./") {
                    let rest = &text[i + p + 8..];
                    let val = rest.split('"').next().unwrap_or("");
                    let joined = dir.join(val).to_string_lossy().replace('\\', "/");
                    if get(&joined).is_none() {
                        bad.push(format!("{}: import ./{} thiếu", a.path, val));
                    }
                    i += p + 8;
                }
                let mut i = 0;
                while let Some(p) = text[i..].find("import \"./") {
                    let rest = &text[i + p + 10..];
                    let val = rest.split('"').next().unwrap_or("");
                    let dir = std::path::Path::new(a.path).parent().unwrap_or(std::path::Path::new(""));
                    let joined = dir.join(val).to_string_lossy().replace('\\', "/");
                    if get(&joined).is_none() {
                        bad.push(format!("{}: import \"./{}\" thiếu", a.path, val));
                    }
                    i += p + 10;
                }
            }
            if a.path.ends_with(".css") {
                for line in text.lines() {
                    if line.contains("url(") && !line.contains("url(#") {
                        let val = line.split("url(").nth(1).unwrap_or("").split(')').next().unwrap_or("");
                        let val = val.trim_matches(|c| c == '"' || c == '\'');
                        if !val.is_empty() && !val.starts_with("data:") && get(val).is_none() {
                            bad.push(format!("{}: url({val}) thiếu", a.path));
                        }
                    }
                }
            }
        }
        assert!(bad.is_empty(), "tham chiếu thiếu: {bad:?}");
    }

    /// Không còn TODO/console.log dư trong tài nguyên tĩnh.
    #[test]
    fn khong_con_todo_hay_console_log() {
        for a in ASSETS {
            let text = String::from_utf8_lossy(a.body);
            assert!(
                !text.contains("console.log("),
                "{} còn console.log(",
                a.path
            );
            for (i, line) in text.lines().enumerate() {
                assert!(
                    !line.trim_start().starts_with("// TODO"),
                    "{}:{} còn TODO",
                    a.path,
                    i + 1
                );
            }
        }
    }

    /// MIME bảng hợp lệ + etag ổn định + tra cứu theo URL.
    #[test]
    fn mime_etag_va_tra_cuu() {
        assert_eq!(get("/static/js/main.js").unwrap().path, "js/main.js");
        assert_eq!(get("css/base.css").unwrap().mime, "text/css; charset=utf-8");
        assert!(get("js/khong-ton-tai.js").is_none());
        assert!(get("../Cargo.toml").is_none(), "không được thoát ra ngoài static/");
        assert_eq!(mime_for("a.woff2"), "font/woff2");
        let a = get("js/main.js").unwrap();
        assert_eq!(etag(a), etag(a), "etag phải ổn định trong một lần chạy");
        assert!(etag(a).starts_with('"') && etag(a).len() == 18);
        assert!(!index_html().is_empty());
    }
}
