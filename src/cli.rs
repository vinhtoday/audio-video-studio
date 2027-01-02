//! CLI headless — `radio-video-merger render|batch|validate <project.json>`.
//!
//! Chạy ĐÚNG pipeline render của server (cùng hàm kiểm tra, lập kế hoạch và
//! chạy job trong `routes`) nhưng không mở server, không cần trình duyệt và
//! không đụng kho video: file trung gian nằm trong một thư mục dữ liệu tạm
//! (xoá khi xong, kể cả khi bị ngắt), output đưa thẳng ra `--out`.
//!
//! Đầu ra: stdout chỉ chứa kết quả — `--json` in mỗi dòng một sự kiện
//! (`progress` / `output` / `error` / `done`), còn lại in các dòng
//! "Đã xuất: …"; mọi log tiến trình đi ra stderr.
//!
//! Mã thoát: 0 thành công · 1 lỗi đầu vào/không hợp lệ · 2 lỗi render/ffmpeg
//! (hoặc thiếu chỗ trên đĩa) · 130 bị ngắt bằng Ctrl+C.
//!
//! K5: `batch --resume` tiếp tục một lô sau khi tắt máy / mất điện / Ctrl+C —
//! trạng thái lô nằm bền trong `<out>/.rvm-batch.json` (xem `cli/state.rs`),
//! chỉ phần thiếu / lỗi / input đã đổi mới được render lại.

mod batch;
mod state;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::encoder::{self, VideoEncoder};
use crate::ffmpeg;
use crate::jobs::{JobErrorKind, JobEvent, JobOptions, JobRequest, JobStatus, JobStore, PresetChoice, ResumeSeed};
use crate::presets::{self, Registry};
use crate::project::{Project, PROJECT_FILE};
use crate::routes::{self, AppState};
use crate::storage::SettingsStore;

/// Mã thoát: render xong, mọi file đã ghi ra `--out`.
pub const EXIT_OK: i32 = 0;
/// Mã thoát: project.json sai/thiếu file/tham số không hợp lệ.
pub const EXIT_INPUT: i32 = 1;
/// Mã thoát: lỗi render/ffmpeg (file đầu vào hỏng lúc decode, encoder lỗi…).
pub const EXIT_RENDER: i32 = 2;
/// Mã thoát: bị ngắt bằng Ctrl+C (128 + SIGINT).
pub const EXIT_INTERRUPTED: i32 = 130;

