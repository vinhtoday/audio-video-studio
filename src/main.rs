//! Radio Video Studio — server local ghép audio radio vào video.
//!
//! Toàn bộ crate không dùng `unsafe`: mọi thao tác file/process đi qua std/tokio.
#![forbid(unsafe_code)]

mod error;
mod ffmpeg;
mod fontconfig;
mod fontinfo;
mod jobs;
mod naming;
mod storage;
mod presets;
mod routes;
mod split;
mod subtitle;
mod templates;
mod textover;
mod visuals;
mod zipwriter;
mod datadir;
mod encoder;
mod preview;
mod merge;
mod project;
mod cli;
mod access;
mod control;
mod bodylimit;
mod asr;
mod assets;
mod asrjob;
mod caption;
mod cues;
mod renderstats;
mod thumb;
mod batch;
/// Lưới an toàn: vector lệnh ffmpeg đã ghi (xem `golden/mod.rs`).
#[cfg(test)]
mod golden;

use encoder::EncoderChoice;
use jobs::JobStore;
use presets::Registry;
use routes::AppState;
use tokio::signal::ctrl_c;
#[cfg(unix)]
use tokio::signal::unix::{signal, SignalKind};

/// Tên hiển thị của app (in ở `--check`, `--version`).
const APP_TITLE: &str = "Radio Video Studio";

/// Tham số dòng lệnh (C5 + 0.8):
/// - `--help` / `-h` — in trợ giúp rồi thoát mã 0 (không khởi động server).
/// - `--version` / `-V` — in phiên bản rồi thoát mã 0.
/// - `--check` — chẩn đoán (ffmpeg, encoder, thư mục dữ liệu…) rồi thoát.
/// - `render` / `validate <project.json>` — CLI headless (xem `cli.rs`).
///
/// Tham số lạ → `Err` kèm gợi ý, caller thoát mã 1 (không khởi động server).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct CliArgs {
    check: bool,
    version: bool,
    help: bool,
}

impl CliArgs {
    /// Đọc tham số; `--help`/`--version` thắng `--check` để không bao giờ
    /// khởi động server khi người dùng chỉ hỏi trợ giúp/phiên bản.
    fn parse_args<S: AsRef<str>>(args: impl IntoIterator<Item = S>) -> Result<Self, String> {
        let mut cli = Self::default();
        for a in args {
            let raw = a.as_ref().trim();
            match raw {
                "--check" => cli.check = true,
                "--version" | "-V" => cli.version = true,
                "--help" | "-h" => cli.help = true,
                _ => return Err(format!("Tham số lạ không hiểu: \"{raw}\"")),
            }
        }
        Ok(cli)
    }
}

/// Trợ giúp in ra stdout (dùng cho `--help`, `-h` và khi tham số lạ).
fn help_text() -> String {
    format!(
        "{APP_TITLE} {} — ghép audio vào video, xuất đa nền tảng.\n\n\
         CÁCH DÙNG:\n\
         \x20 radio-video-merger                 Mở giao diện tại http://127.0.0.1:3000\n\
         \x20 radio-video-merger --check         Chẩn đoán ffmpeg/encoder/thư mục dữ liệu rồi thoát\n\
         \x20 radio-video-merger --version       In phiên bản rồi thoát (tương đương -V)\n\
         \x20 radio-video-merger --help          Trợ giúp này (tương đương -h)\n\
         \x20 radio-video-merger render <project.json> [--out <thư mục>] [--json]\n\
         \x20 radio-video-merger batch <project.json> ... --out <thư mục> [--dry-run] [--fail-fast] [--json]\n\
         \x20 radio-video-merger validate <project.json>\n\n\
         Tham số lạ → thoát mã 1 kèm gợi ý chạy --help.",
        env!("CARGO_PKG_VERSION")
    )
}

