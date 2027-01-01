//! Xuất lần lượt nhiều dự án. Mỗi dự án vẫn dùng giới hạn song song của JobStore.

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

pub(super) async fn run(
    projects: Vec<PathBuf>,
    out: Option<PathBuf>,
    presets: Vec<String>,
    json: bool,
    quiet: bool,
    dry_run: bool,
    fail_fast: bool,
) -> i32 {
    let mut session = Session::new(quiet);
    let total = projects.len();
    let mut succeeded = 0;
    let mut failed = 0;
    let mut outputs = 0;
    let mut exit_code = EXIT_OK;
    for (offset, project) in projects.iter().enumerate() {
        if session.stop.is_cancelled() {
            exit_code = EXIT_INTERRUPTED;
            break;
        }
        let index = offset + 1;
        if json {
            println!("{}", json!({
                "event": "project_start", "index": index, "project": project, "total": total,
            }));
        } else if !quiet {
            eprintln!("[{index}/{total}] {}", project.display());
        }
        let mut sink = Out { json, quiet, outputs: 0, index: Some(index) };
        let code = render_project(&mut session, &mut sink, project, out.as_deref(), &presets, dry_run).await;
        outputs += sink.outputs;
        if code == EXIT_OK {
            succeeded += 1;
        } else {
            failed += 1;
        }
        if json {
            println!("{}", json!({
                "event": "project_end", "index": index, "exit_code": code, "outputs": sink.outputs,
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
    if json {
        println!("{}", json!({
            "event": "batch_end", "total": total, "succeeded": succeeded, "failed": failed,
            "skipped": skipped, "outputs": outputs, "exit_code": exit_code, "dry_run": dry_run,
        }));
    } else if !quiet {
        eprintln!("Tổng cộng {total} dự án, {succeeded} thành công, {failed} lỗi, {skipped} bỏ qua, {outputs} file.");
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
        });
        assert!(parse_args(&["batch", "p.json", "--dry-run"]).is_ok());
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
            &["render", "a.json", "--fail-fast"],
            &["validate", "a.json", "--dry-run"],
        ];
        for args in bad {
            assert!(parse_args(args).is_err(), "{args:?}");
        }
    }
}