/// Đoạn trợ giúp in ra stderr khi `--help` hoặc gõ sai tham số.
pub const USAGE: &str = "\
Cách dùng:
  radio-video-merger render <project.json> [--out THƯ_MỤC] [--preset ID ...] [--json] [--quiet]
  radio-video-merger batch <project.json> ... --out THƯ_MỤC [--preset ID ...] [--json] [--quiet]
                          [--dry-run] [--fail-fast] [--resume]
  radio-video-merger validate <project.json>

  render     Chạy pipeline render thật (không cần server, không ghi vào kho video).
             Output ra --out; mặc định là thư mục \"outputs\" của project.json,
             không có thì <thư mục chứa project.json>/out.
  batch      Xuất lần lượt từng dự án vào cùng thư mục --out. Mặc định tiếp tục sau lỗi.
  --dry-run  Kiểm tra dự án và luồng media, không xuất file (batch, có thể bỏ --out).
  --fail-fast  Dừng sau dự án đầu tiên gặp lỗi (batch).
  --resume   Tiếp tục lô trong cùng --out sau khi tắt máy / mất điện / Ctrl+C:
             trạng thái nằm trong <out>/.rvm-batch.json. Phần đã xuất và còn
             nguyên vẹn (ffprobe kiểm lại) được giữ, chỉ render lại phần thiếu,
             lỗi hoặc dự án có input/tuỳ chọn đã đổi (batch).
  validate   Chỉ kiểm tra project.json (phiên bản, file còn đủ, preset, tuỳ chọn)
             rồi in danh sách vấn đề — không render.
  --out      Thư mục nhận file output (ghi đè \"outputs\" của project.json).
  --preset   Ghi đè danh sách preset của dự án; ghi nhiều lần, hoặc cách nhau
             bởi dấu phẩy, để xuất nhiều preset.
  --json     Mỗi dòng stdout là một sự kiện JSON:
               {\"event\":\"progress\",\"percent\":42}
               {\"event\":\"output\",\"file\":\"/đường/dẫn/file.mp4\"}
               {\"event\":\"error\",\"message\":\"...\"}
               {\"event\":\"done\"}
  --quiet    Không in tiến trình, dòng tổng kết và log info (stderr);
             tên file đã xuất vẫn in ra stdout.

Mã thoát: 0 thành công · 1 lỗi đầu vào · 2 lỗi render/ffmpeg · 130 bị ngắt (Ctrl+C).";

/// Lệnh đã phân tích từ dòng lệnh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Render {
        project: PathBuf,
        out: Option<PathBuf>,
        presets: Vec<String>,
        json: bool,
        quiet: bool,
    },
    Batch {
        projects: Vec<PathBuf>,
        out: Option<PathBuf>,
        presets: Vec<String>,
        json: bool,
        quiet: bool,
        dry_run: bool,
        fail_fast: bool,
        /// K5: đọc `<out>/.rvm-batch.json` của lần chạy trước để tiếp tục lô.
        resume: bool,
    },
    Validate { project: PathBuf },
    Help,
}

/// Phân tích tham số (thuần). `args` = mọi đối số sau tên chương trình,
/// `args[0]` là lệnh (render, batch, validate).
pub fn parse_args<S: AsRef<str>>(args: &[S]) -> Result<Command, String> {
    let Some(cmd) = args.first() else {
        return Err(format!("Thiếu lệnh (render, batch hoặc validate).\n\n{USAGE}"));
    };
    let rest = &args[1..];
    let mut positional: Vec<String> = Vec::new();
    let mut out: Option<String> = None;
    let mut presets: Vec<String> = Vec::new();
    let mut json = false;
    let mut quiet = false;
    let mut help = false;
    let mut dry_run = false;
    let mut fail_fast = false;
    let mut resume = false;
    let mut i = 0;
    while i < rest.len() {
        let raw = rest[i].as_ref().trim();
        let (flag, inline) = match raw.split_once('=') {
            Some((f, v)) => (f, Some(v.to_string())),
            None => (raw, None),
        };
        if inline.is_some() && flag.starts_with('-') && !matches!(flag, "--out" | "--preset") {
            return Err(format!("Tham số không hợp lệ: {raw}\n\n{USAGE}"));
        }
        match flag {
            "--help" | "-h" => help = true,
            "--dry-run" if cmd.as_ref() == "batch" => dry_run = true,
            "--fail-fast" if cmd.as_ref() == "batch" => fail_fast = true,
            "--resume" if cmd.as_ref() == "batch" => resume = true,
            "--json" => json = true,
            "--quiet" | "-q" => quiet = true,
            "--out" | "--preset" => {
                let value = match inline {
                    Some(v) => Some(v),
                    None => {
                        i += 1;
                        rest.get(i).map(|v| v.as_ref().trim().to_string()).filter(|s| !s.starts_with('-'))
                    }
                }
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| format!("{flag} cần một giá trị.\n\n{USAGE}"))?;
                if flag == "--out" {
                    out = Some(value);
                } else {
                    if value.split(',').all(|v| v.trim().is_empty()) {
                        return Err(format!("--preset cần ít nhất một ID.\n\n{USAGE}"));
                    }
                    presets.extend(value.split(',').map(str::trim).filter(|p| !p.is_empty()).map(str::to_string));
                }
            }
            other if other.starts_with('-') && other.len() > 1 => {
                return Err(format!("Tham số không nhận ra: {other}\n\n{USAGE}"));
            }
            "" => return Err(format!("Đường dẫn rỗng.\n\n{USAGE}")),
            _ => positional.push(raw.to_string()),
        }
        i += 1;
    }
    if help {
        return Ok(Command::Help);
    }
    let one_file = || -> Result<PathBuf, String> {
        match positional.as_slice() {
            [p] => Ok(PathBuf::from(p)),
            [] => Err(format!("Lệnh {} cần đúng một file {PROJECT_FILE}.\n\n{USAGE}", cmd.as_ref())),
            _ => Err(format!(
                "Lệnh {} chỉ nhận một file {PROJECT_FILE} (nhận {} đường dẫn).\n\n{USAGE}",
                cmd.as_ref(),
                positional.len()
            )),
        }
    };
    match cmd.as_ref() {
        "render" => Ok(Command::Render {
            project: one_file()?,
            out: out.map(PathBuf::from),
            presets,
            json,
            quiet,
        }),
        "batch" => {
            if positional.is_empty() || (out.is_none() && !dry_run) {
                return Err(format!("batch cần ít nhất một {PROJECT_FILE} và --out khi xuất.\n\n{USAGE}"));
            }
            if resume && dry_run {
                return Err(format!("--resume không đi cùng --dry-run (chạy thử không ghi trạng thái).\n\n{USAGE}"));
            }
            Ok(Command::Batch {
                projects: positional.into_iter().map(PathBuf::from).collect(),
                out: out.map(PathBuf::from),
                presets, json, quiet, dry_run, fail_fast, resume,
            })
        }
        "validate" => {
            let render_only = [("--out", out.is_some()), ("--preset", !presets.is_empty()), ("--json", json), ("--quiet", quiet)]
                .iter()
                .filter(|(_, used)| *used)
                .map(|(flag, _)| *flag)
                .collect::<Vec<_>>();
            if !render_only.is_empty() {
                return Err(format!(
                    "Lệnh validate không nhận {} (chỉ dùng cho render hoặc batch).\n\n{USAGE}",
                    render_only.join(", ")
                ));
            }
            Ok(Command::Validate { project: one_file()? })
        }
        other => Err(format!("Lệnh không nhận ra: {other} (dùng: render, batch, validate).\n\n{USAGE}")),
    }
}

/// Đường dẫn tuyệt đối (tính từ thư mục hiện hành).
pub(super) fn absolute(p: &Path) -> PathBuf {
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")).join(p)
    }
}

/// Nạp preset cùng cách với server: `presets_config.json` ở thư mục chạy rồi
/// cạnh file exe, không có thì dùng preset mặc định.
fn load_registry() -> Registry {
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    Registry::load(presets::find_config_file(&cwd, exe_dir.as_deref()).as_deref())
}

/// Log của CLI luôn đi ra STDERR — stdout chỉ dành cho kết quả (`--json` hoặc
/// các dòng "Đã xuất: …"). `--quiet` → chỉ giữ lỗi.
fn init_tracing(quiet: bool) {
    let default = if quiet { "radio_video_merger=error" } else { "radio_video_merger=info" };
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_target(false)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| default.into()),
        )
        .init();
}