/// Cổng nghe (`RVM_PORT`, mặc định 3000; giá trị sai → 3000).
fn listen_port() -> u16 {
    std::env::var("RVM_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(3000)
}

/// Địa chỉ bind (`RVM_HOST`, mặc định loopback 127.0.0.1; giá trị sai → 127.0.0.1).
fn listen_host() -> std::net::IpAddr {
    std::env::var("RVM_HOST")
        .ok()
        .and_then(|h| h.parse().ok())
        .unwrap_or(std::net::IpAddr::from([127, 0, 0, 1]))
}

/// Giá trị biến môi trường kiểu "bật": 1 / true / yes / on (không phân biệt
/// hoa thường, bỏ khoảng trắng thừa). Giá trị khác, kể cả rỗng, = tắt.
fn env_flag_on(value: &str) -> bool {
    matches!(value.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on")
}

/// `RVM_NO_OPEN` bật → không tự mở trình duyệt lúc khởi động (server chạy
/// nền cho script kiểm tra, CI, docker).
fn env_no_open() -> bool {
    std::env::var("RVM_NO_OPEN").is_ok_and(|v| env_flag_on(&v))
}

#[tokio::main]
async fn main() {
    // CLI headless: render / batch / `validate <project.json>` chạy pipeline rồi
    // thoát — không mở server, không mở trình duyệt, không đụng kho video.
    // Nhận biết bằng đối số ĐẦU TIÊN nên mọi tham số khác giữ nguyên hành vi cũ.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if matches!(args.first().map(String::as_str), Some("render" | "batch" | "validate")) {
        std::process::exit(cli::run(&args).await);
    }

    let cli = match CliArgs::parse_args(std::env::args().skip(1)) {
        Ok(cli) => cli,
        Err(msg) => {
            eprintln!("{msg}. Chạy \"radio-video-merger --help\" để xem cách dùng.");
            std::process::exit(1);
        }
    };
    // --help / --version in rồi thoát NGAY, không log, không đụng ffmpeg.
    if cli.help {
        println!("{}", help_text());
        return;
    }
    if cli.version {
        println!("{APP_TITLE} {}", env!("CARGO_PKG_VERSION"));
        return;
    }

    init_tracing(cli.check);

    // Resolve ffmpeg + ffprobe (tự tải nếu máy chưa có), thiếu thì in hướng
    // dẫn cài theo hệ điều hành rồi thoát — làm NGAY lúc khởi động, trước khi
    // nhận request nào.
    if let Err(msg) = ffmpeg::ensure_bins() {
        eprintln!("{msg}");
        write_startup_error_log(&msg);
        std::process::exit(1);
    }

    // C3: dò encoder phần cứng MỘT lần lúc khởi động (`ffmpeg -encoders` + thử
    // encode 1 khung thật với từng encoder) — kết quả cache trong store, mọi
    // job chọn encoder theo danh sách này. Máy không GPU → chỉ còn libx264.
    let encoders = encoder::detect_available(ffmpeg::ffmpeg_bin()).await;
    tracing::info!(
        encoders = %encoders.iter().map(|e| e.name()).collect::<Vec<_>>().join(", "),
        "Encoder video dùng được"
    );

    // Preset: builtin + override từ presets_config.json — tìm ở thư mục chạy
    // rồi cạnh file exe (bản phát hành để file mẫu cạnh file chạy).
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(std::path::Path::to_path_buf));
    let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    let config_path = presets::find_config_file(&cwd, exe_dir.as_deref());
    let registry = Registry::load(config_path.as_deref());
    tracing::info!(
        "Đã nạp {} preset (config: {})",
        registry.list().len(),
        config_path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "không".into())
    );

    // M8: thư mục dữ liệu (RVM_DATA_DIR / tương thích CWD / cạnh exe) — in
    // đường dẫn đang dùng + cảnh báo nếu rơi vào nhánh tương thích ngược.
    let data_dir = datadir::data_dir();

    let store = JobStore::new();
    // A3: giới hạn kho video (settings.json + env override) — gắn vào store
    // để run_job dọn kho sau mỗi job con.
    let settings = storage::SettingsStore::load();
    let store = store.with_encoders(encoders).with_settings(settings.clone());
    // K5: lô dự án (dashboard) — đọc trạng thái đã lưu, dự án dở dang của lần
    // chạy trước hiện là "gián đoạn" và có nút Tiếp tục.
    let batches = batch::BatchRegistry::load(data_dir.join("batches.json"));

    // C5: `--check` — in chẩn đoán rồi thoát, không tạo thư mục / mở trình duyệt.
    if cli.check {
        let state = AppState { store: store.clone(), registry, settings: settings.clone(), batches };
        std::process::exit(run_check(&state, &data_dir).await);
    }

    if let Err(e) = std::fs::create_dir_all(&data_dir) {
        tracing::error!("Không tạo được thư mục dữ liệu ({}): {e}", data_dir.display());
        return;
    }

    // Chuẩn bị thư mục workspace (trong thư mục dữ liệu).
    if let Err(e) = std::fs::create_dir_all(jobs::workspace_dir()) {
        tracing::error!("Không tạo được thư mục workspace ({}): {e}", jobs::workspace_dir().display());
        return;
    }
    // Dọn thư mục job mồ côi từ lần chạy trước bị kill đột ngột.
    jobs::cleanup_orphan_job_dirs();
    // Dọn file mồ côi trong media/ của dự án (lần lưu trước bị tắt giữa chừng:
    // file mới đã chuyển vào nhưng project.json chưa kịp ghi, hoặc file cũ sau
    // khi JSON đã ghi nhưng chưa kịp dọn). Chưa có request nào nên an toàn.
    routes::sweep_staging_dirs(&project::projects_dir());
    routes::sweep_all_projects(&project::projects_dir());

    let state = AppState { store: store.clone(), registry, settings: settings.clone(), batches };
    let app = routes::router(state);

    // A3: dọn kho về dưới giới hạn ngay lúc khởi động (kho có thể phình to
    // từ lần chạy trước); lúc này chưa có job nào chạy nên không cần bảo vệ.
    {
        let s = settings.get().await;
        let res = storage::enforce_library_limits(s, Vec::new()).await;
        if res.deleted > 0 {
            tracing::info!(
                "Dọn kho lúc khởi động: xoá {} file, giải phóng {:.2} GB",
                res.deleted,
                res.freed_bytes as f64 / 1e9
            );
        }
        for w in &res.warnings {
            tracing::warn!("Kho video: {w}");
        }
    }

    // Bind mặc định loopback (an toàn: app local, không lộ ra LAN). Muốn mở
    // ra ngoài (dùng từ máy khác/điện thoại trong mạng), đặt RVM_HOST=0.0.0.0
    // (hoặc IP cụ thể) trước khi chạy.
    let (port, host) = (listen_port(), listen_host());
    let addr = std::net::SocketAddr::from((host, port));
    // F2: bind ra ngoài máy này mà chưa đặt token API thì bất kỳ ai trong mạng
    // cũng tạo/xoá job được — cảnh báo to, không chặn (người dùng có thể chủ ý).
    let access = access::AccessConfig::from_env();
    if !host.is_loopback() && !access.token_required() {
        let banner = "!".repeat(72);
        tracing::warn!(
            "{banner}\nCẢNH BÁO: server đang lắng nghe trên {host} (không phải 127.0.0.1) mà CHƯA đặt \
             token API. Mọi máy trong mạng đều gọi được /api/* (tạo job, xoá file trong kho). \
             Đặt RVM_API_TOKEN=<chuỗi bí mật> rồi khởi động lại để bảo vệ.\n{banner}"
        );
    }
    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(l) => l,
        Err(e) => {
            tracing::error!(
                "Không bind được {addr}: {e}. Cổng {port} có thể đang bị app khác chiếm — \
                 đổi bằng RVM_PORT=<cổng khác> rồi chạy lại."
            );
            return;
        }
    };
    // URL in ra console + tự mở trình duyệt luôn dùng 127.0.0.1 (hoặc giá trị
    // RVM_HOST nếu người dùng tự đặt) — Chrome/Edge trên Windows chặn
    // http://0.0.0.0 với ERR_ADDRESS_INVALID.
    let display_host = if host.is_loopback() {
        "127.0.0.1".to_string()
    } else {
        host.to_string()
    };
    println!("{APP_TITLE} {} đang chạy tại: http://{display_host}:{port}", env!("CARGO_PKG_VERSION"));
    // F2: trạng thái bảo vệ API (không bao giờ in token).
    if access.token_required() {
        println!("API token         : BẬT — /api/* cần Authorization: Bearer <token> (trừ /api/health)");
    }
    if access.cors_enabled() {
        println!("CORS              : {}", access.origins().join(", "));
    }
    println!("Nhấn Ctrl+C để tắt.");

    // Tự mở trình duyệt (không chết nếu thất bại, ví dụ server không có GUI).
    // RVM_NO_OPEN=1 tắt bước này — server chạy nền cho script kiểm tra
    // (scripts/win_smoke.ps1), CI, docker: không bật tab trình duyệt thừa.
    if env_no_open() {
        println!("Mở trình duyệt     : tắt (RVM_NO_OPEN) — tự mở http://{display_host}:{port}");
    } else if let Err(e) = open::that(format!("http://{display_host}:{port}")) {
        tracing::warn!("Không mở được trình duyệt: {e} — hãy tự mở http://{display_host}:{port}");
    }

    // Graceful shutdown: Ctrl+C HOẶC SIGTERM (kill, systemd stop, docker
    // stop) → kill mọi ffmpeg, dọn workspace.
    let shutdown_store = store.clone();
    let server = axum::serve(listener, app).with_graceful_shutdown(async move {
        if shutdown_signal().await.is_some() {
            tracing::info!("Nhận tín hiệu dừng, đang tắt...");
            shutdown_store.kill_all().await;
            let ws = jobs::workspace_dir();
            if let Err(e) = tokio::fs::remove_dir_all(&ws).await {
                if e.kind() != std::io::ErrorKind::NotFound {
                    tracing::warn!("Không dọn được workspace: {e}");
                }
            }
        }
    });

    if let Err(e) = server.await {
        tracing::error!("Lỗi server: {e}");
    }
}

