//! Test schema: đọc / kiểm tra project.json (nguyên văn từ module `tests`
//! của `project.rs`).


use super::*;

use std::path::{Path};

use serde_json::Value;

use crate::jobs::{JobOptions};
use crate::jobs::{AudioTrim};
use crate::textover::{FontChoice};

// ---------------------------------------------------------------------
// Schema: đọc / kiểm tra
// ---------------------------------------------------------------------

#[test]
fn doc_hop_le() {
    let root = sample_dir("hop_le");
    let options = format!("{{\"presets\": {PRESETS}, \"output_name\": \"Tập 1\", \"volume\": 80}}");
    let (p, warnings) = parse_project(&doc(&sample_inputs(), &options)).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(p.version, 1);
    assert_eq!(p.name, "Kênh Radio Đêm");
    assert_eq!(p.inputs.videos.len(), 2);
    assert_eq!(p.inputs.videos[0].label.as_deref(), Some("Quảng cáo.mp4"));
    assert_eq!(p.inputs.videos[1].display_name(), "video_001.mp4");
    assert_eq!(p.inputs.audios[0].display_name(), "Tập 1.mp3");
    assert_eq!(p.inputs.bgm.as_ref().map(|f| f.path.as_str()), Some("media/bgm.mp3"));
    assert_eq!(p.inputs.subtitle.as_ref().map(|f| f.path.as_str()), Some("media/sub.srt"));
    assert_eq!(p.inputs.logo.as_ref().map(|f| f.path.as_str()), Some("media/logo.png"));
    assert_eq!(p.inputs.font.as_ref().map(|f| f.path.as_str()), Some("media/Roboto.ttf"));
    assert_eq!(p.options.presets.len(), 2);
    assert_eq!(p.options.output_name.as_deref(), Some("Tập 1"));
    assert_eq!(p.options.audio().volume, 80.0);
    assert_eq!(p.options.audio().fade_out, 0.0, "field không khai nhận giá trị mặc định");
    let issues = p.validate(&root);
    assert!(issues.is_ok(), "{issues:?}");
    assert!(issues.warnings.is_empty(), "{issues:?}");
    // Ghi ra rồi đọc lại được nguyên vẹn (kể cả "Tên sản phẩm").
    let again = Project::parse(&p.to_json()).unwrap().0;
    assert_eq!(again.inputs, p.inputs);
    assert_eq!(again.options.output_name.as_deref(), Some("Tập 1"));
    assert_eq!(again.options.audio().volume, 80.0);
}

#[test]
fn thieu_file_bao_loi_ro() {
    let root = tmp("thieu_file");
    std::fs::create_dir_all(root.join("media")).unwrap();
    touch(&root.join("media/audio_000.mp3"));
    let inputs = r#"{"videos":[{"path":"media/video_000.mp4"}],"audios":[{"path":"media/audio_000.mp3"}]}"#;
    let (p, _) = parse_project(&doc(inputs, &default_options())).unwrap();
    let issues = p.validate(&root);
    assert!(!issues.is_ok());
    assert_eq!(issues.errors.len(), 1, "{issues:?}");
    assert!(issues.errors[0].contains("File video thứ 1"), "{}", issues.errors[0]);
    assert!(issues.errors[0].contains("media/video_000.mp4"), "{}", issues.errors[0]);
    assert!(issues.errors[0].contains("không tồn tại"), "{}", issues.errors[0]);
    // File phụ (logo, nhạc nền…) thiếu cũng bị báo, kèm vai trò.
    let inputs2 = r#"{"audios":[{"path":"media/audio_000.mp3"}],"logo":{"path":"media/logo.png"}}"#;
    let (p2, _) = parse_project(&doc(inputs2, &default_options())).unwrap();
    assert!(p2.validate(&root).errors[0].starts_with("File logo:"), "{:?}", p2.validate(&root).errors);
    // Tạo đủ file còn thiếu → hợp lệ.
    touch(&root.join("media/video_000.mp4"));
    assert!(p.validate(&root).is_ok(), "{:?}", p.validate(&root));
    // Không có audio nào → lỗi.
    let (p3, _) = parse_project(&doc("{}", &default_options())).unwrap();
    assert!(p3.validate(&root).errors.iter().any(|e| e.contains("audio")), "{:?}", p3.validate(&root));
}