/// Đầu ra của lệnh render: `--json` → mỗi dòng stdout một sự kiện JSON; còn
/// lại → dòng người đọc. Hợp đồng: stdout chỉ chứa KẾT QUẢ (file đã xuất,
/// dòng lỗi); tiến trình và log đi ra stderr.
struct Out {
    json: bool,
    quiet: bool,
    /// Số file đã xuất (dùng cho dòng tổng kết).
    outputs: usize,
    /// K5: số phần đã xuất từ lần trước được giữ lại (--resume) — không render lại.
    reused: usize,
    /// Số thứ tự 1-based trong batch. Lệnh render giữ nguyên JSON cũ.
    index: Option<usize>,
}

impl Out {
    fn event(&mut self, ev: &JobEvent) {
        if let JobEvent::Output { .. } = ev {
            self.outputs += 1;
        }
        if self.json {
            if let Some(index) = self.index {
                let mut value = serde_json::json!(ev);
                value["index"] = index.into();
                println!("{value}");
            } else {
                println!("{}", serde_json::to_string(ev).unwrap_or_default());
            }
            return;
        }
        match ev {
            JobEvent::Progress { percent } => {
                if !self.quiet {
                    eprint!("\r{percent:>3}% ");
                    let _ = std::io::stderr().flush();
                }
            }
            JobEvent::Output { file } => {
                eprintln!();
                println!("Đã xuất: {file}");
            }
            JobEvent::Error { message } => {
                eprintln!();
                println!("LỖI: {message}");
            }
            JobEvent::Done => {
                eprintln!();
            }
        }
    }
}

/// Báo lỗi đầu vào (mã 1). Ở chế độ `--json` lỗi cũng là một sự kiện JSON
/// trên stdout để tiến trình gọi biết đường dừng.
fn input_fail(out: &mut Out, message: &str) -> i32 {
    out.event(&JobEvent::Error { message: message.to_string() });
    EXIT_INPUT
}

/// Báo lỗi render (mã 2) — xem [`input_fail`].
fn render_fail(out: &mut Out, message: &str) -> i32 {
    out.event(&JobEvent::Error { message: message.to_string() });
    EXIT_RENDER
}

// ---------------------------------------------------------------------------
// Đọc project.json + các bước chung
// ---------------------------------------------------------------------------

/// Đọc và phân tích `project.json`. Trả về (thư mục chứa file — để giải các
/// đường dẫn tương đối của dự án, dự án, cảnh báo trường lạ). Lỗi đọc file,
/// JSON hỏng, phiên bản không hỗ trợ → `Err(thông điệp)`.
fn load_project(path: &Path) -> Result<(PathBuf, Project, Vec<String>), String> {
    let abs = absolute(path);
    let text = std::fs::read_to_string(&abs).map_err(|e| format!("Không đọc được {}: {e}", abs.display()))?;
    let (doc, warnings) = Project::parse(&text).map_err(|e| format!("{}: {e}", abs.display()))?;
    let root = abs
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    Ok((root, doc, warnings))
}

/// `--preset ID` (lặp lại hoặc cách nhau bởi dấu phẩy) thay toàn bộ danh sách
/// preset của dự án; mỗi ID là một lựa chọn mới, không kèm kích thước tuỳ chỉnh.
pub(crate) fn apply_presets(doc: &mut Project, ids: &[String]) {
    override_presets(&mut doc.options, ids);
}

/// Như [`apply_presets`] nhưng trên `JobOptions` (lô dự án trên web ghi đè
/// preset của từng dự án bằng cùng một danh sách).
pub(crate) fn override_presets(options: &mut JobOptions, ids: &[String]) {
    if ids.is_empty() {
        return;
    }
    options.presets = ids
        .iter()
        .map(|id| PresetChoice { id: id.clone(), custom_width: None, custom_height: None,
            max_duration_sec: None, recommended_sec: None })
        .collect();
}

/// Phần trăm trung bình của các job còn trong store, làm tròn 0–100 (None khi
/// không còn job nào — store đã dọn).
async fn progress_percent(store: &JobStore, ids: &[Uuid]) -> Option<u32> {
    let mut total = 0.0_f64;
    let mut count = 0_usize;
    for id in ids {
        if let Some(s) = store.get_status(id).await {
            total += s.progress;
            count += 1;
        }
    }
    (count > 0).then(|| (total / count as f64).round().clamp(0.0, 100.0) as u32)
}

/// Hưởng hết sự kiện còn sót trong kênh (file cuối hoàn tất ngay trước khi job
/// chuyển trạng thái kết thúc — không được bỏ sót dòng `output`).
fn drain_events(rx: &mut tokio::sync::mpsc::UnboundedReceiver<JobEvent>, sink: &mut Out) {
    while let Ok(ev) = rx.try_recv() {
        sink.event(&ev);
    }
}

