// mix.js — Âm lượng & ghép: nhạc nền/ducking/loudnorm (C2) + chế độ ghép (C4).

import { $, fetchRetry, formatBytes, updateStats, pokeAuto } from "./ui.js";
import { state } from "./state.js";
import { scheduleNamePreview, selectedTargets, syncPresetUI } from "./presets.js";
import { splitPlan, updateDurationWarnings, strategyPlanLimit } from "./split.js";
import { updateLoopNote } from "./clips.js";
import { updatePreviewFrame } from "./preview.js";
import { refreshExportButton } from "./export.js";
import { bindSlider, paintSlider, syncVizControls } from "./overlay.js";
import { renderCreditRows } from "./post.js";
import { updateOverlayPreview } from "./fonts.js";
  // ======================================================= C2: nhạc nền / ducking / loudnorm
  export function syncMixControls() {
    $("duck-opts").hidden = !$("opt-ducking").checked;
    $("loudnorm-opts").hidden = !$("opt-loudnorm").checked;
    $("duck-threshold-value").textContent = `${$("opt-duck-threshold").value} dB`;
    $("duck-ratio-value").textContent = `${$("opt-duck-ratio").value}:1`;
    $("duck-attack-value").textContent = `${$("opt-duck-attack").value} ms`;
    $("duck-release-value").textContent = `${$("opt-duck-release").value} ms`;
    $("loudnorm-i-value").textContent = `${$("opt-loudnorm-i").value} LUFS`;
  }
  bindSlider("opt-bgm-volume", "bgm-volume-value", "%", (v) => `${v}%`);
  for (const [id, labelId] of [["opt-duck-threshold", "duck-threshold-value"], ["opt-duck-ratio", "duck-ratio-value"], ["opt-duck-attack", "duck-attack-value"], ["opt-duck-release", "duck-release-value"], ["opt-loudnorm-i", "loudnorm-i-value"]]) {
    bindSlider(id, labelId, "", null);
    $(id).addEventListener("input", syncMixControls);
    $(id).addEventListener("change", syncMixControls);
  }
  for (const id of ["opt-ducking", "opt-loudnorm", "opt-loudnorm-precise"]) {
    $(id).addEventListener("change", syncMixControls);
  }
  $("opt-name-pattern").addEventListener("input", scheduleNamePreview);

  export function setBgmFile(f) {
    state.bgmFile = f || null;
    renderCreditRows();
    const badge = $("bgm-badge");
    badge.hidden = !state.bgmFile;
    badge.textContent = state.bgmFile ? `✓ ${state.bgmFile.name} (${formatBytes(state.bgmFile.size)}) — lặp/cắt theo độ dài radio, fade-in 1s / fade-out 2s` : "";
    $("btn-bgm-remove").hidden = !state.bgmFile;
    pokeAuto("bgm");
  }
  $("btn-bgm-pick").addEventListener("click", () => $("file-bgm").click());
  $("file-bgm").addEventListener("change", (e) => setBgmFile(e.target.files[0] || null));
  $("btn-bgm-remove").addEventListener("click", () => { $("file-bgm").value = ""; setBgmFile(null); });

  // Làm mới mọi phần phụ thuộc UI sau khi tuỳ chọn bị đổi hàng loạt (đặt lại mặc định / áp dụng template).
  /** Làm mới mọi phần phụ thuộc UI sau khi tuỳ chọn bị đổi hàng loạt (đặt lại mặc định / áp dụng template). */
  export function refreshOptionUI() {
    syncVizControls();
    syncMixControls();
    syncPresetUI();
    updateOverlayPreview();
    updatePreviewFrame();
    updateDurationWarnings();
    updateStats();
    refreshExportButton();
    scheduleNamePreview();
    updateLoopNote(); // B4: xfade/crossfade đổi → ghi chú lặp theo giá trị mới
    document.querySelectorAll('input[type="range"]').forEach((el) => {
      paintSlider(el);
      el.dispatchEvent(new Event("input")); // nhãn "— <giá trị>" của slider cập nhật theo giá trị mới
    });
  }

  // Body cho /api/output-names: thêm mẫu + số phần (chia phần) khi có mẫu tuỳ chọn.
  /** Body cho /api/output-names: thêm mẫu + số phần (chia phần) khi có mẫu tuỳ chọn. */
  export function patternPayload(name, strip, presets, pattern, custom) {
    const body = { output_name: name, strip, presets };
    if (!custom) return body;
    body.pattern = pattern;
    let parts = 0;
    // Số phần theo splitPlan (kế hoạch của server, cùng nguồn với tóm tắt).
    if (state.splitMode === "split" && state.audioDuration) {
      for (const t of selectedTargets()) {
        if (t.preset.max_duration_sec) {
          // K3: số phần theo chiến lược đang chọn (không phải lúc nào cũng
          // là giới hạn nền tảng).
          parts = Math.max(parts, splitPlan(t.id, state.audioDuration, strategyPlanLimit(t)).count);
        }
      }
    }
    if (parts > 1) body.parts = parts;
    return body;
  }

  // Thẻ mẫu đặt tên (từ GET /api/name-tokens) — bấm để chèn vào mẫu.
  /** Thẻ mẫu đặt tên (từ GET /api/name-tokens) — bấm để chèn vào mẫu. */
  export async function renderNameTokens() {
    const box = $("name-tokens");
    try {
      const d = await fetchRetry("/api/name-tokens");
      for (const t of d.tokens || []) {
        const b = document.createElement("button");
        b.type = "button";
        b.className = "tok";
        b.dataset.tok = t.token;
        b.title = t.desc || "";
        b.textContent = t.token;
        box.appendChild(b);
      }
    } catch { /* offline — giữ dòng gợi ý tĩnh */ }
  }
  $("name-tokens").addEventListener("click", (e) => {
    const b = e.target.closest(".tok");
    if (!b) return;
    const inp = $("opt-name-pattern");
    const tok = b.dataset.tok;
    const at = inp.selectionStart ?? inp.value.length;
    inp.value = (inp.value.slice(0, at) + tok + inp.value.slice(inp.selectionEnd ?? at)).slice(0, 120);
    inp.focus();
    inp.dispatchEvent(new Event("input"));
  });

  // ======================================================= C4: chế độ ghép
  function mergeMode() {
    return $("opt-merge-mode").value;
  }
  // Nhãn hướng dẫn theo số file thực tế + hiện/ẩn bảng đặt tên.
  /** Cập nhật nhãn/bảng đặt tên theo chế độ ghép + số file. */
  export function syncMergeControls() {
    const mode = mergeMode();
    $("merge-names-field").hidden = mode === "sequential";
    const nA = state.audioFiles.length;
    const nV = state.clips.length;
    let note = "";
    if (mode === "audio_per_video") {
      note = nV <= 1
        ? "Chế độ này cần nhiều file VIDEO — mỗi video sẽ ra 1 bộ output với cùng audio."
        : `Sẽ tạo ${nV} bộ output — mỗi video ghép với cùng audio${nA > 1 ? ` (${nA} file audio nối tiếp)` : ""}.`;
    } else if (mode === "video_per_audio") {
      note = nA <= 1
        ? "Chế độ này cần nhiều file AUDIO — mỗi audio sẽ ra 1 video riêng."
        : `Sẽ tạo ${nA} bộ output — audio ghép cặp video theo thứ tự${nV && nA > nV ? " (video lặp vòng)" : ""}.`;
    } else if (nA > 1) {
      note = `${nA} file audio nối tiếp thành 1 video (giữ hành vi cũ).`;
    }
    $("merge-mode-note").textContent = note;
  }

  // C4: cảnh báo trước khi xuất — tổng số file + dung lượng ước tính + có vượt
  // giới hạn kho không. Trả null khi không có gì đáng báo (mode mặc định).
  /** giới hạn kho không. Trả null khi không có gì đáng báo (mode mặc định). */
  export async function estimateExportWarning() {
    if (mergeMode() === "sequential") return null;
    const variants = mergeMode() === "audio_per_video" ? state.clips.length : state.audioFiles.length;
    if (variants <= 1) return null;
    const nPresets = state.selectedPresets.size;
    if (nPresets < 1) return null;
    const files = variants * nPresets;
    const inputBytes =
      state.clips.reduce((s, c) => s + ((c.file && c.file.size) || 0), 0) +
      state.audioFiles.reduce((s, a) => s + ((a.file && a.file.size) || 0), 0);
    const estMb = Math.max(1, Math.round((inputBytes * Math.max(1, nPresets)) / 1e6));
    let overLine = "";
    try {
      const d = await (await fetch("/api/settings")).json();
      const remain = Math.max(0, (d.library_max_files || 200) - (d.library_used_files || 0));
      if (remain < files) {
        overLine = `\n⚠️ Kho video chỉ còn nhận thêm ${remain}/${d.library_max_files} file — lần xuất này cần ~${files} file. Hãy dọn kho hoặc giảm số preset.`;
      }
    } catch { /* không đọc được giới hạn → vẫn hỏi bình thường */ }
    return {
      message: `Lần xuất này sẽ tạo khoảng ${files} file (~${estMb} MB ước tính).${overLine}\n\nTiếp tục?`,
    };
  }

  // Preset tuỳ chỉnh: W/H phải từ 16 đến 7680. Trả về thông điệp lỗi hoặc null.