#[test]
fn version_la_bi_tu_choi() {
    let err = parse_project(r#"{"version":2,"inputs":{}}"#).unwrap_err();
    assert!(err.contains("Phiên bản dự án 2"), "{err}");
    assert!(err.contains("không được hỗ trợ"), "{err}");
    let err = parse_project(r#"{"version":99,"name":"x"}"#).unwrap_err();
    assert!(err.contains("99"), "{err}");
    // "1" dạng chuỗi → lỗi rõ ràng, không coi là phiên bản 1.
    let err = parse_project(r#"{"version":"1"}"#).unwrap_err();
    assert!(err.contains("\"version\" phải là số nguyên"), "{err}");
    // Thiếu version → coi là phiên bản 1.
    let (p, _) = parse_project("{}").unwrap();
    assert_eq!(p.version, 1);
    assert_eq!(p.name, "");
}

#[test]
fn truong_la_bi_bo_qua_va_canh_bao() {
    let text = r##"{"version":1,"name":"A","foo":1,
            "inputs":{"videos":[{"path":"a.mp4","ten":"x"}],"nhac":{"path":"n.mp3"}},
            "options":{"presets":[{"id":"p1","ten":"q"}],"volume":80,"volume2":1,
                       "split":{"mode":"split","cutz":1},"mix":{"foo":2},
                       "text":{"font":{"kind":"system","family":"Roboto"},
                               "accent_layer":{"color":"#fff","dx":1,"dy":2,"zzz":1},
                               "scenes":[{"content":"a","position":"top","xyz":3}]}}}"##;
    let (p, warnings) = parse_project(text).unwrap();
    let joined = warnings.join("\n");
    for expect in [
        "\"foo\"",
        "inputs.videos[0].ten",
        "inputs.nhac",
        "options.presets[0].ten",
        "options.volume2",
        "options.split.cutz",
        "options.mix.foo",
        "options.text.accent_layer.zzz",
        "options.text.scenes[0].xyz",
    ] {
        assert!(joined.contains(expect), "thiếu cảnh báo cho {expect}:\n{joined}");
    }
    assert_eq!(warnings.len(), 9, "{warnings:?}");
    // Trường hợp lệ vẫn được nhận đủ.
    assert_eq!(p.options.audio().volume, 80.0);
    assert_eq!(p.options.presets[0].id, "p1");
    assert_eq!(p.options.split.mode, "split");
    assert!(matches!(&p.options.text.font, FontChoice::System { family } if family == "Roboto"));
    // Field nội bộ (không nhận từ JSON) cũng được báo là trường lạ.
    let (_, warnings) = parse_project(r#"{"options":{"naming_date":"2026-01-01"}}"#).unwrap();
    assert!(warnings.iter().any(|w| w.contains("options.naming_date")), "{warnings:?}");
}

#[test]
fn khong_canh_bao_truong_hop_le() {
    // Mọi field mà job nhận nhưng bản serialize lại bỏ qua khi rỗng, cùng
    // các struct lồng — không được báo nhầm là trường lạ.
    let text = r#"{"presets":[{"id":"p1","custom_width":null}],
            "volume":80,"fade_out":1,"fast_mode":true,"quality":"high",
            "output_name":null,"audio_trim":[],"split":{"cuts":{"p1":[10,20]}},
            "output_pattern":"{ten}","merge_names":"a.mp4\tA",
            "audio":{"volume":90},
            "text":{"font":{"kind":"upload","id":"Roboto.ttf"},"scenes":[{"content":"a","start_sec":null}]},
            "subtitle":{"font":{"kind":"default"}}}"#;
    let v: Value = serde_json::from_str(text).unwrap();
    let parsed: JobOptions = serde_json::from_value(v.clone()).unwrap();
    let unknown = unknown_options_fields(&v, &parsed);
    assert!(unknown.is_empty(), "{unknown:?}");
    // Có khối `audio` lồng → nó thắng hoàn toàn so với dạng flat.
    assert_eq!(parsed.audio().volume, 90.0, "dạng lồng thắng dạng flat");
    assert_eq!(parsed.audio().fade_out, 0.0, "có khối lồng thì field flat bị bỏ qua");
    // Chỉ có dạng flat (như UI gửi) → đã gộp vào audio.
    let flat: JobOptions = serde_json::from_str(
        r#"{"presets":[],"volume":80,"fade_out":1,"fast_mode":true,"quality":"high"}"#,
    )
    .unwrap();
    assert_eq!(flat.audio().volume, 80.0);
    assert_eq!(flat.audio().fade_out, 1.0);
    assert!(flat.audio().fast_mode && flat.audio().quality == "high");
    // Danh sách "biết nhưng không serialize" không thối rữa: khi có giá
    // trị thì các field đó xuất hiện ở bản serialize (tên field còn tồn tại).
    let populated: JobOptions = serde_json::from_str(
        r#"{"presets":[],"output_name":"x","audio_trim":[{"index":0,"start":0,"end":1}],
               "output_pattern":"{ten}","merge_names":"a\tb","split":{"cuts":{"p1":[1]}}}"#,
    )
    .unwrap();
    let ser = serde_json::to_value(&populated).unwrap();
    for key in ["audio_trim", "output_pattern", "merge_names"] {
        assert!(ser.get(key).is_some(), "field {key} không còn serialize ra JSON");
    }
    assert!(ser["split"].get("cuts").is_some(), "split.cuts không còn serialize ra JSON");
    // `output_name` là ngoại lệ có chủ ý: JobOptions không bao giờ ghi ra
    // (template kênh không lưu tên sản phẩm) — project.json chèn riêng.
    assert!(ser.get("output_name").is_none(), "JobOptions không ghi tên sản phẩm");
    let mut doc = Project::new("Dự án");
    doc.options = populated;
    assert_eq!(doc.to_value()["options"]["output_name"], "x", "project.json giữ tên sản phẩm");
    assert_eq!(doc.to_json(), Project::parse(&doc.to_json()).unwrap().0.to_json(), "ghi ra đọc lại không đổi");
}

#[test]
fn path_traversal_bi_tu_choi() {
    let root = tmp("traversal");
    std::fs::create_dir_all(root.join("media")).unwrap();
    touch(&root.join("media/video_000.mp4"));
    touch(&root.join("media/audio_000.mp3"));
    let outside = tmp("traversal_outside");
    touch(&outside.join("video_000.mp3"));

    for bad in ["../video_000.mp4", "media/../../video_000.mp4", "media/../media/../../../audio_000.mp3"] {
        let inputs = format!(r#"{{"videos":[{{"path":"{bad}"}}],"audios":[{{"path":"media/audio_000.mp3"}}]}}"#);
        let (p, _) = parse_project(&doc(&inputs, &default_options())).unwrap();
        let issues = p.validate(&root);
        assert_eq!(issues.errors.len(), 1, "{bad}: {issues:?}");
        assert!(issues.errors[0].contains("path traversal"), "{bad}: {}", issues.errors[0]);
        // Đầu vào dựng ra không bao giờ trỏ ra ngoài thư mục dự án.
        let req = p.to_job_request(&root);
        assert!(req.video_paths[0].starts_with(&root), "{}", req.video_paths[0].display());
    }
    // `..` nằm gọn trong thư mục dự án vẫn hợp lệ.
    let inputs = r#"{"audios":[{"path":"media/../media/audio_000.mp3"}],"videos":[{"path":"./media/video_000.mp4"}]}"#;
    let (p, _) = parse_project(&doc(inputs, &default_options())).unwrap();
    assert!(p.validate(&root).is_ok(), "{:?}", p.validate(&root));
    assert_eq!(p.to_job_request(&root).audio_paths[0], root.join("media/audio_000.mp3"));
    // Đường dẫn rỗng / không có gì → lỗi rõ ràng.
    let (p, _) = parse_project(&doc(r#"{"audios":[{"path":"  "}]}"#, &default_options())).unwrap();
    assert!(p.validate(&root).errors[0].contains("đường dẫn rỗng"), "{}", p.validate(&root).errors[0]);

    // Đường dẫn tuyệt đối: nhận nhưng cảnh báo.
    let abs = outside.join("video_000.mp3");
    // Dựng JSON bằng serde_json (không format! thủ công): đường dẫn tuyệt đối trên
    // Windows chứa '\' — nhét thẳng vào chuỗi JSON sẽ thành escape không hợp lệ.
    let inputs = serde_json::json!({
        "videos": [{"path": abs.display().to_string()}],
        "audios": [{"path": "media/audio_000.mp3"}],
    })
    .to_string();
    let (p, _) = parse_project(&doc(&inputs, &default_options())).unwrap();
    let issues = p.validate(&root);
    assert!(issues.is_ok(), "{issues:?}");
    assert_eq!(issues.warnings.len(), 1, "{issues:?}");
    assert!(issues.warnings[0].contains("đường dẫn tuyệt đối"), "{}", issues.warnings[0]);
    assert_eq!(p.to_job_request(&root).video_paths[0], abs);

    // Symlink trong media/ trỏ ra ngoài → coi như path traversal.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&abs, root.join("media/link.mp4")).unwrap();
        let inputs = r#"{"videos":[{"path":"media/link.mp4"}],"audios":[{"path":"media/audio_000.mp3"}]}"#;
        let (p, _) = parse_project(&doc(inputs, &default_options())).unwrap();
        let issues = p.validate(&root);
        assert_eq!(issues.errors.len(), 1, "{issues:?}");
        assert!(issues.errors[0].contains("path traversal"), "{}", issues.errors[0]);
    }
}

#[test]
fn to_job_request_trim_split_mix() {
    let root = sample_dir("request");
    let options = r#"{"presets":[{"id":"tiktok_9x16"},{"id":"custom","custom_width":1080,"custom_height":1920}],
            "audio_trim":[{"index":0,"start":1.5,"end":20.25}],
            "split":{"mode":"split","label_enabled":true,"cuts":{"tiktok_9x16":[12.0]}},
            "mix":{"bgm_volume":30,"ducking":true,"loudnorm":true},
            "text":{"enabled":true,"content":"Xin chào","font":{"kind":"upload","id":"Roboto.ttf"}},
            "output_name":"Tập 1","output_pattern":"{ten} {phan}"}"#;
    let (p, warnings) = parse_project(&doc(&sample_inputs(), options)).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(p.validate(&root).is_ok(), "{:?}", p.validate(&root));
    let req = p.to_job_request(&root);

    // Trim giữ nguyên index/start/end.
    assert_eq!(req.options.audio_trim, vec![AudioTrim { index: 0, start: 1.5, end: 20.25 }]);
    // Split: chế độ chia + điểm cắt tay theo preset.
    assert!(req.options.split.enabled());
    assert!(req.options.split.label_enabled);
    assert_eq!(req.options.split.cuts.get("tiktok_9x16"), Some(&vec![12.0]));
    // Mix: nhạc nền + ducking + loudnorm.
    assert_eq!(req.options.mix.bgm_volume, 30.0);
    assert!(req.options.mix.ducking && req.options.mix.loudnorm);
    assert!(req.options.mix.needed(req.uploads.bgm.is_some()));
    // Phần còn lại của options đi nguyên vào job.
    assert_eq!(req.options.presets.len(), 2);
    assert_eq!(req.options.presets[1].custom_height, Some(1920));
    assert_eq!(req.options.output_name.as_deref(), Some("Tập 1"));
    assert_eq!(req.options.output_pattern.as_deref(), Some("{ten} {phan}"));

    // File: đúng đường dẫn đã giải theo thư mục dự án + đúng tên hiển thị.
    let media = |f: &str| root.join("media").join(f);
    assert_eq!(req.video_paths, vec![media("video_000.mp4"), media("video_001.mp4")]);
    assert_eq!(req.video_names, vec!["Quảng cáo.mp4", "video_001.mp4"]);
    assert_eq!(req.audio_paths, vec![media("audio_000.mp3")]);
    assert_eq!(req.audio_names, vec!["Tập 1.mp3"]);
    assert_eq!(req.uploads.bgm.as_deref(), Some(media("bgm.mp3").as_path()));
    assert_eq!(req.uploads.subtitle.as_deref(), Some(media("sub.srt").as_path()));
    assert_eq!(req.uploads.logo.as_deref(), Some(media("logo.png").as_path()));
    assert_eq!(req.uploads.fonts.get("Roboto.ttf"), Some(&media("Roboto.ttf")));
    // Id font trong options khớp đúng khóa của font trong uploads.
    match &req.options.text.font {
        FontChoice::Upload { id } => assert!(req.uploads.fonts.contains_key(id), "font \"{id}\" thiếu file"),
        other => panic!("font phải là upload, nhận được {other:?}"),
    }
    assert_eq!(req.input_paths().len(), 7);
}

#[test]
fn json_hong_khong_panic() {
    for bad in [
        "",
        "not json",
        "[]",
        "null",
        r#"{"version":1,"inputs":{"videos":"x"}}"#,
        r#"{"version":1,"options":5}"#,
        r#"{"version":1,"options":{"presets":"p1"}}"#,
        r#"{"version":1,"inputs":{"videos":[{"label":"không có path"}]}}"#,
        r#"{"version":1,"inputs":{"audios":[{"path":5}]}}"#,
    ] {
        assert!(parse_project(bad).is_err(), "phải báo lỗi, nhận được: {bad:?}");
    }
}

#[test]
fn output_dir_va_options_mac_dinh() {
    let root = Path::new("/tmp/p");
    let (p, _) = parse_project("{}").unwrap();
    assert_eq!(p.output_dir(root), root.join("out"));
    assert!(p.options.presets.is_empty());
    let (p, _) = parse_project(r#"{"outputs":"xu-at/xuat"}"#).unwrap();
    assert_eq!(p.output_dir(root), root.join("xu-at/xuat"));
    let (p, _) = parse_project(r#"{"outputs":"/var/out"}"#).unwrap();
    assert_eq!(p.output_dir(root), Path::new("/var/out"));
    // Khối options thiếu field: nhận giá trị mặc định, không lỗi cấu trúc.
    let (p, warnings) = parse_project(r#"{"options":{"volume":80}}"#).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(p.options.audio().volume, 80.0);
    assert!(p.options.presets.is_empty());
    // Dự án mới + thời điểm sửa.
    let mut p = Project::new("  Kênh một  ");
    assert_eq!(p.name, "Kênh một");
    assert_eq!(p.version, PROJECT_VERSION);
    assert!(p.created_at.ends_with('Z') && p.updated_at == p.created_at);
    p.updated_at.clear();
    p.touch();
    assert!(!p.updated_at.is_empty());
}