/// Dùng chung kết quả dò encoder và preset cho cả lô. Mỗi dự án có
/// JobStore riêng nên không giữ lại hàng đợi và payload của dự án trước.
struct Session {
    registry: Registry,
    encoders: tokio::sync::OnceCell<Result<Vec<VideoEncoder>, String>>,
    stop: CancellationToken,
    tmp: Option<PathBuf>,
    /// Chỉ `batch`: cảnh báo đĩa của cả lô, chạy đúng một lần ngay trước dự án
    /// đầu tiên render thật (xem [`run_jobs`]).
    planner: Option<batch::DiskPlanner>,
}

impl Session {
    fn new(quiet: bool) -> Self {
        init_tracing(quiet);
        let stop = CancellationToken::new();
        tokio::spawn({
            let stop = stop.clone();
            async move {
                if tokio::signal::ctrl_c().await.is_ok() {
                    stop.cancel();
                }
            }
        });
        Self { registry: load_registry(), encoders: Default::default(), stop, tmp: None, planner: None }
    }

    /// datadir dùng OnceLock. Chốt một lần cho cả lô, luôn cùng ổ với --out.
    async fn workspace(&mut self, out: &Path) -> Result<(), String> {
        let tmp = match self.tmp.as_ref() {
            Some(path) => path,
            None => {
                let tmp = out.join(format!(".rvm-cli-{}", Uuid::new_v4().simple()));
                if !crate::datadir::override_data_dir(&tmp) {
                    return Err("Không chuyển được thư mục dữ liệu sang thư mục tạm.".into());
                }
                self.tmp.insert(tmp)
            }
        };
        tokio::fs::create_dir_all(tmp).await
            .map_err(|e| format!("Không tạo được thư mục tạm trong {}: {e}", out.display()))
    }

    async fn cleanup(&self) {
        if let Some(tmp) = &self.tmp {
            routes::cleanup_dir(tmp).await;
        }
    }
}

/// Dự án của một lô có trạng thái bền vững: phần đã xong được bỏ qua render
/// (`--resume`), tiến độ được ghi vào file trạng thái sau mỗi output.
pub(crate) struct BatchProject<'a> {
    pub state: &'a mut state::BatchState,
    /// Đường dẫn file trạng thái (`<out>/.rvm-batch.json`).
    pub path: PathBuf,
}

/// Vân tay của một dự án: options (sau `--preset` ghi đè) + MỌI file đầu vào
/// (video, audio, nhạc nền, phụ đề, logo, font, ảnh thẻ) — đổi gì là đổi vân tay.
pub(crate) fn project_fingerprint(root: &Path, doc: &Project) -> String {
    let req = doc.to_job_request(root);
    crate::jobs::PartsManifest::fingerprint_request(
        &serde_json::to_string(&doc.options).unwrap_or_default(),
        &req.video_paths,
        &req.audio_paths,
        &req.uploads,
    )
}

/// Phần của dự án đã xong ở lần chạy trước và còn nguyên vẹn.
pub(crate) struct Reuse {
    /// Seed theo biến thể (index = thứ tự biến thể) cho `spawn_export`.
    pub seeds: Vec<ResumeSeed>,
    pub reused: usize,
    /// Số mục của lần trước KHÔNG dùng lại được (lỗi / thiếu / hỏng).
    pub pending: usize,
    /// `true` khi lần trước dự án đã `done` và mọi phần đều còn nguyên vẹn →
    /// không cần render gì, cũng không cần workspace.
    pub complete: bool,
}

/// File đi kèm cùng tên với một output (ảnh bìa, caption, ghi công).
fn sidecars(media: &Path) -> impl Iterator<Item = PathBuf> {
    let stem = media.with_extension("").to_path_buf();
    ["jpg", "txt", "credits.txt"].iter().map(move |ext| {
        let mut p = stem.clone();
        p.set_extension(ext);
        p
    })
}

/// Đọc trạng thái lần trước của `project`, kiểm từng file đã xuất (ffprobe +
/// cỡ + thời lượng) rồi dựng seed. File ghi dở (tắt máy lúc đang chép ra
/// `--out`) bị xoá để phần đó render lại với đúng tên cũ; file còn lại của
/// người dùng không bao giờ bị đụng.
pub(crate) async fn reuse_from_state(
    state: &state::BatchState,
    project: &Path,
    fingerprint: &str,
    out_dir: &Path,
) -> Reuse {
    let empty = Reuse { seeds: Vec::new(), reused: 0, pending: 0, complete: false };
    let Some(prev) = state.get(project).filter(|p| p.fingerprint == fingerprint) else { return empty };
    if prev.items.is_empty() {
        return empty;
    }
    let mut by_variant: std::collections::BTreeMap<usize, ResumeSeed> = std::collections::BTreeMap::new();
    let mut reused = 0;
    for item in prev.done_items() {
        match item.verify().await {
            Ok(()) => {
                let seed = by_variant.entry(item.variant).or_default();
                seed.skip.push(item.key.clone());
                seed.outputs.push((item.key.clone(), item.file.clone().unwrap_or_default()));
                reused += 1;
            }
            Err(why) => {
                // Dọn file media ghi dở + file đi kèm cũ (ảnh bìa, caption, ghi
                // công cùng tên) của phần này trong --out, để lần render lại nhận
                // lại đúng tên cũ thay vì " (2)" vì vấp vào file .txt/.jpg cũ.
                if let Some(f) = &item.file {
                    if f.parent() == Some(out_dir) {
                        for stale in std::iter::once(f.clone()).chain(sidecars(f)) {
                            match std::fs::remove_file(&stale) {
                                Ok(()) => tracing::warn!(target: "radio_video_merger::cli", "Bỏ file dở {}: {why}", stale.display()),
                                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                                    tracing::warn!(target: "radio_video_merger::cli", "Không xoá được {}: {e}", stale.display())
                                }
                                Err(_) => {}
                            }
                        }
                    }
                }
                tracing::warn!(target: "radio_video_merger::cli", "Phần {} render lại: {why}", item.key);
            }
        }
    }
    let max_variant = by_variant.keys().max().copied().unwrap_or(0);
    let seeds = (0..=max_variant).map(|i| by_variant.remove(&i).unwrap_or_default()).collect();
    let pending = prev.items.len() - reused;
    Reuse { seeds, reused, pending, complete: prev.all_done() && pending == 0 }
}

