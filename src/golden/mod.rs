//! Test golden cho các hàm dựng lệnh ffmpeg (hàm THUẦN — không chạy ffmpeg).
//!
//! Mỗi tổ hợp tuỳ chọn tiêu biểu (mọi preset × 3 chế độ khung, nhiều clip +
//! xfade, lặp crossfade, trim, chia phần, nhạc nền + ducking + loudnorm, chữ/
//! phụ đề/watermark/visualizer/thanh tiến độ, encoder CPU, bản xem thử 10
//! giây, MP3) cho ra danh sách tham số lệnh hoặc chuỗi filter. Kết quả được
//! ghi vào `tests/golden/<nhóm>.json`, mỗi case một dòng.
//!
//! - Test thường (`golden_khop_vector_da_ghi`) CHỈ so sánh với vector đã
//!   ghi: lệch phần tử nào, đổi thứ tự hay đổi tên case đều fail, kèm diff
//!   `-`/`+` của từng case.
//! - Sinh lại vector khi CÓ Ý đổi lệnh ffmpeg (và review diff của file JSON
//!   trước khi commit): `cargo test -- --ignored regen_golden`.
//!
//! Vector không phụ thuộc máy hay hệ điều hành: đường dẫn là đường dẫn giả
//! lập cố định; thư mục tạm (chỗ ghi file chữ cho `drawtext textfile=`, file
//! SRT, file font giả) được thay bằng `<job>`. Font dùng file giả trong thư
//! mục tạm vì font mặc định của máy cho đường dẫn và metric khác nhau giữa
//! các máy.

mod audio;
mod final_pass;
mod filters;
mod video;

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::textover::escape_filter_path;

/// File SRT giả lập cho các case có phụ đề (nội dung cố định).
const SRT: &str = "1\n00:00:01,000 --> 00:00:04,500\nXin chào quý vị thính giả\n\n2\n00:00:04,500 --> 00:00:08,250\nĐây là bản tin radio buổi sáng\n";

/// Một file vector: tên file (không đuôi) + các case theo thứ tự cố định.
struct GoldenFile {
    name: &'static str,
    cases: Vec<Value>,
}

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("golden")
}

/// Thư mục tạm dùng chung cho các case có ghi file (font giả, SRT, file chữ).
fn job_dir() -> PathBuf {
    let dir = std::env::temp_dir().join("rvm_golden_jobs");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("fonts")).expect("tạo thư mục tạm cho golden");
    // Font giả: build_overlay_spec chỉ cần file tồn tại (metric đọc ra None).
    std::fs::write(dir.join("fonts").join(final_pass::FONT_ID), b"golden: file font gia lap").unwrap();
    std::fs::write(dir.join("phu_de.srt"), SRT).unwrap();
    dir
}

/// Thay đường dẫn tạm (dạng đã escape cho filtergraph) bằng `<job>`.
fn norm(s: &str, dir_esc: &str) -> String {
    s.replace(dir_esc, "<job>")
}

/// Case dạng danh sách tham số lệnh.
fn args(name: impl Into<String>, list: Vec<String>) -> Value {
    json!({ "name": name.into(), "args": list })
}

/// Case dạng chuỗi filter / văn bản.
fn text(name: impl Into<String>, s: impl Into<String>) -> Value {
    json!({ "name": name.into(), "text": s.into() })
}

/// Case dạng số / JSON (kết quả hàm tính toán).
fn value(name: impl Into<String>, v: Value) -> Value {
    json!({ "name": name.into(), "value": v })
}

/// Dựng toàn bộ case của mọi nhóm vector.
async fn collect() -> Vec<GoldenFile> {
    let dir = job_dir();
    let dir_esc = escape_filter_path(&dir).into_owned();
    vec![
        GoldenFile { name: "final_pass", cases: final_pass::cases(&dir, &dir_esc).await },
        GoldenFile { name: "ffmpeg_video", cases: video::cases() },
        GoldenFile { name: "ffmpeg_audio", cases: audio::cases() },
        GoldenFile { name: "filters", cases: filters::cases() },
    ]
}

