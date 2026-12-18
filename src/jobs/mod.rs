//! Quản lý trạng thái job (giai đoạn 2): 1 **job cha** = 1 lần upload
//! (n video + 1 audio + danh sách preset), chứa N **job con** — mỗi job con
//! render 1 preset qua pipeline 3 bước:
//!
//! 1. Chuẩn hoá từng clip (bỏ audio, đồng nhất WxH/fps/pix_fmt).
//! 2. Ghép chuỗi (concat hoặc xfade).
//! 3. Lặp chuỗi cho hết audio + ghép audio radio + cắt `-t`.
//!
//! Job cha chạy nền bằng `tokio::spawn`, các job con render SONG SONG với
//! giới hạn đồng thời (Semaphore — mặc định ncpu/2, tối đa 4; ép bằng biến
//! môi trường `RVM_PART_PARALLEL`) để các ffmpeg không giành CPU lẫn nhau.
//! Cancel job cha huỷ token cha → mọi ffmpeg con đang chạy bị kill đồng loạt.

mod cleanup;
mod filters;
mod model;
mod post;
mod prepare;
mod queue;
mod manifest;
mod run;
mod srt;

#[cfg(test)]
mod test_support;

#[cfg(test)]
mod cleanup_tests;

#[cfg(test)]
mod filters_tests;

#[cfg(test)]
mod model_tests;

#[cfg(test)]
mod post_tests;

#[cfg(test)]
mod prepare_tests;

#[cfg(test)]
mod queue_tests;

pub use cleanup::{workspace_dir, library_dir, job_dir_abs, cleanup_orphan_job_dirs};
pub use model::{
    Uploads,
    AudioOptions,
    PresetChoice,
    JobOptions,
    JobRequest,
    AudioTrim,
    MixOptions,
    JobStatus,
    ChildPart,
    ChildJob,
    RetryPayload,
    Job,
    JobErrorKind,
    JobEvent,
    JobStatusResponse,
};
#[allow(unused_imports)]
pub use model::SplitOptions;
pub use model::SPLIT_STRATEGIES;
#[allow(unused_imports)] // chỉ dùng trong test golden
pub use model::PartTitlePart;
pub use queue::JobStore;
pub(crate) use manifest::PartsManifest;
#[allow(unused_imports)]
pub use queue::{parse_max_jobs, parent_progress};
pub(crate) use prepare::{ClipInfo, merge_audios, mix_audio, original_size_mismatch, plan_splits_for_job};
#[cfg(test)]
use post::read_with_fallback;
use prepare::{part_out_duration, parts_for, PreparedOriginal, PreparedJob, prepare_job};
#[cfg(test)]
use prepare::needs_split;
#[cfg(test)]
use cleanup::cleanup_orphans_in;
pub(crate) use filters::{registry_safe, ChainOpts, build_common_chain, build_overlay_spec};
use queue::{PartResult, drain_preset_results};
pub(crate) use queue::part_parallel;
pub(crate) use srt::{asr_render_opts, generate_srt_auto, asr_online_segments, cut_to_wav16k};
use post::{generate_side_files, library_taken_display_names, headless_save, library_save, write_outputs_zip};
pub(crate) use post::AsrRenderOpts;
#[allow(unused_imports)]
pub(crate) use srt::srt_time;
#[allow(unused_imports)]
pub(crate) use run::is_cancelled;
pub(crate) use run::{PresetError, run_final_pass, run_step, fail, fail_input};
use filters::{
    common_frame, danh_sach_phan, part_title_full, part_title_of, prepare_original_chain, render_audio_only,
    render_preset_from_chain, render_preset_original,
};
#[cfg(test)]
use filters::output_filename;
#[cfg(test)]
pub use srt::extract_json_object_for_test;
pub use run::run_job;
use run::RenderDone;
use cleanup::cleanup_job_dir;

#[cfg(test)]
use test_support::{job_with_children, job_with_children_setlabel, target};