/// Kiểm tra và chạy đúng đường xuất của API, hoặc chỉ lập kế hoạch khi dry-run.
/// `resume` = phần đã xong hợp lệ của lần trước (theo biến thể); `tracker`
/// (chỉ lô) ghi tiến độ vào file trạng thái sau mỗi output và khi kết thúc.
#[allow(clippy::too_many_arguments)]
async fn run_jobs(
    sink: &mut Out,
    req: &JobRequest,
    out_dir: &Path,
    session: &mut Session,
    dry_run: bool,
    resume: Vec<ResumeSeed>,
    mut tracker: Option<&mut state::BatchTracker<'_>>,
) -> i32 {
    // FFprobe và dò encoder có thể tạo fonts.conf. Phải chốt datadir TRƯỚC
    // lần probe đầu tiên, kể cả chạy thử và các dự án có trim hoặc nhạc nền.
    let base = if dry_run { std::env::temp_dir() } else { out_dir.to_owned() };
    if let Err(msg) = session.workspace(&base).await {
        return render_fail(sink, &msg);
    }
    // Cảnh báo đĩa cho cả lô: đúng một lần, ngay trước dự án đầu tiên render
    // thật (sau khi thư mục tạm đã chốt). Chạy thử không cần.
    if !dry_run {
        if let Some(planner) = session.planner.take() {
            planner.run(&session.registry, sink).await;
        }
    }
    let encoders = session.encoders.get_or_init(|| async {
        ffmpeg::ensure_bins()?;
        Ok(encoder::detect_available(ffmpeg::ffmpeg_bin()).await)
    }).await;
    let encoders = match encoders {
        Ok(v) => v.clone(),
        Err(msg) => return render_fail(sink, msg),
    };
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<JobEvent>();
    let store = JobStore::new().with_encoders(encoders).with_output_dir(out_dir.to_owned(), tx);
    let job_id = Uuid::new_v4();
    let checked = match routes::check_request(&store, req).await {
        Ok(c) => c,
        Err(e) => return input_fail(sink, &e.to_string()),
    };
    let plan = match routes::plan_export(&session.registry, checked, req) {
        Ok(p) => p,
        Err(e) => return input_fail(sink, &e.to_string()),
    };
    if dry_run {
        return batch::preflight(sink, req, &plan).await;
    }
    if let Err(e) = routes::check_disk_space(req, &plan.options, &session.registry, out_dir, false).await {
        return render_fail(sink, &e.to_string());
    }
    if session.stop.is_cancelled() {
        sink.event(&JobEvent::Error { message: "Đã dừng vì nhận Ctrl+C.".into() });
        return EXIT_INTERRUPTED;
    }
    let state = AppState {
        store: store.clone(),
        registry: session.registry.clone(),
        settings: SettingsStore::load(),
        batches: crate::batch::BatchRegistry::detached(),
    };
    let (ids, mut tasks) = match routes::spawn_export(&state, job_id, req, plan, &resume).await {
        Ok(result) => result,
        Err(e) => return render_fail(sink, &e.to_string()),
    };
    if let Some(t) = tracker.as_mut() {
        t.snapshot(&store, &ids).await;
    }

    // Vòng theo dõi: sự kiện `output` đến từ store; `progress` tự dựng từ
    // trạng thái job mỗi 200 ms, chỉ phát khi số % đổi. Khi còn job chưa xong
    // tiến trình tối đa 99 — dòng 100 luôn là dòng kế cuối, ngay trước `done`.
    let mut last = 0;
    sink.event(&JobEvent::Progress { percent: 0 });
    let mut code = EXIT_OK;
    let mut tick = tokio::time::interval(Duration::from_millis(200));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    while !tasks.is_empty() {
        tokio::select! {
            _ = session.stop.cancelled() => break,
            Some(ev) = rx.recv() => {
                let is_output = matches!(ev, JobEvent::Output { .. });
                sink.event(&ev);
                // K5: ghi trạng thái lô NGAY sau mỗi file xuất xong — tắt máy
                // bất kỳ lúc nào thì phần này vẫn được giữ ở lần --resume.
                if is_output {
                    if let Some(t) = tracker.as_mut() {
                        t.snapshot(&store, &ids).await;
                    }
                }
            }
            result = tasks.join_next() => {
                if let Some(Err(e)) = result {
                    code = render_fail(sink, &format!("Task render lỗi: {e}"));
                }
            }
            _ = tick.tick() => {
                let percent = progress_percent(&store, &ids).await.unwrap_or(0).min(99);
                if percent > last {
                    last = percent;
                    sink.event(&JobEvent::Progress { percent });
                }
            }
        }
    }

    if session.stop.is_cancelled() {
        for id in &ids {
            store.cancel(id).await;
        }
        tokio::select! {
            _ = async { while tasks.join_next().await.is_some() {} } => {}
            _ = tokio::time::sleep(Duration::from_secs(10)) => tasks.shutdown().await,
            _ = tokio::signal::ctrl_c() => tasks.shutdown().await,
        }
        drain_events(&mut rx, sink);
        if let Some(t) = tracker.as_mut() {
            t.snapshot(&store, &ids).await;
        }
        let kept = if sink.outputs == 0 {
            String::new()
        } else {
            format!(" {} file đã xuất xong được giữ lại.", sink.outputs)
        };
        sink.event(&JobEvent::Error {
            message: format!("Đã dừng vì nhận Ctrl+C.{kept} Chạy lại với --resume để chỉ render phần còn thiếu."),
        });
        return EXIT_INTERRUPTED;
    }

    drain_events(&mut rx, sink);
    if let Some(t) = tracker.as_mut() {
        t.snapshot(&store, &ids).await;
    }
    for id in &ids {
        let Some(status) = store.get_status(id).await else {
            return render_fail(sink, "Không tìm thấy kết quả job.");
        };
        match status.status {
            JobStatus::Done if status.done_count == status.total_count => {}
            JobStatus::Done | JobStatus::Error => {
                // UI cho phép tải những phần đã xong. Script vẫn cần biết
                // còn preset lỗi, kể cả khi trạng thái chung là Done.
                let message = status.error.as_deref()
                    .or_else(|| status.children.iter().find_map(|c| c.error.as_deref()))
                    .unwrap_or("Job chưa xuất đủ file.");
                let failure = if store.error_kind(id).await == Some(JobErrorKind::Input) {
                    input_fail(sink, message)
                } else {
                    render_fail(sink, message)
                };
                code = code.max(failure);
            }
            other => code = render_fail(sink, &format!("Job \"{}\" kết thúc ở trạng thái {other:?}.", status.label)),
        }
    }
    if code == EXIT_OK {
        sink.event(&JobEvent::Progress { percent: 100 });
        sink.event(&JobEvent::Done);
    }
    code
}