/// Diff hai danh sách chuỗi theo LCS: chỉ in phần tử bị bỏ (`-`) hoặc thêm
/// (`+`), kèm vị trí trong danh sách tương ứng. Rỗng = khớp tuyệt đối.
fn diff_list(recorded: &[&str], current: &[&str]) -> Vec<String> {
    let (n, m) = (recorded.len(), current.len());
    let mut lcs = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i][j] = if recorded[i] == current[j] {
                1 + lcs[i + 1][j + 1]
            } else {
                lcs[i + 1][j].max(lcs[i][j + 1])
            };
        }
    }
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if recorded[i] == current[j] {
            i += 1;
            j += 1;
        } else if lcs[i + 1][j] >= lcs[i][j + 1] {
            out.push(format!("- [{i}] {}", recorded[i]));
            i += 1;
        } else {
            out.push(format!("+ [{j}] {}", current[j]));
            j += 1;
        }
    }
    while i < n {
        out.push(format!("- [{i}] {}", recorded[i]));
        i += 1;
    }
    while j < m {
        out.push(format!("+ [{j}] {}", current[j]));
        j += 1;
    }
    if !out.is_empty() {
        let head = format!("args: vector ghi {n} phần tử, code đang dựng {m} phần tử — {} khác biệt:", out.len());
        out.insert(0, head);
    }
    out
}

/// So một case đã ghi với case code đang dựng → các dòng khác biệt (rỗng = khớp).
fn diff_case(recorded: &Value, current: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let name = |v: &Value| v.get("name").and_then(Value::as_str).unwrap_or("<thiếu tên>").to_string();
    if name(recorded) != name(current) {
        out.push(format!("- tên case: \"{}\"", name(recorded)));
        out.push(format!("+ tên case: \"{}\"", name(current)));
    }
    for key in ["args", "text", "value"] {
        match (recorded.get(key), current.get(key)) {
            (Some(Value::Array(e)), Some(Value::Array(a))) => {
                let e: Vec<&str> = e.iter().filter_map(Value::as_str).collect();
                let a: Vec<&str> = a.iter().filter_map(Value::as_str).collect();
                out.extend(diff_list(&e, &a));
            }
            (Some(e), Some(a)) if e == a => {}
            (Some(e), Some(a)) => {
                out.push(format!("- {key}: {e}"));
                out.push(format!("+ {key}: {a}"));
            }
            (Some(e), None) => out.push(format!("- {key}: {e}")),
            (None, Some(a)) => out.push(format!("+ {key}: {a}")),
            (None, None) => {}
        }
    }
    out
}

/// Đọc một file vector đã ghi (mỗi case một dòng JSON).
fn load_recorded(name: &str) -> Vec<Value> {
    let path = golden_dir().join(format!("{name}.json"));
    let raw = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!("Không đọc được {}: {e}\n→ chạy `cargo test -- --ignored regen_golden` để sinh vector.", path.display())
    });
    raw.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("Vector {} hỏng: {e}", path.display())))
        .collect()
}

fn case_names(cases: &[Value]) -> Vec<String> {
    cases.iter().map(|c| c["name"].as_str().unwrap_or("").to_string()).collect()
}

