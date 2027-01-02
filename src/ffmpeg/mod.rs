//! Xây dựng lệnh ffmpeg và chạy ffprobe/ffmpeg qua `tokio::process::Command`.
//!
//! Giai đoạn 2 — pipeline 3 bước:
//! 1. **Chuẩn hoá** từng clip về cùng kích thước/fps/pix_fmt (`build_normalize_args`)
//!    để concat được với nhau (concat demuxer yêu cầu các đoạn đồng nhất).
//! 2. **Ghép** các clip đã chuẩn hoá thành 1 chuỗi: concat demuxer (`build_concat_args`)
//!    hoặc chuỗi `xfade` khi có chuyển cảnh (`build_xfade_args`).
//! 3. **Hoàn thiện** (`build_final_args`): lặp chuỗi cho hết audio, map audio
//!    radio (bỏ tiếng gốc), volume/fade, cắt `-t <audio_duration>`.
//!
//! Lọc hình ảnh của bước 1 được tạo bởi [`build_filter_complex`] — hàm thuần,
//! có unit test cho từng preset × từng chế độ khớp khung.

mod args;
mod audio;
mod probe;
mod progress;
mod sidecar;
mod video;

#[cfg(test)]
mod args_tests;

#[cfg(test)]
mod audio_tests;

#[cfg(test)]
mod progress_tests;

#[cfg(test)]
mod sidecar_tests;

#[cfg(test)]
mod video_tests;

use audio::{CUT_FADE_IN, CUT_FADE_OUT};
pub use sidecar::{
    ffmpeg_bin,
    ffprobe_bin,
    HostOs,
    ensure_bins,
    tool_missing_message,
    tool_version,
    which_in_path,
    run_ffmpeg,
    run_ffmpeg_capture_stderr,
};
#[allow(unused_imports)]
pub use sidecar::{ffmpeg_install_hint, missing_ffmpeg_message, bin_search_dirs, FfmpegOutcome};
#[cfg(test)]
use sidecar::{bung_zip_entry, cac_nguon_tai_ffmpeg, don_dep_hong, tai_theo_nguon};
pub use video::{
    FitMode,
    build_fit_filter,
    build_normalize_args,
    validate_xfade_transition,
    validate_xfade,
    build_concat_args,
    build_xfade_args,
    concat_list_content,
    loop_crossfade_sec,
    needs_loop,
    video_phase,
    build_loop_unit_args,
};
pub use probe::{MediaInfo, probe};
#[allow(unused_imports)]
pub use video::{build_filter_complex, XFADE_TRANSITIONS, LOOP_CROSSFADE_MIN_CHAIN_SEC, loop_unit_filter};
#[allow(unused_imports)]
pub use args::{EncodeProfile, encode_profile, with_final_scale};
pub use args::{
    out_duration,
    build_final_args,
    AudioSegment,
    PassTweaks,
    limit_args_duration,
    with_x264_preset,
    build_final_args_with_segment,
    build_final_args_tweaked,
    build_mp3_args,
};
#[allow(unused_imports)]
pub use audio::{
    TRIM_FADE_IN_SEC,
    TRIM_FADE_OUT_SEC,
    TRIM_MIN_SEC,
    trim_filter_chain,
    BGM_FADE_IN_SEC,
    BGM_FADE_OUT_SEC,
    LOUDNORM_TP,
    LOUDNORM_LRA,
    db_to_linear,
    radio_filter_chain,
    bgm_filter_chain,
    bgm_filters,
    bgm_window_chain,
    ducking_filter,
    loudnorm_filter,
    audio_mix_filter_complex,
    mix_duration,
};
pub use audio::{
    trimmed_len,
    build_audio_merge_args,
    build_audio_merge_args_with,
    merge_output_name,
    intermediate_bytes_per_sec,
    AUDIO_INTERMEDIATES,
    validate_audio_trim,
    Ducking,
    LoudnormMeasured,
    Loudnorm,
    AudioMixSpec,
    MixWindow,
    build_audio_mix_args,
    build_audio_mix_measure_args,
    parse_loudnorm_measure,
};
use progress::parse_progress_line;
#[cfg(test)]
use progress::parse_timecode;