/// Nạp một dự án, áp tuỳ chọn chung, bỏ qua phần đã xong (`--resume`) và dọn
/// workspace trước dự án tiếp theo.
#[allow(clippy::too_many_arguments)]
async fn render_project(
    session: &mut Session,
    sink: &mut Out,
    project: &Path,
    out_override: Option<&Path>,
    presets: &[String],
    dry_run: bool,
    mut batch: Option<BatchProject<'_>>,
) -> i32 {
    let (root, mut doc, warnings) = match load_project(project) {
        Ok(v) => v,
        Err(msg) => return input_fail(sink, &msg),
    };
    apply_presets(&mut doc, presets);
    let issues = doc.validate(&root);
    for w in warnings.iter().chain(&issues.warnings) {
        eprintln!("CẢNH BÁO: {} — {w}", project.display());
    }
    if !issues.errors.is_empty() {
        for e in &issues.errors {
            input_fail(sink, e);
        }
        return EXIT_INPUT;
    }

    let out_dir = out_override.map(absolute).unwrap_or_else(|| doc.output_dir(&root));
    let req = doc.to_job_request(&root);

    // K5: trong lô có trạng thái — phần đã xong còn nguyên vẹn được giữ lại.
    // Kiểm file bằng ffprobe nên phải chốt thư mục tạm TRƯỚC (ffprobe có thể
    // tạo fonts.conf trong thư mục dữ liệu, OnceLock chốt một lần).
    let reuse = match batch.as_mut() {
        Some(b) if !dry_run => {
            if let Err(msg) = session.workspace(&out_dir).await {
                return render_fail(sink, &msg);
            }
            let fp = project_fingerprint(&root, &doc);
            let reuse = reuse_from_state(b.state, &absolute(project), &fp, &out_dir).await;
            if reuse.complete {
                // Lần trước dự án đã xong, mọi file còn nguyên vẹn → không render
                // gì, không dò encoder; dọn thư mục tạm vừa tạo.
                if sink.json {
                    println!("{}", serde_json::json!({"event": "progress", "percent": 100, "index": sink.index}));
                } else if !sink.quiet {
                    eprintln!("Tiếp tục: {} phần đã xong được giữ lại, không cần render.", reuse.reused);
                }
                session.cleanup().await;
            }
            reuse
        }
        _ => Reuse { seeds: Vec::new(), reused: 0, pending: 0, complete: false },
    };
    sink.reused = reuse.reused;
    if reuse.complete {
        return EXIT_OK;
    }
    if reuse.reused > 0 && !sink.quiet && !sink.json {
        eprintln!("Tiếp tục: {} phần đã xong được giữ lại, render lại {} mục thiếu hoặc lỗi.", reuse.reused, reuse.pending);
    }
    if let Some(b) = batch.as_mut() {
        // Tracker của dự án này trong lô (vị trí theo đường dẫn tuyệt đối).
        let index = b.state.projects.iter().position(|s| s.project == absolute(project));
        if let (Some(index), false) = (index, dry_run) {
            let mut tracker = state::BatchTracker::new(b.state, b.path.clone(), out_dir.clone(), index);
            tracker.begin(&project_fingerprint(&root, &doc));
            let code = run_jobs(sink, &req, &out_dir, session, dry_run, reuse.seeds, Some(&mut tracker)).await;
            tracker.finish(code);
            session.cleanup().await;
            if !sink.json && !sink.quiet && code == EXIT_OK {
                println!("Hoàn tất: {} file mới trong {}{}", sink.outputs, out_dir.display(),
                    if sink.reused > 0 { format!(" ({} phần đã có được giữ lại)", sink.reused) } else { String::new() });
            }
            return code;
        }
    }
    let code = run_jobs(sink, &req, &out_dir, session, dry_run, reuse.seeds, None).await;
    session.cleanup().await;
    if !sink.json && !sink.quiet && code == EXIT_OK && !dry_run {
        println!("Hoàn tất: {} file trong {}", sink.outputs, out_dir.display());
    }
    code
}