/// Khởi tạo log: `RUST_LOG` nếu đặt; không thì mức info (hoặc warn khi
/// `--check` để stdout chỉ chứa kết quả chẩn đoán).
fn init_tracing(quiet: bool) {
    let default = if quiet { "radio_video_merger=warn" } else { "radio_video_merger=info" };
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| default.into()),
        )
        .init();
}

/// Ghi lỗi khởi động (thiếu ffmpeg…) vào `error.log` CẠNH FILE CHẠY (append)
/// kèm mốc thời gian: người dùng Windows nhấp đúp sẽ thấy cửa sổ đóng ngay,
/// không kịp đọc stderr — mở file này là thấy hướng dẫn. Best effort: không
/// ghi được (thư mục chỉ đọc) thì bỏ qua.
fn write_startup_error_log(msg: &str) {
    use std::io::Write;
    let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(std::path::Path::to_path_buf)) else {
        return;
    };
    let path = dir.join("error.log");
    let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) else {
        return;
    };
    let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    if writeln!(f, "----- {stamp} -----\n{msg}\n").is_ok() {
        eprintln!("(Đã ghi lỗi vào {})", path.display());
    }
}

/// `--check`: in chẩn đoán ra stdout rồi trả về exit code (0 = sẵn sàng chạy;
/// 1 = thiếu ffmpeg/ffprobe, kèm hướng dẫn cài — script/CI dựa vào mã này).
/// Không tạo thư mục, không bind cổng, không mở trình duyệt.
async fn run_check(state: &AppState, data_dir: &std::path::Path) -> i32 {
    let settings = state.settings.get().await;
    println!("{APP_TITLE} {} — kiểm tra cài đặt", env!("CARGO_PKG_VERSION"));
    println!("Hệ điều hành      : {} {}", std::env::consts::OS, std::env::consts::ARCH);
    if let Ok(exe) = std::env::current_exe() {
        println!("File chạy         : {}", exe.display());
    }

    // ffmpeg / ffprobe: đường dẫn đã resolve (tra PATH nếu chỉ có tên) + dòng
    // đầu của `-version`.
    let mut broken: Vec<(String, std::path::PathBuf)> = Vec::new();
    for (bin, name) in [(ffmpeg::ffmpeg_bin(), "ffmpeg"), (ffmpeg::ffprobe_bin(), "ffprobe")] {
        let shown = ffmpeg::which_in_path(bin).unwrap_or_else(|| bin.to_path_buf());
        match ffmpeg::tool_version(bin) {
            Some(v) => println!("{name:<17}: {} — {}", shown.display(), v),
            None => {
                println!("{name:<17}: {} — KHÔNG CHẠY ĐƯỢC", shown.display());
                broken.push((name.to_string(), bin.to_path_buf()));
            }
        }
    }
    if !broken.is_empty() {
        // 0.9.0: thiếu công cụ thì `--check` phải tự nó nói rõ cách khắc phục
        // (Windows: lệnh winget + cách thêm vào PATH) và thoát 1 để script
        // lẫn CI nhận biết được — trước đây chỉ in 1 dòng "KHÔNG CHẠY ĐƯỢC"
        // rồi vẫn trả 0.
        for (name, bin) in &broken {
            println!("{}", ffmpeg::tool_missing_message(name, bin));
        }
        println!("App chưa xuất được video cho tới khi cài xong ffmpeg + ffprobe.");
        return 1;
    }

    // Encoder video dò được + encoder chế độ "Tự động" sẽ chọn.
    let available = state.store.encoders();
    let names = available.iter().map(|e| e.display()).collect::<Vec<_>>().join(", ");
    println!("Encoder           : {}", if names.is_empty() { "(không)".to_string() } else { names });
    let auto = encoder::choose_encoder(EncoderChoice::Auto, &available);
    println!("Encoder tự động   : {}", auto.encoder.display());

    println!(
        "Preset            : {} (presets_config.json: {})",
        state.registry.list().len(),
        config_path_display()
    );
    println!(
        "Thư mục dữ liệu   : {} — {}",
        data_dir.display(),
        if data_dir.is_dir() { "đã có" } else { "chưa có, sẽ tạo lúc chạy" }
    );
    println!(
        "Kho video         : tối đa {} GB / {} file (RVM_LIBRARY_MAX_GB, RVM_LIBRARY_MAX_FILES)",
        settings.max_gb, settings.max_files
    );
    println!(
        "Kho dự án         : tối đa {} dự án / {} GB media (RVM_PROJECTS_MAX_GB)",
        project::MAX_PROJECTS,
        project::projects_max_gb()
    );
    println!(
        "Hàng đợi          : tối đa {} job chạy cùng lúc (RVM_MAX_JOBS)",
        state.store.max_jobs()
    );
    println!(
        "Chạy song song    : tối đa {} phần / job (RVM_PART_PARALLEL, mặc định max(1, số lõi/4), tối đa 4 — lưu ý RAM)",
        crate::jobs::part_parallel()
    );
    println!(
        "Trần upload       : {} GB (RVM_MAX_UPLOAD_GB)",
        crate::routes::max_upload_bytes() / (1024 * 1024 * 1024)
    );
    println!(
        "Cổng / máy chủ    : {}:{} (RVM_HOST, RVM_PORT)",
        listen_host(),
        listen_port()
    );
    // F2: token/CORS — chỉ in trạng thái, không bao giờ in token.
    let access = access::AccessConfig::from_env();
    println!(
        "API token         : {} (RVM_API_TOKEN)",
        if access.token_required() { "BẬT — /api/* cần Bearer token" } else { "tắt — không yêu cầu" }
    );
    println!(
        "CORS              : {} (RVM_CORS_ORIGINS)",
        match access.origins() {
            [] => "tắt".to_string(),
            origins => origins.join(", "),
        }
    );
    0
}

