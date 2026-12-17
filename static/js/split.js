// split.js — Chia phần (B2): chế độ cắt/chia, nhãn Phần i/n, điểm cắt kéo tay, dò im lặng.

  import { $, formatDuration, pokeAuto, toast } from "./ui.js";
  import { state } from "./state.js";
  import { overLimit, splitParts, SPLIT_TOLERANCE_SEC, splitStrategyLimit } from "./auto.js";
  import { scheduleNamePreview, selectedTargets } from "./presets.js";
  // ======================================================= B2: chia phần
  // Xem trước khớp quy tắc backend (split::plan_splits): số phần tối thiểu
  // = ceil((độ dài − dung sai) / giới hạn), chia đều cho các phần ngang nhau.
  // Khi xuất, server ưu tiên dời điểm TỰ ĐỘNG sang đoạn im lặng gần mốc
  // (±15% độ dài phần); điểm cắt người dùng đã kéo thì dùng đúng. Điểm kéo tay
  // luôn bị kẹp để không phần nào ngắn hơn 5s hay dài hơn giới hạn (+ dung sai).
  const SPLIT_MIN_PART = 5;

  function round2(v) {
    return Math.round(v * 100) / 100;
  }

  // Số phần theo công thức khi chưa có kế hoạch của server (cùng dung sai
  // 0.5s). Số phần dùng để HIỂN THỊ phải lấy qua splitPlan() ở dưới.
  export function splitCount(duration, max) {
    return splitParts(duration, max);
  }

  // Điểm chia đều: [D/n, 2D/n, …] (n-1 điểm).
  function autoCuts(duration, max) {
    const n = splitCount(duration, max);
    const out = [];
    for (let i = 1; i < n; i++) out.push(round2((duration * i) / n));
    return out;
  }

  // K3: giới hạn lập kế hoạch của một preset theo chiến lược — cùng công thức
  // với server (SplitOptions::plan_limit_sec). "none" → 0 = không chia.
  export function strategyPlanLimit(t) {
    if (state.splitStrategy === "none") return 0;
    return splitStrategyLimit(
      state.splitStrategy, state.splitTargetMinutes,
      t.preset && t.preset.recommended_sec, t.preset && t.preset.max_duration_sec,
    );
  }

  // Preset đang chọn mà audio vượt GIỚI HẠN LẬP KẾ HOẠCH (quá dung sai;
  // audio_only không bao giờ chia). Chiến lược "none" không chia → so với
  // giới hạn nền tảng để cảnh báo + hỏi xác nhận trước khi xuất.
  function overLimitTargets() {
    if (!state.audioDuration) return [];
    return selectedTargets().filter((t) => {
      if (t.id === "audio_only" || !t.preset) return false;
      const lim = state.splitStrategy === "none"
        ? (Number(t.preset.max_duration_sec) || 0)
        : strategyPlanLimit(t);
      return overLimit(state.audioDuration, lim);
    });
  }

  // K3: tên các nền tảng đang vượt giới hạn — cho hộp xác nhận "không chia".
  export function overLimitPlatformNames() {
    return overLimitTargets().map((t) => targetName(t));
  }

  function targetName(t) {
    return t.id === "custom" ? "Tuỳ chỉnh" : t.preset.name || t.preset.label || t.id;
  }

  // Thời lượng một phần: dưới 1 phút hiện "8.3s" cho chính xác, lâu hơn "8:20"
  // (làm tròn tổng trước — 59.96s là "1:00", không phải "60.0s").
  function fmtPart(sec) {
    if (!Number.isFinite(sec) || sec <= 0) return "0.0s";
    return sec < 59.95 ? `${sec.toFixed(1)}s` : formatDuration(sec);
  }

  // 0.8: kết quả POST /api/split-preview theo `duration|max` — điểm cắt do
  // server tính bằng CÙNG plan_splits + silencedetect của job thật. Lỗi mạng
  // → autoCuts + cờ `estimated` (UI ghi "ước lượng").
  const splitPreviewCache = new Map();
  let splitPreviewTimer = null;
  let splitPreviewBusy = false;
  // K3: bộ huỷ cho các request dò im lặng đang bay (nút "Huỷ" ở cảnh báo).
  let splitPreviewAbort = null;
  let paintingPreview = false;
  let lastPreviewDuration = null;
  let lastPreviewSig = null;

  // Chữ ký của audio đang có: đổi file (kể cả cùng độ dài) hay đổi cửa sổ
  // trim đều phải tính lại điểm im lặng — cache theo đúng nội dung/đoạn đang dùng.
  function audioSignature() {
    return state.audioFiles
      .map((a) => `${a.file.name}:${a.file.size}:${a.file.lastModified}:${a.trim ? `${a.trim.start}-${a.trim.end}` : ""}`)
      .join("|");
  }

  function previewKey(duration, max) {
    return `${duration}|${max}`;
  }

  // M2: biên từng phần [{start, end}] của một preset theo kế hoạch chia đang
  // có hiệu lực (điểm kéo tay → kế hoạch server → công thức ước lượng) — dùng
  // cho ô "Xem thử từ phần N". Không chia phần → mảng rỗng.
  export function partBoundaries(id) {
    const t = selectedTargets().find((x) => x.id === id);
    if (!t || state.splitMode !== "split" || !state.audioDuration) return [];
    const lim = state.splitStrategy === "none" ? 0 : strategyPlanLimit(t);
    if (!lim || !overLimit(state.audioDuration, lim)) return [];
    const ec = effectiveCuts(id, state.audioDuration, lim);
    const bounds = [];
    let s = 0;
    for (const c of ec.cuts) {
      bounds.push({ start: s, end: c });
      s = c;
    }
    bounds.push({ start: s, end: state.audioDuration });
    return bounds.length >= 2 ? bounds : [];
  }

  // Điểm cắt đang có hiệu lực: tay (còn hợp lệ với audio hiện tại), kết quả
  // preview của server, hoặc chia đều (khi chưa có / lỗi mạng → ước lượng).
  function effectiveCuts(id, duration, max) {
    const m = state.manualCuts[id];
    if (m && m.duration === duration && m.cuts.length) return { cuts: m.cuts, manual: true, estimated: false, snapped: [] };
    const p = splitPreviewCache.get(previewKey(duration, max));
    if (p) return { cuts: p.cuts, manual: false, estimated: p.estimated, snapped: p.snapped || [] };
    return { cuts: autoCuts(duration, max), manual: false, estimated: true, snapped: [] };
  }

  // MỘT nguồn số phần của giao diện — cảnh báo "sẽ chia thành N phần", thanh
  // điểm cắt, tóm tắt tự động và tên file (_phan1…_phanN) đều hỏi hàm này:
  // điểm kéo tay → kế hoạch của server (/api/split-preview, cùng plan_splits
  // với job thật) → công thức khi chưa có phản hồi (estimated = true).
  export function splitPlan(id, duration, max) {
    const m = state.manualCuts[id];
    if (m && m.duration === duration && m.cuts.length) return { count: m.cuts.length + 1, source: "manual", estimated: false };
    const p = splitPreviewCache.get(previewKey(duration, max));
    if (p) return { count: p.cuts.length + 1, source: p.estimated ? "formula" : "server", estimated: p.estimated };
    return { count: splitParts(duration, max), source: "formula", estimated: true };
  }

  // Gọi endpoint khi đang ở chế độ "Chia phần" (debounce 400ms). Chỉ gọi cho
  // các preset chưa có điểm kéo tay — điểm tay luôn ưu tiên và vẫn gửi `cuts`.
  export function scheduleSplitPreview(delay = 400) {
    if (splitPreviewTimer) clearTimeout(splitPreviewTimer);
    splitPreviewTimer = setTimeout(runSplitPreview, delay);
  }

  async function runSplitPreview() {
    if (state.trimDragging) return; // đang kéo tay → chờ rời tay rồi dò
    if (state.splitMode !== "split" || !state.audioFiles.length || !state.audioDuration) return;
    const duration = state.audioDuration;
    const maxes = [...new Set(
      overLimitTargets()
        .filter((t) => !(state.manualCuts[t.id] && state.manualCuts[t.id].duration === duration))
        .map((t) => state.splitStrategy === "none"
          ? (Number(t.preset.max_duration_sec) || 0)
          : strategyPlanLimit(t)),
    )].filter(Boolean);
    if (!maxes.length) return;
    if (maxes.every((max) => splitPreviewCache.has(previewKey(duration, max)))) return;
    splitPreviewBusy = true;
    const ac = new AbortController();
    splitPreviewAbort = ac;
    paintingPreview = true;
    updateDurationWarnings();
    paintingPreview = false;
    try {
      await Promise.all(maxes.map((max) => fetchSplitPreview(duration, max, ac.signal)));
    } catch (e) {
      if (ac.signal.aborted) {
        toast("Đã huỷ dò im lặng — đang dùng chia đều theo mốc.", "info");
        return;
      }
      throw e;
    } finally {
      splitPreviewBusy = false;
      splitPreviewAbort = null;
      paintingPreview = true;
      updateDurationWarnings();
      paintingPreview = false;
      // Số phần vừa đổi từ "ước lượng" sang kế hoạch thật của server → tóm tắt
      // tự động và tên file (_phan1…) phải vẽ lại theo đúng con số đó.
      scheduleNamePreview();
      pokeAuto("split");
    }
    // Không ghi cache khi lỗi → khoá nào còn thiếu là vừa dò hỏng (mạng /
    // server): báo rõ đang dùng chia đều ước lượng, lần đổi kế tiếp dò lại.
    if (maxes.some((max) => !splitPreviewCache.has(previewKey(duration, max)))) {
      toast("Không dò được im lặng — tạm chia đều theo mốc (ước lượng).", "info", 6000);
    }
  }

  async function fetchSplitPreview(duration, max, signal) {
    const key = previewKey(duration, max);
    const form = new FormData();
    for (const a of state.audioFiles) form.append("audio", a.file, a.file.name);
    form.append("max_duration_sec", String(max));
    const trims = state.audioFiles.flatMap((a, index) => (a.trim
      ? [{ index, start: Math.floor(a.trim.start * 1000) / 1000, end: Math.ceil(a.trim.end * 1000) / 1000 }]
      : []));
    if (trims.length) form.append("audio_trim", JSON.stringify(trims));
    try {
      // K3: truyền signal để "Đang dò im lặng…" có thể huỷ được.
      const res = await fetch("/api/split-preview", { method: "POST", body: form, signal });
      const d = await res.json();
      if (!res.ok) throw new Error(d.error || `HTTP ${res.status}`);
      if (!Array.isArray(d.cuts)) throw new Error("Phản hồi thiếu danh sách điểm cắt");
      splitPreviewCache.set(key, {
        cuts: d.cuts.map(Number),
        parts: Array.isArray(d.parts) ? d.parts : [],
        snapped: Array.isArray(d.silence_snapped) ? d.silence_snapped : [],
        estimated: false,
      });
    } catch (e) {
      // Bấm "Huỷ" → KHÔNG ghi gì vào cache (để lần gọi sau dò lại được) —
      // ném tiếp cho runSplitPreview bắt và hiện toast.
      if (signal && signal.aborted) throw e;
      // Lỗi mạng/server: KHÔNG ghi cache — ghi "ước lượng" vào cache sẽ
      // khiến mọi lần sau xem cache là trúng và không bao giờ dò lại dù
      // mạng đã ổn định. UI vẫn hiện chia đều (estimated) qua effectiveCuts.
      console.warn("Dò im lặng lỗi — dùng chia đều (ước lượng):", e && e.message ? e.message : e);
    }
  }

  // Khoảng di động hợp lệ của điểm cắt thứ i: phần trái/phải ∈ [5s, giới hạn
  // + dung sai] — đúng khoảng mà server nhận (plan_from_cuts).
  function cutRange(cuts, i, duration, max) {
    const prev = i === 0 ? 0 : cuts[i - 1];
    const next = i === cuts.length - 1 ? duration : cuts[i + 1];
    const lim = max + SPLIT_TOLERANCE_SEC;
    return [Math.max(prev + SPLIT_MIN_PART, next - lim), Math.min(next - SPLIT_MIN_PART, prev + lim)];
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
    try {
      document.dispatchEvent(new CustomEvent("rvm:split-plan"));
    } catch { /* trình duyệt cũ không có CustomEvent — bỏ qua */ }
    const box = $("dur-warnings");
    box.innerHTML = "";
    if (!state.audioDuration) { lastPreviewDuration = null; lastPreviewSig = null; return; }
    pruneManualCuts();
    // Đổi audio / trim (kể cả đổi file cùng độ dài) → kết quả preview cũ
    // không còn đúng: xoá cache và tính lại chữ ký.
    const sig = audioSignature();
    if (lastPreviewDuration !== state.audioDuration || lastPreviewSig !== sig) {
      splitPreviewCache.clear();
      lastPreviewDuration = state.audioDuration;
      lastPreviewSig = sig;
    }
    const split = state.splitMode === "split";
    const none = state.splitStrategy === "none";
    // K3: audio quá ngắn — nhiều nền tảng yêu cầu tối thiểu 3 giây (không chặn).
    if (state.audioDuration > 0 && state.audioDuration < 3) {
      const short = document.createElement("div");
      short.className = "warn-row";
      short.textContent = "⚠ Audio ngắn hơn 3 giây — nhiều nền tảng (TikTok / Reels / Shorts) yêu cầu video tối thiểu 3 giây.";
      box.appendChild(short);
    }
    // K3: đang dò im lặng (audio dài mất vài phút) — hiện rõ + cho huỷ.
    if (splitPreviewBusy) {
      const busy = document.createElement("div");
      busy.className = "warn-row busy";
      busy.appendChild(document.createTextNode("Đang dò im lặng… "));
      const stop = document.createElement("button");
      stop.type = "button";
      stop.className = "btn btn-ghost";
      stop.textContent = "Huỷ";
      stop.addEventListener("click", () => {
        if (splitPreviewAbort) splitPreviewAbort.abort();
      });
      busy.appendChild(stop);
      box.appendChild(busy);
    }
    for (const t of overLimitTargets()) {
      const p = t.preset;
      const name = targetName(t);
      const row = document.createElement("div");
      row.className = "warn-row";
      const lim = none ? (Number(p.max_duration_sec) || 0) : strategyPlanLimit(t);
      if (split && !none) {
        const plan = splitPlan(t.id, state.audioDuration, lim);
        row.textContent = `⚠ ${name}: Audio ${formatDuration(state.audioDuration)} > ${formatDuration(lim)} → sẽ chia thành ${plan.count} phần${plan.estimated ? " (ước lượng)" : ""}.`;
      } else if (split && none) {
        row.textContent = `⚠ ${name}: audio ${formatDuration(state.audioDuration)} vượt giới hạn ${formatDuration(p.max_duration_sec)} — chiến lược "không chia" nên bản xuất sẽ cắt còn ${formatDuration(p.max_duration_sec)} (mất phần sau đó).`;
      } else {
        row.textContent = `⚠ ${name}: audio ${formatDuration(state.audioDuration)} vượt giới hạn ${formatDuration(p.max_duration_sec)} — bản xuất sẽ được cắt còn ${formatDuration(p.max_duration_sec)} (đúng chuẩn nền tảng).`;
      }
      box.appendChild(row);
      if (split && !none) box.appendChild(buildSplitPlan(t.id, name, state.audioDuration, lim));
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
      el.classList.toggle("over", len > max + SPLIT_TOLERANCE_SEC);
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
    // K3: chiến lược chia + số phút mục tiêu (nếu có) đồng bộ vào ô.
    const sel = $("split-strategy");
    if (sel) {
      sel.value = state.splitStrategy;
      $("split-minutes-row").hidden = state.splitStrategy !== "target_minutes";
      if (state.splitTargetMinutes) $("split-target-minutes").value = String(state.splitTargetMinutes);
    }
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
      const lims = selectedTargets().map((t) => Number(t.preset.max_duration_sec) || 0).filter(Boolean);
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
  // Điểm cắt tay có còn hợp lệ với giới hạn mới không (mỗi phần ≤ giới hạn
  // + dung sai) — dùng khi đổi chiến lược chia.
  function cutsFitLimit(cuts, duration, max) {
    if (!(max > 0)) return false;
    const pts = [0, ...cuts.slice().sort((a, b) => a - b), duration];
    for (let i = 1; i < pts.length; i++) {
      if (pts[i] - pts[i - 1] > max + SPLIT_TOLERANCE_SEC) return false;
    }
    return true;
  }

  // K3: chọn chiến lược / nhập số phút → lưu state, tính lại kế hoạch.
  function applyStrategyControls() {
    state.splitStrategy = $("split-strategy").value;
    if (state.splitStrategy === "target_minutes") {
      const v = Number($("split-target-minutes").value);
      state.splitTargetMinutes = v >= 1 && v <= 600 ? Math.round(v) : null;
    } else {
      state.splitTargetMinutes = null;
    }
    // Điểm kéo tay theo giới hạn cũ có thể tạo phần dài hơn giới hạn mới
    // (server sẽ từ chối và tự chia) — bỏ ngay những điểm không còn hợp lệ.
    for (const t of selectedTargets()) {
      const m = state.manualCuts[t.id];
      if (!m || m.duration !== state.audioDuration) continue;
      const lim = state.splitStrategy === "none"
        ? (Number(t.preset.max_duration_sec) || 0)
        : strategyPlanLimit(t);
      if (!cutsFitLimit(m.cuts, state.audioDuration, lim)) delete state.manualCuts[t.id];
    }
    splitPreviewCache.clear();
    syncSplitControls();
    updateDurationWarnings();
    if (state.splitMode === "split") scheduleSplitPreview(0);
    scheduleNamePreview();
    pokeAuto("split");
  }
  $("split-strategy").addEventListener("change", applyStrategyControls);
  $("split-target-minutes").addEventListener("change", applyStrategyControls);

  for (const id of ["opt-label-enable", "opt-label-size", "opt-label-color"]) {
    $(id).addEventListener("input", syncSplitControls);
    $(id).addEventListener("change", syncSplitControls);
  }


  // ======================= K3: hộp ước tính trước khi xuất =======================
  // Số phần + dung lượng + thời gian (theo tốc độ đã đo của các job trước,
  // GET /api/render-stats) + dung lượng đĩa trống (GET /api/settings).
  let estimateTimer = null;
  let estimateSig = "";
  export function scheduleEstimateBox(delay = 600) {
    if (estimateTimer) clearTimeout(estimateTimer);
    estimateTimer = setTimeout(renderEstimateBox, delay);
  }

  function fmtGB(bytes) {
    if (!bytes) return "0 GB";
    if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
    if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(0)} MB`;
    return `${(bytes / (1024 * 1024 * 1024)).toFixed(1)} GB`;
  }

  async function renderEstimateBox() {
    const box = $("export-estimate");
    if (!box) return;
    const audio = state.audioDuration;
    const targets = selectedTargets();
    if (!audio || !targets.length) {
      box.hidden = true;
      return;
    }
    // Chỉ vẽ lại khi dữ liệu thật sự đổi (ô chạy theo mọi thay đổi lựa chọn).
    const sig = JSON.stringify([audio, [...state.selectedPresets], state.splitMode, state.splitStrategy, state.splitTargetMinutes]);
    if (sig === estimateSig && !box.hidden) return;
    estimateSig = sig;
    const split = state.splitMode === "split" && state.splitStrategy !== "none";
    let parts = 0;
    let videos = 0;
    for (const t of targets) {
      if (t.id === "audio_only") { parts += 1; continue; }
      videos++;
      parts += split ? splitPlan(t.id, audio, strategyPlanLimit(t)).count : 1;
    }
    let stats = null;
    let free = 0;
    try {
      const [st, s] = await Promise.all([
        fetch("/api/render-stats").then((r) => r.json()),
        fetch("/api/settings").then((r) => r.json()),
      ]);
      if (st && Number(st.samples) > 0) stats = st;
      free = Number(s.disk_free_bytes) || 0;
    } catch { /* offline — vẫn hiện số phần */ }
    const bytes = stats ? Number(stats.bytes_per_sec) * audio : 0;
    const secs = stats ? Number(stats.sec_per_sec) * audio : 0;
    const bits = [`${parts} file output`];
    if (bytes > 0) bits.push(`≈ ${fmtGB(bytes)}`);
    if (secs > 0) bits.push(`≈ ${Math.round(secs / 60)} phút render`);
    if (free > 0) bits.push(`đĩa trống ${fmtGB(free)}`);
    box.textContent = `Ước tính: ${bits.join(" · ")}`;
    if (!stats) {
      // K3: job đầu chưa có số đo → dòng "chưa đo tốc độ" + nút "Đo nhanh 3s"
      // (render mẫu 3 giây đúng thông số phổ biến rồi ghi tốc độ — hộp tự vẽ
      // lại có thời gian).
      box.appendChild(document.createTextNode(" · chưa đo tốc độ · "));
      const btn = document.createElement("button");
      btn.type = "button";
      btn.id = "est-probe-btn";
      btn.className = "btn btn-ghost est-probe";
      btn.textContent = "Đo nhanh 3s";
      btn.title = "Render mẫu 3 giây để đo tốc độ máy — ước tính thời gian lần xuất này ngay";
      btn.addEventListener("click", runQuickProbe);
      box.appendChild(btn);
    }
    box.classList.toggle("warn", parts > 20 || (secs > 0 && secs > 2 * 3600));
    box.hidden = false;
  }

  // K3: bấm "Đo nhanh 3s" → POST /api/render-stats/probe (render mẫu 3 giây)
  // → hộp ước tính vẽ lại với thời gian ước tính.
  let probing = false;
  async function runQuickProbe(ev) {
    if (probing) return;
    probing = true;
    const btn = ev && ev.currentTarget ? ev.currentTarget : $("est-probe-btn");
    if (btn) { btn.disabled = true; btn.textContent = "Đang đo 3s…"; }
    try {
      const res = await fetch("/api/render-stats/probe", { method: "POST" });
      const d = await res.json();
      if (!res.ok) throw new Error((d.error && d.error.message) || `HTTP ${res.status}`);
    } catch (e) {
      toast(`Đo nhanh thất bại: ${e.message || e}`, "error");
    } finally {
      probing = false;
      // Ép vẽ lại — giờ đã có số đo (hoặc vẫn thiếu → nút hiện lại).
      estimateSig = "";
      renderEstimateBox();
    }
  }

  // Cảnh báo đổi → ước tính cũng đổi (updateDurationWarnings chạy mỗi lần
  // audio/preset/chiến lược đổi).
  const _updateDurationWarningsK3 = updateDurationWarnings;
  updateDurationWarnings = function () {
    _updateDurationWarningsK3();
    scheduleEstimateBox();
  };

  // Tay kéo trim đã rời → dò im lặng lại cho đoạn audio mới chọn.
  window.addEventListener("rvm:trim-end", () => {
    if (state.splitMode === "split" && state.audioDuration) scheduleSplitPreview(0);
  });