// ---------------------------------------------------------------------------
// validate
// ---------------------------------------------------------------------------

/// `radio-video-merger validate <project.json>` — kiểm tra rồi in danh sách
/// vấn đề ra stdout (`LỖI:` chặn render, `CẢNH BÁO:` không chặn); không render.
async fn validate(project: &Path) -> i32 {
    init_tracing(true);
    let (root, doc, mut warnings) = match load_project(project) {
        Ok(v) => v,
        Err(msg) => {
            println!("LỖI: {msg}");
            return EXIT_INPUT;
        }
    };
    let mut errors: Vec<String> = Vec::new();
    let issues = doc.validate(&root);
    warnings.extend(issues.warnings);
    errors.extend(issues.errors);

    // Kiểm tra sâu (đo file bằng ffprobe, preset, trim, điểm cắt…) bằng đúng
    // hàm của server — chỉ khi file còn đủ và máy có ffmpeg.
    match ffmpeg::ensure_bins() {
        Ok(()) => {
            if errors.is_empty() {
                let encoders = encoder::detect_available(ffmpeg::ffmpeg_bin()).await;
                let store = JobStore::new().with_encoders(encoders);
                let registry = load_registry();
                let req = doc.to_job_request(&root);
                match routes::check_request(&store, &req).await {
                    Ok(checked) => {
                        if let Err(e) = routes::plan_export(&registry, checked, &req) {
                            errors.push(e.to_string());
                        }
                    }
                    Err(e) => errors.push(e.to_string()),
                }
            }
        }
        Err(msg) => warnings.push(format!(
            "Máy này không có ffmpeg nên mới kiểm tra cấu trúc và sự có mặt của file, chưa đo nội dung file: {}",
            msg.lines().next().unwrap_or("không chạy được ffmpeg")
        )),
    }

    for w in &warnings {
        println!("CẢNH BÁO: {w}");
    }
    for e in &errors {
        println!("LỖI: {e}");
    }
    if !errors.is_empty() {
        println!("KẾT QUẢ: {} lỗi — sửa project.json hoặc bổ sung file rồi chạy lại.", errors.len());
        return EXIT_INPUT;
    }
    let file_stem = project.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let name = doc.name.trim();
    let name = if name.is_empty() { file_stem.as_str() } else { name };
    let mut extras: Vec<String> = Vec::new();
    for (on, label) in [
        (doc.inputs.bgm.is_some(), "nhạc nền"),
        (doc.inputs.subtitle.is_some(), "phụ đề"),
        (doc.inputs.logo.is_some(), "logo"),
        (doc.inputs.font.is_some(), "font"),
    ] {
        if on {
            extras.push(label.to_string());
        }
    }
    let presets: Vec<String> = doc.options.presets.iter().map(|c| c.id.clone()).collect();
    println!(
        "OK: dự án \"{name}\" hợp lệ — {} video, {} audio{}, preset: {}.",
        doc.inputs.videos.len(),
        doc.inputs.audios.len(),
        if extras.is_empty() { String::new() } else { format!(" + {}", extras.join(", ")) },
        if presets.is_empty() { "(không)".to_string() } else { presets.join(", ") }
    );
    EXIT_OK
}

