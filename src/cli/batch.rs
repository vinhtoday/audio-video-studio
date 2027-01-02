//! Xuất lần lượt nhiều dự án. Mỗi dự án vẫn dùng giới hạn song song của JobStore.
//! K5: trạng thái lô bền vững (`<out>/.rvm-batch.json`, xem `cli/state.rs`) để
//! `--resume` tiếp tục sau khi tắt máy — chỉ render lại phần thiếu / lỗi.

use super::*;
use serde_json::json;

/// check_request đã đo các file radio khi có trim và đã kiểm nhạc nền.
/// Bổ sung kiểm tra stream còn lại mà không tạo workspace hoặc chạy job.
pub(super) async fn preflight(sink: &mut Out, req: &JobRequest, plan: &routes::ExportPlan) -> i32 {
    if plan.options.audio_trim.is_empty() {
        for (i, path) in req.audio_paths.iter().enumerate() {
            match ffmpeg::probe(path).await {
                Ok(info) if info.has_audio && info.duration > 0.0 => {}
                Ok(_) => return input_fail(sink, &format!("File audio thứ {} không hợp lệ.", i + 1)),
                Err(e) => return input_fail(sink, &format!("{}: {e:#}", path.display())),
            }
        }
    }
    for (i, path) in req.video_paths.iter().enumerate() {
        match ffmpeg::probe(path).await {
            Ok(info) if info.has_video => {}
            Ok(_) => return input_fail(sink, &format!("File video thứ {} không có video.", i + 1)),
            Err(e) => return input_fail(sink, &format!("{}: {e:#}", path.display())),
        }
    }
    let variants = plan.variants.len();
    let presets = plan.children.len();
    if sink.json {
        println!("{}", json!({
            "event": "plan", "index": sink.index, "variants": variants, "presets": presets,
        }));
    } else if !sink.quiet {
        println!("Hợp lệ, {variants} bộ × {presets} preset trước khi chia phần.");
    }
    EXIT_OK
}

/// Dữ liệu cho cảnh báo đĩa của CẢ LÔ — tính MỘT lần, ngay trước dự án đầu
/// tiên chạy thật (sau khi thư mục tạm đã được chốt, vì ffprobe có thể tạo
/// fonts.conf trong thư mục dữ liệu): file đích của mọi dự án còn phải xuất
/// cộng dồn trên cùng một ổ, còn file tạm chỉ cần chùa cho dự án lớn nhất vì
/// các dự án chạy lần lượt và tạm bị dọn sau mỗi dự án. Chỉ NHẮC — không
/// chặn: phép ước lượng thô, và mỗi dự án vẫn có lượt kiểm tra chặt
/// (`check_disk_space`) ngay trước khi vào hàng đợi.
pub(crate) struct DiskPlanner {
    projects: Vec<PathBuf>,
    presets: Vec<String>,
    /// Bản chụp trạng thái lô lúc đầu (dự án đã xong ở lần trước không tốn chỗ).
    state: state::BatchState,
    out: PathBuf,
}

impl DiskPlanner {
    pub(super) fn new(projects: &[PathBuf], presets: &[String], state: &state::BatchState, out: &Path) -> Self {
        Self { projects: projects.to_vec(), presets: presets.to_vec(), state: state.clone(), out: out.to_path_buf() }
    }

    async fn estimate(&self, registry: &Registry) -> Option<(u64, u64, usize)> {
        let (mut sum_output, mut max_temp, mut count) = (0u64, 0u64, 0usize);
        for project in &self.projects {
            let Ok((root, mut doc, _)) = load_project(project) else { continue };
            apply_presets(&mut doc, &self.presets);
            let fp = project_fingerprint(&root, &doc);
            if self.state.get(&absolute(project)).is_some_and(|p| p.fingerprint == fp && p.all_done()) {
                continue; // --resume: dự án đã xong, không tốn thêm chỗ
            }
            let req = doc.to_job_request(&root);
            let need = routes::estimate_disk_need(&req, &doc.options, registry, false).await;
            sum_output = sum_output.saturating_add(need.output_bytes);
            max_temp = max_temp.max(need.temp_bytes);
            count += 1;
        }
        (count > 0).then_some((sum_output, max_temp, count))
    }

