// export.js — Xuất video: dựng options/FormData, nút xuất, bộ mã hoá (C3).

import { $, closeVideoModal, hideError, showError, toast } from "./ui.js";
import { SETTINGS_KEY, restoreSettings, state } from "./state.js";
import { customPresetError, limitPayload } from "./presets.js";
import { manualCutsPayload, overLimitPlatformNames } from "./split.js";
import { buildJobForm, canPreview, syncPreviewPresetOptions } from "./preview.js";
import { estimateExportWarning, syncMergeControls } from "./mix.js";
import { startPolling } from "./progress.js";
import { collectCaptionOptions, collectCredits, collectThumbnailOptions, warnCreditsBeforeExport } from "./post.js";
import { collectOverlayOptions } from "./fonts.js";
// M3: thẻ tiêu đề từng phần.
import { payload as ptPayload } from "./part_title.js";
  // ======================================================= export
  function canExport() {
    // A1: chỉ chọn "Tách âm thanh" thì không cần video.
    const audioOnly = state.selectedPresets.size > 0
      && [...state.selectedPresets].every(id => id === "audio_only");
    return !state.busy
      && (state.clips.length > 0 || audioOnly)
      && state.audioFiles.length > 0
      && state.selectedPresets.size > 0
      && state.audioDuration > 0;
  }
  export function refreshExportButton() {
    syncMergeControls(); // C4: nhãn chế độ ghép theo số file hiện tại
    $("btn-export").disabled = !canExport();
    // C3: bản xem thử cần ít nhất 1 preset có video (không phải "Tách âm thanh").
    syncPreviewPresetOptions();
    $("btn-preview").disabled = !canPreview();
    const audioOnly = state.selectedPresets.size > 0
      && [...state.selectedPresets].every(id => id === "audio_only");
    const hints = [];
    if (!state.clips.length && !audioOnly) hints.push("video");
    if (!state.audioFiles.length) hints.push("audio");
    if (!state.selectedPresets.size) hints.push("preset");
    $("export-hint").textContent = hints.length ? `cần thêm: ${hints.join(" + ")}` : "sẵn sàng xuất";
  }
  // Mạng an toàn (mọi thay đổi thật đều gọi refreshExportButton trực tiếp):
  // tab ẩn thì bỏ qua vòng này — không đụng DOM 2 lần/giây vô ích.
  window.setInterval(() => { if (!document.hidden) refreshExportButton(); }, 500);

  /** JobOptions đọc từ các ô gốc. Chỉ autoPlan() (auto_rules.js) gọi hàm này:
   *  mọi request (xuất, xem thử, template, dự án) lấy options qua
   *  autoPlanNow().options trong ui.js để luôn khớp thẻ "Tóm tắt tự động". */
  export function buildOptions() {
    const presets = [];
    for (const id of state.selectedPresets) {
      if (id === "custom") {
        presets.push({
          id: "custom",
          custom_width: parseInt($("custom-w").value, 10) || null,
          custom_height: parseInt($("custom-h").value, 10) || null,
          ...limitPayload("custom"),
        });
      } else {
        presets.push({ id, ...limitPayload(id) });
      }
    }
    const overlay = collectOverlayOptions();
    return {
      volume: Number($("opt-volume").value),
      fade_out: Number($("opt-fade").value),
      fast_mode: $("opt-fast").checked,
      quality: $("opt-quality").value,
      // C3: bộ mã hoá video — "auto" | "cpu" | id encoder GPU (vd "h264_nvenc").
      encoder: $("opt-encoder").value || "auto",
      // K4: codec trung gian của bước ghép/trim — "flac" | "wav" | "aac".
      audio_intermediate: $("opt-audio-intermediate").value || "flac",
      // C4: chế độ ghép + bảng đặt tên (CSV/TSV) — xem merge.rs.
      merge_mode: $("opt-merge-mode").value,
      merge_names: $("opt-merge-names").value.trim() || null,
      fit_mode: state.fitMode,
      xfade_duration: Number($("opt-xfade").value),
      xfade_transition: $("opt-transition").value,
      // B4: crossfade điểm nối khi lặp (0 = tắt) + trim từng file audio theo THỨ TỰ file hiện tại.
      // Chỉ gửi file có trim; làm tròn start xuống / end lên tới 0.001s để đoạn không ngắn hơn 1s.
      loop_crossfade_sec: Number($("opt-loop-crossfade").value),
      audio_trim: state.audioFiles.flatMap((a, index) => (a.trim
        ? [{ index, start: Math.floor(a.trim.start * 1000) / 1000, end: Math.ceil(a.trim.end * 1000) / 1000 }]
        : [])),
      presets,
      // A2: tên sản phẩm → tên file output (trống → backend giữ tên mặc định).
      output_name: $("opt-name").value.trim() || null,
      output_name_strip: $("opt-name-strip").checked,
      // C2: mẫu đặt tên (trống/{ten} → backend giữ quy tắc cũ) + nhạc nền/ducking/loudnorm.
      output_pattern: (() => { const p = $("opt-name-pattern").value.trim(); return p && p !== "{ten}" ? p : null; })(),
      mix: {
        bgm_volume: Number($("opt-bgm-volume").value),
        ducking: $("opt-ducking").checked,
        duck_threshold_db: Number($("opt-duck-threshold").value),
        duck_ratio: Number($("opt-duck-ratio").value),
        duck_attack_ms: Number($("opt-duck-attack").value),
        duck_release_ms: Number($("opt-duck-release").value),
        loudnorm: $("opt-loudnorm").checked,
        loudnorm_i: Number($("opt-loudnorm-i").value),
        loudnorm_precise: $("opt-loudnorm-precise").checked,
      },
      text: overlay.text,
      subtitle: overlay.subtitle,
      watermark: overlay.watermark,
      // F4: file đi kèm để đăng bài nhanh.
      thumbnail: { ...collectThumbnailOptions(), ...(ptPayload() && $("opt-pt-thumb")?.checked ? { per_part: true } : {}) },
      caption: collectCaptionOptions(),
      credits: collectCredits(),
      // M4: gửi đủ trường visuals — trùng tên backend (visualizer_position,
      // visualizer_height_pct, visualizer_color, visualizer_opacity_pct,
      // progress_color).
      visuals: {
        visualizer: $("opt-viz").value,
        visualizer_position: $("opt-viz-position").value,
        visualizer_height_pct: Number($("opt-viz-height").value),
        visualizer_color: $("opt-viz-color").value,
        visualizer_opacity_pct: Number($("opt-viz-opacity").value),
        progress_bar: $("opt-progress").checked,
        progress_color: $("opt-progress-color").value,
        // M2: phạm vi thanh tiến độ khi chia phần ("part" | "overall").
        progress_scope: $("opt-progress-scope").value,
      },
      // M3: thẻ tiêu đề từng phần (khi chia ≥ 2 phần).
      ...(ptPayload() ? { part_title: ptPayload() } : {}),
      // B2: chế độ khi audio vượt giới hạn + nhãn "Phần i/n" + điểm cắt kéo tay.
      split: {
        mode: state.splitMode,
        // K3: chiến lược chia + số phút mục tiêu (target_minutes).
        strategy: state.splitStrategy || "platform_max",
        target_minutes: state.splitStrategy === "target_minutes" && state.splitTargetMinutes
          ? Math.round(state.splitTargetMinutes) : null,
        label_enabled: $("opt-label-enable").checked,
        label_position: state.labelPosition,
        label_size_px: Number($("opt-label-size").value),
        label_color: $("opt-label-color").value,
        // M2: nền nối tiếp — phần k bắt đầu đúng chỗ phần k-1 kết thúc.
        continuous_background: !!($("opt-continuous-bg") && $("opt-continuous-bg").checked),
        cuts: manualCutsPayload(),
      },
    };
  }

  $("btn-export").addEventListener("click", async () => {
    warnCreditsBeforeExport();
    if (!canExport()) return;
    hideError();
    // C4: cảnh báo trước khi xuất — số file + dung lượng ước tính + giới hạn kho.
    const warn = await estimateExportWarning();
    if (warn && !window.confirm(warn.message)) return;
    // K3: chiến lược "none" — liệt kê nền tảng bị vượt và phải xác nhận rõ
    // (bản xuất của nền tảng đó sẽ bị cắt cụt ở giới hạn).
    if (state.splitMode === "split" && state.splitStrategy === "none") {
      const names = overLimitPlatformNames();
      if (names.length && !window.confirm(
        `Chiến lược "không chia": audio vượt giới hạn của ${names.join(", ")} — bản xuất cho nền tảng này sẽ bị CẮT CỤT ở giới hạn (phần audio sau đó bị bỏ). Nên chọn một chiến lược chia để không mất. Bấm OK nếu vẫn muốn xuất.`)) return;
    }

    if (customPresetError("custom")) {
      showError(customPresetError("custom"));
      return;
    }

    state.busy = true;
    closeVideoModal(); // không giữ player cũ treo khi render job mới (bản xem thử cũ → xoá file tạm)
    state.jobIsPreview = false;
    refreshExportButton();
    toast("Đã gửi job — đang xử lý…", "info");

    try {
      // Options trong form lấy từ autoPlan() — cùng hàm với thẻ "Tóm tắt tự động".
      const form = buildJobForm();

      const res = await fetch("/api/jobs", { method: "POST", body: form });
      const data = await res.json();
      if (!res.ok) throw new Error(data.error || `Lỗi HTTP ${res.status}`);
      if (data.fast_mode_note) toast(data.fast_mode_note, "info", 5000);
      state.jobId = data.job_id;
      // C4: chế độ ghép có thể tạo nhiều job anh em — theo dõi hết tất cả.
      state.jobIds = data.job_ids && data.job_ids.length ? data.job_ids : [data.job_id];
      startPolling();
    } catch (err) {
      state.busy = false;
      refreshExportButton();
      showError(`Không tạo được job: ${err.message}`);
    }
  });

  // ======================================================= C3: bộ mã hoá video
  // Danh sách encoder server dò được lúc khởi động (ffmpeg -encoders + thử
  // encode 1 khung thật). GPU không có trên máy → select chỉ còn Tự động / CPU.
  function encoderLabel(id) {
    const e = state.encoders.find((x) => x.id === id);
    return e ? e.label : id;
  }
  function renderEncoderSelect() {
    const sel = $("opt-encoder");
    // Giá trị đã lưu trong localStorage (restoreSettings chạy trước khi có option GPU).
    let saved = "auto";
    try {
      saved = JSON.parse(localStorage.getItem(SETTINGS_KEY) || "null")?.["opt-encoder"] || "auto";
    } catch { saved = "auto"; }
    const gpu = state.encoders.filter((e) => e.gpu);
    sel.innerHTML = "";
    const auto = document.createElement("option");
    auto.value = "auto";
    auto.textContent = gpu.length
      ? `Tự động (ưu tiên GPU — máy này dùng ${encoderLabel(gpu[0].id)})`
      : "Tự động (ưu tiên GPU nếu dùng được)";
    sel.appendChild(auto);
    const cpu = document.createElement("option");
    cpu.value = "cpu";
    cpu.textContent = "CPU (libx264)";
    sel.appendChild(cpu);
    for (const e of gpu) {
      const o = document.createElement("option");
      o.value = e.id;
      o.textContent = e.label;
      sel.appendChild(o);
    }
    // Giá trị đã lưu không còn dùng được trên máy này (vd đổi máy) → về Tự động.
    sel.value = [...sel.options].some((o) => o.value === saved) ? saved : "auto";
    $("encoder-note").textContent = gpu.length
      ? `Đã phát hiện: ${gpu.map((e) => e.label).join(", ")}. Nếu GPU lỗi khi render, app tự thử lại bằng CPU và ghi cảnh báo trong job.`
      : "Máy này không có bộ mã hoá GPU H.264 (NVENC / Quick Sync / VideoToolbox / AMF) — mọi job dùng CPU (libx264).";
  }
  /** Tải danh sách bộ mã hoá video server dò được (GPU/CPU). */
  export async function loadEncoders() {
    try {
      const res = await fetch("/api/encoders");
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const d = await res.json();
      state.encoders = Array.isArray(d.available) ? d.available : [];
    } catch {
      state.encoders = [];
    }
    renderEncoderSelect();
  }

  $("video-modal-close").addEventListener("click", closeVideoModal);
  $("video-modal").addEventListener("click", (e) => {
    if (e.target === $("video-modal")) closeVideoModal();
  });
  document.addEventListener("keydown", (e) => {
    // Chỉ đóng khi hộp đang mở. Esc ở trạng thái đóng (vd. đang render bản
    // xem thử) không được xoá job đang chạy — nếu không state.busy kẹt luôn.
    if (e.key === "Escape" && !$("video-modal").hidden) closeVideoModal();
  });