/// Điểm vào của CLI headless: `args` = đối số dòng lệnh sau tên chương trình
/// (`args[0]` là render, batch hoặc validate). Trả về mã thoát của tiến trình.
pub async fn run<S: AsRef<str>>(args: &[S]) -> i32 {
    let command = match parse_args(args) {
        Ok(command) => command,
        Err(msg) => {
            eprintln!("{msg}");
            return EXIT_INPUT;
        }
    };
    match command {
        Command::Help => {
            println!("{USAGE}");
            EXIT_OK
        }
        Command::Render { project, out, presets, json, quiet } => {
            let mut session = Session::new(quiet);
            let mut sink = Out { json, quiet, outputs: 0, reused: 0, index: None };
            render_project(&mut session, &mut sink, &project, out.as_deref(), &presets, false, None).await
        }
        Command::Batch { projects, out, presets, json, quiet, dry_run, fail_fast, resume } => {
            batch::run(projects, out, presets, json, quiet, dry_run, fail_fast, resume).await
        }
        Command::Validate { project } => validate(&project).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render_args() -> Command {
        Command::Render { project: PathBuf::from("p.json"), out: None, presets: Vec::new(), json: false, quiet: false }
    }

    #[test]
    fn doc_lenh_render_toi_thieu() {
        assert_eq!(parse_args(&["render", "p.json"]).unwrap(), render_args());
        assert_eq!(
            parse_args(&["render", "p.json", "--json", "-q"]).unwrap(),
            Command::Render {
                project: PathBuf::from("p.json"),
                out: None,
                presets: Vec::new(),
                json: true,
                quiet: true,
            }
        );
    }

    #[test]
    fn out_va_preset_nhan_dang_dang() {
        // --out THEO arg, --out=arg, --preset lặp lại và danh sách phẩy.
        let cmd =
            parse_args(&["render", "p.json", "--out", "out_dir", "--preset=hd", "--preset", "sd, xga", "--out=khac"])
                .unwrap();
        assert_eq!(
            cmd,
            Command::Render {
                project: PathBuf::from("p.json"),
                out: Some(PathBuf::from("khac")),
                presets: vec!["hd".to_string(), "sd".to_string(), "xga".to_string()],
                json: false,
                quiet: false,
            }
        );
    }

    #[test]
    fn validate_khong_nhan_co_render() {
        assert_eq!(parse_args(&["validate", "p.json"]).unwrap(), Command::Validate { project: PathBuf::from("p.json") });
        for args in [
            &["validate", "p.json", "--json"][..],
            &["validate", "p.json", "--out", "x"][..],
            &["validate", "p.json", "--preset", "hd"][..],
            &["validate", "p.json", "-q"][..],
        ] {
            let err = parse_args(args).unwrap_err();
            assert!(err.starts_with("Lệnh validate không nhận "), "{err}");
        }
    }

    #[test]
    fn tham_sai_va_thieu_file_bao_loi() {
        assert_eq!(parse_args(&["render", "--help"]).unwrap(), Command::Help);
        assert_eq!(parse_args(&["render", "-h", "p.json"]).unwrap(), Command::Help);
        assert_eq!(parse_args(&["render", "p.json", "--help"]).unwrap(), Command::Help);
        let sai: &[&[&str]] = &[
            &[],
            &["render"],
            &["render", "p.json", "q.json"],
            &["render", "p.json", "--out"],
            &["render", "p.json", "--out="],
            &["render", "p.json", "--khac"],
            &["render", "p.json", "-x"],
            &["chay", "p.json"],
            &["validate", "a.json", "b.json"],
            &["validate"],
        ];
        for args in sai {
            assert!(parse_args(args).is_err(), "phải báo lỗi: {args:?}");
        }
    }

    #[test]
    fn json_su_kien_dung_dang() {
        assert_eq!(serde_json::to_string(&JobEvent::Done).unwrap(), r#"{"event":"done"}"#);
        assert_eq!(
            serde_json::to_string(&JobEvent::Progress { percent: 42 }).unwrap(),
            r#"{"event":"progress","percent":42}"#
        );
        assert_eq!(
            serde_json::to_string(&JobEvent::Output { file: "/tmp/a.mp4".to_string() }).unwrap(),
            r#"{"event":"output","file":"/tmp/a.mp4"}"#
        );
        assert_eq!(
            serde_json::to_string(&JobEvent::Error { message: "x".to_string() }).unwrap(),
            r#"{"event":"error","message":"x"}"#
        );
    }

    #[test]
    fn preset_ghi_de_danh_sach_cu() {
        let mut doc = Project::new("T");
        doc.options.presets = vec![PresetChoice { id: "sd".to_string(), custom_width: None, custom_height: None,
            max_duration_sec: None, recommended_sec: None }];
        apply_presets(&mut doc, &[]);
        assert_eq!(doc.options.presets.len(), 1);
        apply_presets(&mut doc, &["hd".to_string(), "square".to_string()]);
        let ids: Vec<&str> = doc.options.presets.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["hd", "square"]);
        assert!(doc.options.presets.iter().all(|c| c.custom_width.is_none() && c.custom_height.is_none()));
    }

    #[test]
    fn duong_dan_tuong_doi_tinh_tu_thu_muc_chay() {
        let cwd = std::env::current_dir().unwrap();
        assert_eq!(absolute(Path::new("a/b.json")), cwd.join("a/b.json"));
        assert_eq!(absolute(&cwd), cwd);
    }

    #[test]
    fn doc_du_an_bao_loi_khi_thieu_file() {
        let missing = std::env::temp_dir().join(format!("rvm_cli_test_khong_co_{}.json", std::process::id()));
        let err = load_project(&missing).unwrap_err();
        assert!(err.starts_with("Không đọc được"), "{err}");
    }
}