    /// In sự kiện `disk_plan` (JSON) và cảnh báo khi đĩa có thể không đủ.
    pub(crate) async fn run(self, registry: &Registry, sink: &mut Out) {
        let Some((sum_output, max_temp, count)) = self.estimate(registry).await else { return };
        let need = sum_output.saturating_add(max_temp);
        let Ok(free) = crate::storage::disk_free_bytes(&self.out) else { return };
        let short = free < need;
        if sink.json {
            println!("{}", json!({
                "event": "disk_plan", "index": 0, "projects": count,
                "free_bytes": free, "output_bytes": sum_output, "temp_bytes": max_temp, "need_bytes": need, "short": short,
            }));
        }
        if short {
            let message = format!(
                "Ổ đĩa có thể không đủ cho cả lô: {count} dự án còn phải xuất ước cần khoảng {:.1} GB (đích {:.1} GB + tạm lớn nhất {:.1} GB) nhưng chỉ còn {:.1} GB trống. Lô có thể dừng ở giữa — phần đã xuất vẫn được giữ; dọn chỗ rồi chạy `--resume`.",
                need as f64 / 1e9, sum_output as f64 / 1e9, max_temp as f64 / 1e9, free as f64 / 1e9
            );
            if sink.json {
                println!("{}", json!({"event": "disk_warning", "index": 0, "message": message}));
            } else {
                eprintln!("CẢNH BÁO: {message}");
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn run(
    projects: Vec<PathBuf>,
    out: Option<PathBuf>,
    presets: Vec<String>,
    json: bool,
    quiet: bool,
    dry_run: bool,
    fail_fast: bool,
    resume: bool,
) -> i32 {
    let mut session = Session::new(quiet);
    let total = projects.len();
    let mut succeeded = 0;
    let mut failed = 0;
    let mut outputs = 0;
    let mut reused = 0;
    let mut exit_code = EXIT_OK;
    let projects_abs: Vec<PathBuf> = projects.iter().map(|p| absolute(p)).collect();
    // K5: trạng thái bền vững của lô — đọc khi --resume (giữ đầu việc + vân tay
    // từng dự án); nằm trong bộ nhớ tới dự án đầu tiên chạy thật mới ghi xuống.
    let out_abs = out.as_deref().map(absolute).filter(|_| !dry_run);
    let (state_path, mut state) = match out_abs.as_deref() {
        Some(out) => {
            let path = state::BatchState::path(out);
            let old = if resume { state::BatchState::load(&path) } else { None };
            let old = old.filter(|o| o.out == *out);
            (Some(path), Some(state::BatchState::new(out, (!presets.is_empty()).then(|| presets.clone()), &projects_abs, old)))
        }
        None => (None, None),
    };
    if resume && state_path.as_deref().and_then(state::BatchState::load).is_none() {
        if json {
            println!("{}", json!({"event": "resume", "index": 0, "reused": 0, "note": "chưa có trạng thái lô — chạy như lô mới."}));
        } else if !quiet {
            eprintln!("--resume: chưa có trạng thái lô — chạy như lô mới.");
        }
    }
    // Cảnh báo đĩa của cả lô: tính một lần ngay trước dự án đầu tiên chạy
    // thật (xem `run_jobs` — sau khi thư mục tạm đã được chốt).
    session.planner = state.as_ref().zip(out_abs.as_deref()).map(|(s, out)| DiskPlanner::new(&projects, &presets, s, out));
    let mut sink = Out { json, quiet, outputs: 0, reused: 0, index: None };
    for (offset, project) in projects.iter().enumerate() {
        if session.stop.is_cancelled() {
            exit_code = EXIT_INTERRUPTED;
            break;
        }
        let index = offset + 1;
        if json {
            println!("{}", json!({
                "event": "project_start", "index": index, "project": project, "total": total, "resume": resume,
            }));
        } else if !quiet {
            eprintln!("[{index}/{total}] {}", project.display());
        }
        sink.outputs = 0;
        sink.reused = 0;
        sink.index = Some(index);
        let batch = match (state.as_mut(), state_path.as_deref()) {
            (Some(s), Some(p)) if !dry_run => Some(BatchProject { state: s, path: p.to_path_buf() }),
            _ => None,
        };
        let code = render_project(&mut session, &mut sink, project, out.as_deref(), &presets, dry_run, batch).await;
        outputs += sink.outputs;
        reused += sink.reused;
        if code == EXIT_OK {
            succeeded += 1;
        } else {
            failed += 1;
        }
        if json {
            println!("{}", json!({
                "event": "project_end", "index": index, "exit_code": code, "outputs": sink.outputs, "reused": sink.reused,
            }));
        }
        // 130 (ngắt) ưu tiên hơn 2 (render), rồi 1 (đầu vào), cuối cùng 0.
        exit_code = exit_code.max(code);
        if session.stop.is_cancelled() || code == EXIT_INTERRUPTED {
            exit_code = EXIT_INTERRUPTED;
            break;
        }
        if fail_fast && code != EXIT_OK {
            break;
        }
    }

    let skipped = total - succeeded - failed;
    let kept = if reused > 0 { format!(", {reused} phần đã có được giữ lại") } else { String::new() };
    if json {
        println!("{}", json!({
            "event": "batch_end", "total": total, "succeeded": succeeded, "failed": failed,
            "skipped": skipped, "outputs": outputs, "reused": reused, "exit_code": exit_code, "dry_run": dry_run, "resume": resume,
        }));
    } else if !quiet {
        eprintln!("Tổng cộng {total} dự án, {succeeded} thành công, {failed} lỗi, {skipped} bỏ qua, {outputs} file{kept}.");
    }
    exit_code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_keeps_order_and_paths_with_equals() {
        let args = ["batch", "Tập=01.json", "--out=out", "b.json", "--preset", "audio_only",
            "--fail-fast", "--json", "-q"];
        assert_eq!(parse_args(&args).unwrap(), Command::Batch {
            projects: vec!["Tập=01.json".into(), "b.json".into()],
            out: Some("out".into()),
            presets: vec!["audio_only".into()],
            json: true,
            quiet: true,
            fail_fast: true,
            dry_run: false,
            resume: false,
        });
        assert!(parse_args(&["batch", "p.json", "--dry-run"]).is_ok());
        assert_eq!(parse_args(&["batch", "p.json", "--out", "o", "--resume"]).unwrap(),
            Command::Batch { projects: vec!["p.json".into()], out: Some("o".into()), presets: vec![], json: false, quiet: false,
                fail_fast: false, dry_run: false, resume: true });
    }

    #[test]
    fn batch_rejects_incomplete_options() {
        let bad: &[&[&str]] = &[
            &["batch"],
            &["batch", "--dry-run"],
            &["batch", "a.json"],
            &["batch", "a.json", "--out", "--json"],
            &["batch", "a.json", "--out=", "b.json"],
            &["batch", "a.json", "--out", "out", "--preset=,"],
            &["batch", "a.json", "--dry-run=false"],
            &["batch", "a.json", "--out", "o", "--dry-run", "--resume"],
            &["render", "a.json", "--fail-fast"],
            &["render", "a.json", "--resume"],
            &["validate", "a.json", "--dry-run"],
        ];
        for args in bad {
            assert!(parse_args(args).is_err(), "{args:?}");
        }
    }
}
