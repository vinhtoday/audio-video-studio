// split.js — Chia phần (B2): chế độ cắt/chia, nhãn Phần i/n, điểm cắt kéo tay, dò im lặng.

import { $, formatDuration } from "./ui.js";
import { state } from "./state.js";
import { scheduleNamePreview, selectedTargets } from "./presets.js";
  // ======================================================= B2: chia phần
  // Xem trước khớp quy tắc backend (split::plan_splits): số phần tối thiểu
  // = ceil(độ dài / giới hạn), chia đều cho các phần ngang nhau. Khi xuất,
  // server ưu tiên dời điểm TỰ ĐỘNG sang đoạn im lặng gần mốc (±15% độ dài
  // phần); điểm cắt người dùng đã kéo thì dùng đúng. Điểm kéo tay luôn bị kẹp
  // để không phần nào ngắn hơn 5s hay dài hơn giới hạn.
  const SPLIT_MIN_PART = 5;

  function round2(v) {
    return Math.round(v * 100) / 100;
  }

  export function splitCount(duration, max) {
    return Math.max(1, Math.ceil((duration - 1e-6) / max));
  }

  // Điểm chia đều: [D/n, 2D/n, …] (n-1 điểm).
  function autoCuts(duration, max) {
    const n = splitCount(duration, max);
    const out = [];
    for (let i = 1; i < n; i++) out.push(round2((duration * i) / n));
    return out;
  }

  // Preset đang chọn mà audio dài hơn giới hạn (audio_only không bao giờ chia).
  function overLimitTargets() {
    if (!state.audioDuration) return [];
    return selectedTargets().filter(
      (t) => t.id !== "audio_only" && t.preset && t.preset.max_duration_sec && state.audioDuration > t.preset.max_duration_sec,
    );
  }

  function targetName(t) {
    return t.id === "custom" ? "Tuỳ chỉnh" : t.preset.name || t.preset.label || t.id;
  }

  // Thời lượng một phần: dưới 1 phút hiện "8.3s" cho chính xác, lâu hơn "8:20".
  function fmtPart(sec) {
    return sec < 60 ? `${sec.toFixed(1)}s` : formatDuration(sec);
  }

  // 0.8: kết quả POST /api/split-preview theo `duration|max` — điểm cắt do
  // server tính bằng CÙNG plan_splits + silencedetect của job thật. Lỗi mạng
  // → autoCuts + cờ `estimated` (UI ghi "ước lượng").
  const splitPreviewCache = new Map();
  let splitPreviewTimer = null;
  let splitPreviewBusy = false;
  let paintingPreview = false;
  let lastPreviewDuration = null;

  function previewKey(duration, max) {
    return `${duration}|${max}`;
  }

  // Điểm cắt đang có hiệu lực: tay (còn hợp lệ với audio hiện tại), kết quả
  // preview của server, hoặc chia đều (khi chưa có / lỗi mạng → ước lượng).
  function effectiveCuts(id, duration, max) {
    const m = state.manualCuts[id];
    if (m && m.duration === duration && m.cuts.length) return { cuts: m.cuts, manual: true, estimated: false, snapped: [] };
    const p = splitPreviewCache.get(previewKey(duration, max));
    if (p) return { cuts: p.cuts, manual: false, estimated: p.estimated, snapped: p.snapped || [] };
    return { cuts: autoCuts(duration, max), manual: false, estimated: false, snapped: [] };
  }

  // Gọi endpoint khi đang ở chế độ "Chia phần" (debounce 400ms). Chỉ gọi cho
  // các preset chưa có điểm kéo tay — điểm tay luôn ưu tiên và vẫn gửi `cuts`.
  export function scheduleSplitPreview(delay = 400) {
    if (splitPreviewTimer) clearTimeout(splitPreviewTimer);
    splitPreviewTimer = setTimeout(runSplitPreview, delay);
  }

  async function runSplitPreview() {
    if (state.splitMode !== "split" || !state.audioFiles.length || !state.audioDuration) return;
    const duration = state.audioDuration;
    const maxes = [...new Set(
      overLimitTargets()
        .filter((t) => !(state.manualCuts[t.id] && state.manualCuts[t.id].duration === duration))
        .map((t) => t.preset.max_duration_sec),
    )].filter(Boolean);
    if (!maxes.length) return;
    if (maxes.every((max) => splitPreviewCache.has(previewKey(duration, max)))) return;
    splitPreviewBusy = true;
    paintingPreview = true;
    updateDurationWarnings();
    paintingPreview = false;
    try {
      await Promise.all(maxes.map((max) => fetchSplitPreview(duration, max)));
    } finally {
      splitPreviewBusy = false;
      paintingPreview = true;
      updateDurationWarnings();
      paintingPreview = false;
    }
  }

  async function fetchSplitPreview(duration, max) {
    const key = previewKey(duration, max);
    const form = new FormData();
    for (const a of state.audioFiles) form.append("audio", a.file, a.file.name);
    form.append("max_duration_sec", String(max));
    const trims = state.audioFiles.flatMap((a, index) => (a.trim
      ? [{ index, start: Math.floor(a.trim.start * 1000) / 1000, end: Math.ceil(a.trim.end * 1000) / 1000 }]
      : []));
    if (trims.length) form.append("audio_trim", JSON.stringify(trims));
    try {
      const res = await fetch("/api/split-preview", { method: "POST", body: form });
      const d = await res.json();
      if (!res.ok) throw new Error(d.error || `HTTP ${res.status}`);
      if (!Array.isArray(d.cuts)) throw new Error("Phản hồi thiếu danh sách điểm cắt");
      splitPreviewCache.set(key, {
        cuts: d.cuts.map(Number),
        parts: Array.isArray(d.parts) ? d.parts : [],
        snapped: Array.isArray(d.silence_snapped) ? d.silence_snapped : [],
        estimated: false,
      });
    } catch {
      // Lỗi mạng/server → quay về chia đều và ghi rõ là ước lượng.
      splitPreviewCache.set(key, { cuts: autoCuts(duration, max), parts: [], snapped: [], estimated: true });
    }
  }

  // Khoảng di động hợp lệ của điểm cắt thứ i: phần trái/phải ∈ [5s, giới hạn].
  function cutRange(cuts, i, duration, max) {
    const prev = i === 0 ? 0 : cuts[i - 1];
    const next = i === cuts.length - 1 ? duration : cuts[i + 1];
    return [Math.max(prev + SPLIT_MIN_PART, next - max), Math.min(next - SPLIT_MIN_PART, prev + max)];
  }

  function clampCut(cuts, i, t, duration, max) {
    const [lo, hi] = cutRange(cuts, i, duration, max);
    if (lo > hi) return cuts[i];
    return round2(Math.min(Math.max(t, lo), hi));
  }

  // Ghi điểm cắt tay thứ i của một preset (source = điểm tự động hiện tại).
  function setCut(id, i, t, duration, max) {
    const list = effectiveCuts(id, duration, max).cuts.slice();
    list[i] = clampCut(list, i, t, duration, max);
    state.manualCuts[id] = { duration, cuts: list };
  }

  // Bỏ điểm tay không còn nghĩa: đổi audio / bỏ chọn preset.
  function pruneManualCuts() {
    for (const id of Object.keys(state.manualCuts)) {
      const m = state.manualCuts[id];
      if (!state.selectedPresets.has(id) || m.duration !== state.audioDuration || !m.cuts.length) delete state.manualCuts[id];
    }
  }

  // Chỉ gửi điểm đã kéo tay — preset còn lại để server chia tự động (im lặng).
  /** Chỉ gửi điểm đã kéo tay — preset còn lại để server chia tự động (im lặng). */
  export function manualCutsPayload() {
    const out = {};
    for (const t of overLimitTargets()) {
      const m = state.manualCuts[t.id];
      if (m && m.duration === state.audioDuration && m.cuts.length) out[t.id] = m.cuts.slice();
    }
    return out;
  }

  export function updateDurationWarnings() {
    const box = $("dur-warnings");
    box.innerHTML = "";
    if (!state.audioDuration) { lastPreviewDuration = null; return; }
    pruneManualCuts();
    // Đổi audio / trim → độ dài khác: kết quả preview cũ không còn đúng.
    if (lastPreviewDuration !== state.audioDuration) {
      splitPreviewCache.clear();
      lastPreviewDuration = state.audioDuration;
    }
    const split = state.splitMode === "split";
    for (const t of overLimitTargets()) {
      const p = t.preset;
      const name = targetName(t);
      const row = document.createElement("div");
      row.className = "warn-row";
      if (split) {
        row.textContent = `⚠ ${name}: Audio ${formatDuration(state.audioDuration)} > ${formatDuration(p.max_duration_sec)} → sẽ chia thành ${splitCount(state.audioDuration, p.max_duration_sec)} phần.`;
      } else {
        row.textContent = `⚠ ${name}: audio ${formatDuration(state.audioDuration)} vượt giới hạn ${formatDuration(p.max_duration_sec)} — bản xuất sẽ được cắt còn ${formatDuration(p.max_duration_sec)} (đúng chuẩn nền tảng).`;
      }
      box.appendChild(row);
      if (split) box.appendChild(buildSplitPlan(t.id, name, state.audioDuration, p.max_duration_sec));
    }
    if (split && state.audioFiles.length && !paintingPreview) scheduleSplitPreview();
  }

  // Bản xem trước điểm cắt của một preset: số phần, thời lượng từng phần,
  // thanh thời gian có điểm kéo tay (chuột / cảm ứng / bàn phím).
  function buildSplitPlan(id, name, duration, max) {
    const plan = document.createElement("div");
    plan.className = "split-plan";
    plan.dataset.preset = id;

    const head = document.createElement("div");
    head.className = "sp-head";
    const title = document.createElement("span");
    const status = document.createElement("span");
    status.className = "sp-status";
    status.setAttribute("role", "status");
    const reset = document.createElement("button");
    reset.type = "button";
    reset.className = "sp-reset";
    reset.textContent = "↺ Tự động";
    reset.title = "Về chia đều tự động (server ưu tiên cắt tại đoạn im lặng)";
    reset.addEventListener("click", () => {
      delete state.manualCuts[id];
      paintSplitPlan(plan, id, duration, max);
    });
    head.appendChild(title);
    head.appendChild(status);
    head.appendChild(reset);
    plan.appendChild(head);

    const { cuts } = effectiveCuts(id, duration, max);
    const tl = document.createElement("div");
    tl.className = "sp-timeline";
    for (let i = 0; i <= cuts.length; i++) {
      const part = document.createElement("div");
      part.className = "sp-part";
      tl.appendChild(part);
    }
    cuts.forEach((_, i) => {
      const h = document.createElement("button");
      h.type = "button";
      h.className = "sp-cut";
      h.dataset.index = String(i);
      h.setAttribute("role", "slider");
      h.setAttribute("aria-label", `${name}: điểm cắt ${i + 1}`);
      attachCutDrag(h, plan, id, i, duration, max);
      tl.appendChild(h);
    });
    plan.appendChild(tl);

    const scale = document.createElement("div");
    scale.className = "sp-scale";
    const a = document.createElement("span");
    a.textContent = "0:00";
    const b = document.createElement("span");
    b.textContent = formatDuration(duration);
    scale.appendChild(a);
    scale.appendChild(b);
    plan.appendChild(scale);

    paintSplitPlan(plan, id, duration, max);
    return plan;
  }

  // Vẽ lại (tại chỗ, không tạo lại DOM để điểm đang kéo không bị thay thế).
  function paintSplitPlan(plan, id, duration, max) {
    const { cuts, manual, estimated, snapped } = effectiveCuts(id, duration, max);
    const parts = plan.querySelectorAll(".sp-part");
    const handles = plan.querySelectorAll(".sp-cut");
    const bounds = [0, ...cuts, duration];
    const lengths = [];
    parts.forEach((el, i) => {
      const len = bounds[i + 1] - bounds[i];
      lengths.push(len);
      el.style.flexBasis = `${(len / duration) * 100}%`;
      el.classList.toggle("manual", manual);
      el.classList.toggle("over", len > max + 1e-6);
      el.textContent = fmtPart(len);
      el.title = `Phần ${i + 1}/${parts.length}: ${formatDuration(bounds[i])} – ${formatDuration(bounds[i + 1])} (${fmtPart(len)})`;
    });
    handles.forEach((h, i) => {
      const [lo, hi] = cutRange(cuts, i, duration, max);
      h.style.left = `${(cuts[i] / duration) * 100}%`;
      h.classList.toggle("manual", manual);
      h.classList.toggle("snapped", !manual && !!(snapped && snapped[i]));
      h.setAttribute("aria-valuemin", String(round2(lo)));
      h.setAttribute("aria-valuemax", String(round2(hi)));
      h.setAttribute("aria-valuenow", String(cuts[i]));
      h.setAttribute("aria-valuetext", `Điểm cắt ${i + 1} tại ${formatDuration(cuts[i])}${snapped && snapped[i] ? " (trong đoạn im lặng)" : ""}`);
      h.title = `Điểm cắt ${i + 1}: ${formatDuration(cuts[i])}${snapped && snapped[i] ? " — cắt tại đoạn im lặng" : ""} — kéo để đổi, hoặc dùng phím mũi tên (Shift + mũi tên: 5s)`;
    });
    const title = plan.querySelector(".sp-head span");
    title.textContent = "";
    const b = document.createElement("b");
    b.textContent = `${parts.length} phần`;
    title.appendChild(b);
    title.appendChild(document.createTextNode(` · ${lengths.map(fmtPart).join(" · ")}${estimated ? " · ước lượng" : ""}`));
    const status = plan.querySelector(".sp-status");
    status.textContent = !manual && splitPreviewBusy && !estimated ? "Đang dò im lặng…" : "";
    plan.querySelector(".sp-reset").hidden = !manual;
  }

  function attachCutDrag(handle, plan, id, i, duration, max) {
    let rect = null;
    const timeline = () => plan.querySelector(".sp-timeline");
    const move = (clientX) => {
      if (!rect) rect = timeline().getBoundingClientRect();
      const frac = (clientX - rect.left) / Math.max(1, rect.width);
      setCut(id, i, frac * duration, duration, max);
      paintSplitPlan(plan, id, duration, max);
    };
    handle.addEventListener("pointerdown", (e) => {
      if (e.button !== 0) return;
      e.preventDefault();
      handle.setPointerCapture(e.pointerId);
      handle.classList.add("dragging");
      rect = null;
      move(e.clientX);
    });
    handle.addEventListener("pointermove", (e) => {
      if (handle.hasPointerCapture(e.pointerId)) move(e.clientX);
    });
    const end = () => {
      handle.classList.remove("dragging");
      rect = null;
    };
    handle.addEventListener("pointerup", end);
    handle.addEventListener("pointercancel", end);
    handle.addEventListener("keydown", (e) => {
      const cur = effectiveCuts(id, duration, max).cuts[i];
      const step = e.shiftKey ? 5 : 1;
      let next = null;
      if (e.key === "ArrowLeft" || e.key === "ArrowDown") next = cur - step;
      else if (e.key === "ArrowRight" || e.key === "ArrowUp") next = cur + step;
      else if (e.key === "Home") next = 0;
      else if (e.key === "End") next = duration;
      else return;
      e.preventDefault();
      setCut(id, i, next, duration, max);
      paintSplitPlan(plan, id, duration, max);
    });
  }

  export function syncSplitControls() {
    const split = state.splitMode === "split";
    $("split-mode").querySelectorAll(".seg-btn").forEach((b) => {
      const on = b.dataset.split === state.splitMode;
      b.classList.toggle("selected", on);
      b.setAttribute("aria-checked", String(on));
    });
    $("split-note-cut").hidden = split;
    $("split-note-split").hidden = !split;
    $("split-label-opts").hidden = !split;
    $("label-detail").hidden = !$("opt-label-enable").checked;
    $("label-position").querySelectorAll(".seg-btn").forEach((b) => {
      const on = b.dataset.lpos === state.labelPosition;
      b.classList.toggle("selected", on);
      b.setAttribute("aria-checked", String(on));
    });
    $("label-size-value").textContent = `${$("opt-label-size").value} px`;
  }

  import { needsCutConfirm, cutLostRatio } from "./auto.js";

  $("split-mode").addEventListener("click", (e) => {
    const btn = e.target.closest("[data-split]");
    if (!btn) return;
    if (btn.dataset.split === "cut" && state.splitMode !== "cut") {
      // Chọn "Cắt cụt" khi mất quá 20% audio phải xác nhận (tránh cắt mất hàng chục phút).
      const lims = [...state.selectedPresets].map((id) => ((state.presets.find((p) => p.id === id) || {}).max_duration_sec || 0)).filter(Boolean);
      const max = lims.length ? Math.min(...lims) : 0;
      if (max > 0 && needsCutConfirm(state.audioDuration, max)
        && !window.confirm(`Chọn "Cắt cụt": audio dài ${Math.round(state.audioDuration / 60)} phút, nền tảng chỉ nhận tối đa ${Math.round(max / 60)} phút — sẽ MẤT ${Math.round(cutLostRatio(state.audioDuration, max) * 100)}% audio. Nên chọn "Chia phần" để không mất. Bấm OK nếu vẫn muốn cắt cụt.`)) return;
    }
    state.splitMode = btn.dataset.split;
    syncSplitControls();
    updateDurationWarnings();
    if (state.splitMode === "split") scheduleSplitPreview(0);
    scheduleNamePreview();
  });
  $("label-position").addEventListener("click", (e) => {
    const btn = e.target.closest("[data-lpos]");
    if (!btn) return;
    state.labelPosition = btn.dataset.lpos;
    syncSplitControls();
  });
  for (const id of ["opt-label-enable", "opt-label-size", "opt-label-color"]) {
    $(id).addEventListener("input", syncSplitControls);
    $(id).addEventListener("change", syncSplitControls);
  }