/// Đường dẫn presets_config.json đang nạp (None → "không có — dùng preset mặc định").
fn config_path_display() -> String {
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(std::path::Path::to_path_buf));
    let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    presets::find_config_file(&cwd, exe_dir.as_deref())
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "không có — dùng preset mặc định".into())
}

/// Chờ tín hiệu dừng: Ctrl+C luôn; SIGTERM (kill/systemd/docker stop) trên
/// unix. Trả về Some(()) khi nhận được tín hiệu, None nếu cài handler lỗi
/// (thì cứ mặc định tiếp tục chạy).
async fn shutdown_signal() -> Option<()> {
    #[cfg(unix)]
    {
        let mut sigterm = match signal(SignalKind::terminate()) {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!("Không cài được handler SIGTERM: {e}");
                return ctrl_c().await.ok();
            }
        };
        tokio::select! {
            _ = ctrl_c() => Some(()),
            _ = sigterm.recv() => Some(()),
        }
    }
    #[cfg(not(unix))]
    {
        ctrl_c().await.ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_khong_co_tham_so() {
        assert_eq!(CliArgs::parse_args(Vec::<String>::new()).unwrap(), CliArgs::default());
        assert!(!CliArgs::default().check && !CliArgs::default().version);
    }

    #[test]
    fn cli_nhan_check_va_version() {
        let cli = CliArgs::parse_args(["--check", "--version"]).unwrap();
        assert!(cli.check && cli.version);
        let cli = CliArgs::parse_args(["-V"]).unwrap();
        assert!(cli.version && !cli.check);
        // Xoá khoảng trắng thừa (chạy qua shortcut có thể dính khoảng trắng).
        assert!(CliArgs::parse_args(["  --check "]).unwrap().check);
    }

    #[test]
    fn cli_help_va_h_thoat_khong_khoi_dong() {
        for arg in ["--help", "-h"] {
            let cli = CliArgs::parse_args([arg]).unwrap();
            assert!(cli.help && !cli.version && !cli.check, "{arg}");
        }
        // --help thắng cả --check (không bao giờ chạy chẩn đoán khi hỏi trợ giúp).
        let cli = CliArgs::parse_args(["--check", "--help"]).unwrap();
        assert!(cli.help && cli.check);
    }

    #[test]
    fn cli_tham_so_la_tra_loi() {
        let err = CliArgs::parse_args(["--foo", "bar"]).unwrap_err();
        assert!(err.contains("--foo"), "{err}");
        assert!(CliArgs::parse_args(["--check"]).is_ok());
    }

    #[test]
    fn help_text_co_cach_dung() {
        let h = help_text();
        assert!(h.contains("--check") && h.contains("--version") && h.contains("--help"));
        assert!(h.contains("radio-video-merger render"));
    }

    #[test]
    fn bien_kieu_bat_nhan_1_true_yes_on() {
        // RVM_NO_OPEN: không phân biệt hoa thường, bỏ khoảng trắng, còn lại = tắt.
        for v in ["1", "true", "TRUE", " yes ", "On", "on"] {
            assert!(env_flag_on(v), "{v:?}");
        }
        for v in ["", "0", "false", "no", "off", "2", "co"] {
            assert!(!env_flag_on(v), "{v:?}");
        }
        // Đặt bao nhiêu lần thì hai cách đọc cũng cho cùng kết quả (biến này
        // có thể có sẵn trên máy chạy test — không đặt cứng giá trị môi trường
        // vì các test chạy song song chung một tiến trình).
        let same = match std::env::var("RVM_NO_OPEN") {
            Ok(v) => env_flag_on(&v) == env_no_open(),
            Err(_) => !env_no_open(),
        };
        assert!(same);
    }

    #[test]
    fn version_in_ten_va_phien_ban() {
        assert_eq!(APP_TITLE, "Radio Video Studio");
        // CARGO_PKG_VERSION là x.y.z.
        let v = env!("CARGO_PKG_VERSION");
        assert_eq!(v.split('.').count(), 3, "{v}");
    }
}
