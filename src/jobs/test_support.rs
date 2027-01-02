//! Helper dùng chung của các file test trong thư mục `jobs` và của test
//! cần một `Job` mẫu (`crate::batch`; nguyên văn từ module test cũ của `jobs.rs`).


use super::*;

use uuid::Uuid;

use crate::presets::{RenderTarget};

/// Job cha mẫu có label tuỳ ý — dùng cho test hàng đợi C4.
pub(crate) fn job_with_children_setlabel(id: &Uuid, label: &str) -> Job {
    let mut j = job_with_children();
    j.id = *id;
    j.label = label.to_string();
    j
}

/// Job cha mẫu với 3 job con để tái dùng trong các test vòng đời.
pub(crate) fn job_with_children() -> Job {
    let mk = |preset: &str| ChildJob {
        key: preset.into(),
        preset_id: preset.into(),
        label: preset.into(),
        status: JobStatus::Queued,
        progress: 0.0,
        error: None,
        filename: None,
        part: None,
    };
    Job {
        id: Uuid::new_v4(),
        status: JobStatus::Queued,
        progress: 0.0,
        error: None,
        asr: None,
        zip: None,
        done_count: 0,
        total_count: 0,
        children: vec![mk("tiktok"), mk("fb"), mk("yt")],
        cancel: None,
        name_plan: crate::naming::OutputNamePlan::default_plan("", false, "2026-01-01"),
        finalizing: false,
        notes: Vec::new(),
        encoder: Default::default(),
        preview: false,
        seq: 0,
        label: "Xuất video".into(),
        retry: None,
        resume_skip: None,
        resume_outputs: None,
        error_kind: JobErrorKind::Render,
    }
}

pub(crate) fn target(id: &str, max: Option<u64>) -> RenderTarget {
    RenderTarget {
        preset_id: id.into(),
        label: id.into(),
        width: Some(1080),
        height: Some(1920),
        fps: 30,
        max_duration_sec: max,
    }
}