#[tokio::test]
async fn golden_khop_vector_da_ghi() {
    let files = collect().await;
    let mut report = String::new();
    let (mut bad, mut compared, mut total) = (0usize, 0usize, 0usize);
    for f in &files {
        total += f.cases.len();
        let recorded = load_recorded(f.name);
        let (rn, cn) = (case_names(&recorded), case_names(&f.cases));
        if rn != cn {
            bad += 1;
            report += &format!("[{}] danh sách case khác (vector ghi {}, code dựng {}):\n", f.name, rn.len(), cn.len());
            for n in rn.iter().filter(|n| !cn.contains(n)) {
                report += &format!("  - case \"{n}\" có trong vector nhưng code không còn dựng\n");
            }
            for n in cn.iter().filter(|n| !rn.contains(n)) {
                report += &format!("  + case \"{n}\" code dựng nhưng vector chưa ghi\n");
            }
            if let Some(k) = (0..rn.len().min(cn.len())).find(|&k| rn[k] != cn[k]) {
                report += &format!("  … thứ tự khác từ vị trí {k}: vector ghi \"{}\", code dựng \"{}\"\n", rn[k], cn[k]);
            }
        }
        for (exp, act) in recorded.iter().zip(f.cases.iter()) {
            compared += 1;
            let d = diff_case(exp, act);
            if d.is_empty() {
                continue;
            }
            bad += 1;
            report += &format!("[{}] case \"{}\" LỆCH vector:\n", f.name, exp["name"].as_str().unwrap_or("?"));
            for line in d.iter().take(60) {
                report += &format!("  {line}\n");
            }
            if d.len() > 60 {
                report += &format!("  … còn {} dòng khác biệt nữa\n", d.len() - 60);
            }
        }
    }
    assert!(total >= 60, "golden phải có ít nhất 60 tổ hợp (hiện có {total})");
    assert!(
        bad == 0,
        "{bad} case lệch vector đã ghi (so sánh {compared} case, code đang dựng {total} case).\n{report}\
         \n→ Nếu thay đổi là CÓ Ý: `cargo test -- --ignored regen_golden` rồi review diff của tests/golden."
    );
}

/// Chứng minh bộ so sánh thật sự bắt được thay đổi (nếu nó im lặng thì toàn
/// bộ golden vô nghĩa).
#[test]
fn bo_so_sanh_phai_bat_duoc_thay_doi() {
    let recorded = load_recorded("final_pass");
    let sample = recorded
        .iter()
        .find(|c| c.get("args").is_some_and(Value::is_array))
        .expect("vector final_pass cần ít nhất một case args");

    // 1) Đổi một phần tử giữa danh sách.
    let mut a = sample.clone();
    let n = a["args"].as_array().map_or(0, Vec::len);
    assert!(n >= 2, "case mẫu cần ít nhất 2 phần tử");
    a["args"][n / 2] = json!("<đã đổi>");
    assert!(!diff_case(sample, &a).is_empty(), "đổi một phần tử phải bị bắt");

    // 2) Thêm / bớt phần tử.
    let mut b = sample.clone();
    b["args"].as_array_mut().expect("args là mảng").push(json!("-them"));
    assert!(!diff_case(sample, &b).is_empty(), "thêm phần tử phải bị bắt");
    let mut c = sample.clone();
    c["args"].as_array_mut().expect("args là mảng").pop();
    assert!(!diff_case(sample, &c).is_empty(), "bớt phần tử phải bị bắt");

    // 3) Đổi tên case.
    let mut d = sample.clone();
    d["name"] = json!("<tên khác>");
    assert!(diff_case(sample, &d).iter().any(|l| l.contains("tên case")), "đổi tên case phải bị bắt");

    // 4) Hai case giống hệt nhau → không có khác biệt.
    assert!(diff_case(sample, &sample.clone()).is_empty());

    // 5) Case dạng chuỗi.
    if let Some(t) = recorded.iter().find(|c| c.get("text").is_some_and(Value::is_string)) {
        let mut e = t.clone();
        e["text"] = json!("<đã đổi>");
        assert!(!diff_case(t, &e).is_empty(), "đổi chuỗi phải bị bắt");
    }
}

/// Sinh lại toàn bộ vector — CHỈ chạy tay khi có ý đổi lệnh ffmpeg:
/// `cargo test -- --ignored regen_golden`, rồi review diff của `tests/golden`.
#[test]
#[ignore = "chỉ chạy tay: cargo test -- --ignored regen_golden"]
fn regen_golden() {
    let files = tokio::runtime::Runtime::new().unwrap().block_on(collect());
    std::fs::create_dir_all(golden_dir()).unwrap();
    let mut total = 0usize;
    for f in files {
        let path = golden_dir().join(format!("{}.json", f.name));
        let mut out = String::new();
        for c in &f.cases {
            out.push_str(&serde_json::to_string(c).unwrap());
            out.push('\n');
        }
        std::fs::write(&path, out).unwrap();
        println!("{}: {} case", path.display(), f.cases.len());
        total += f.cases.len();
    }
    println!("đã ghi {total} case vào {}", golden_dir().display());
}
