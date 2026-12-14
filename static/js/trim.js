// trim.js — Trim audio (B4): dạng sóng, hai tay kéo, nghe thử đoạn.

import { $, formatDuration, toast } from "./ui.js";
import { state } from "./state.js";
import { onAudioChanged } from "./clips.js";
  // ======================================================= B4: trim audio — dạng sóng + 2 tay kéo
  const TRIM_MIN_SEC = 1;                   // khớp ffmpeg::TRIM_MIN_SEC (server trả 400 nếu ngắn hơn)
  const TRIM_EDGE_SNAP = 0.05;              // tay sát mép file → coi như không trim mép đó (không fade ở mép gốc)
  const WAVE_MAX_BYTES = 200 * 1024 * 1024; // > 200MB: bỏ qua vẽ dạng sóng, chỉ nhập số
  const WAVE_MAX_SEC = 90 * 60;             // PCM giải mã > ~1.9GB (float32 stereo 44.1k) — cũng bỏ vẽ
  const WAVE_BUCKETS = 1200;
  const WAVE_SAMPLE_STEP_MAX = 2000000;     // tối đa ~2 triệu mẫu khi lấy đỉnh (đủ mịn, không khóa UI)
  let waveCtx = null;

  function fmtTrim(sec) {
    if (!Number.isFinite(sec) || sec < 0) sec = 0;
    // Làm tròn trước khi tách (59.96s → "01:00.0", không phải "00:60.0").
    sec = Math.round(sec * 10) / 10;
    const h = Math.floor(sec / 3600);
    const m = Math.floor((sec % 3600) / 60);
    const s = sec - h * 3600 - m * 60;
    const ss = s.toFixed(1).padStart(4, "0");
    return h ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${String(m).padStart(2, "0")}:${ss}`;
  }
  // Nhận "ss", "ss.s", "m:ss", "mm:ss.s", "h:mm:ss(.s)"; dấu phẩy thập phân cũng OK.
  function parseTrimTime(str) {
    const parts = String(str).trim().replace(",", ".").split(":");
    if (parts.length > 3 || parts.some((p) => p === "")) return NaN;
    const nums = parts.map(Number);
    if (nums.some((n) => !Number.isFinite(n) || n < 0)) return NaN;
    for (let i = 1; i < nums.length; i++) if (nums[i] >= 60) return NaN;
    return nums.reduce((acc, n) => acc * 60 + n, 0);
  }

  function trimRange(a) {
    return a.trim ? [a.trim.start, a.trim.end] : [0, a.duration || 0];
  }
  // Đặt một mép (theo giây), kẹp trong [0, duration] và giữ đoạn ≥ 1 giây.
  function setTrimSide(a, side, value) {
    const d = a.duration || 0;
    if (d < TRIM_MIN_SEC || !Number.isFinite(value)) return;
    const [s, e] = trimRange(a);
    if (side === "start") applyTrim(a, Math.min(Math.max(0, value), e - TRIM_MIN_SEC), e);
    else applyTrim(a, s, Math.max(Math.min(d, value), s + TRIM_MIN_SEC));
  }
  // Dời cả đoạn giữ nguyên độ dài.
  function moveTrim(a, start, end) {
    const d = a.duration || 0;
    const len = end - start;
    if (len <= 0 || len > d) return;
    const s = Math.min(Math.max(0, start), d - len);
    applyTrim(a, s, s + len);
  }
  function applyTrim(a, start, end) {
    const d = a.duration || 0;
    const s = start <= TRIM_EDGE_SNAP ? 0 : start;
    const e = end >= d - TRIM_EDGE_SNAP ? d : end;
    const next = s <= 0 && e >= d ? null : { start: s, end: e };
    const cur = a.trim;
    if (cur === null && next === null) return;
    if ((cur === null) !== (next === null)) { a.trim = next; onAudioChanged(false); return; }
    if (cur && next && cur.start === next.start && cur.end === next.end) return;
    a.trim = next;
    onAudioChanged(false);
  }

  // ---- dạng sóng: Web Audio decodeAudioData → đỉnh theo bucket
  function computePeaks(buf) {
    const ch0 = buf.getChannelData(0);
    const ch1 = buf.numberOfChannels > 1 ? buf.getChannelData(1) : null;
    const n = ch0.length;
    const step = Math.max(1, Math.floor(n / WAVE_SAMPLE_STEP_MAX));
    const buckets = Math.max(1, Math.min(WAVE_BUCKETS, Math.floor(n / step)));
    const peaks = new Float32Array(buckets);
    let mx = 0;
    for (let i = 0; i < n; i += step) {
      const v = Math.abs(ch0[i]) + (ch1 ? Math.abs(ch1[i]) : 0);
      const b = Math.min(buckets - 1, Math.floor((i / n) * buckets));
      if (v > peaks[b]) peaks[b] = v;
      if (v > mx) mx = v;
    }
    const g = 1 / Math.max(mx, 0.05);
    for (let b = 0; b < buckets; b++) peaks[b] = Math.min(1, peaks[b] * g);
    return peaks;
  }
  // Hàng đợi giải mã dạng sóng: MỘT file mỗi lúc. decodeAudioData của file
  // 80–90 phút có thể chiếm ~1,9 GB PCM — giải mã song song nhiều file lớn
  // là nguyên nhân chính làm tab cạn bộ nhớ / crash trên máy 8 GB.
  let waveQueue = Promise.resolve();
  export async function loadWaveform(a) {
    if (a.waveState !== null) return;
    // Ô trim chỉ hiện ở Nâng cao: không giải mã hàng GB PCM vô ích trong
    // chế độ Cơ bản. Khi bật Nâng cao, clips.js sẽ gọi lại hàm này.
    if (state.uiMode !== "advanced") {
      a.waveState = "deferred";
      paintTrimBox(a);
      return;
    }
    if (a.file.size > WAVE_MAX_BYTES || (a.duration || 0) > WAVE_MAX_SEC) { a.waveState = "skipped"; paintTrimBox(a); return; }
    a.waveState = "loading";
    paintTrimBox(a);
    waveQueue = waveQueue.then(async () => {
      try {
        if (!waveCtx) waveCtx = new (window.AudioContext || window.webkitAudioContext)();
        const buf = await waveCtx.decodeAudioData(await a.file.arrayBuffer());
        a.peaks = computePeaks(buf);
        a.waveState = "ready";
      } catch {
        a.waveState = "error";
      }
      paintTrimBox(a);
    });
  }
  function drawWave(a, wave, s, e, d) {
    const canvas = wave.querySelector("canvas");
    const dpr = window.devicePixelRatio || 1;
    const W = wave.clientWidth, H = wave.clientHeight;
    if (!W || !H) return;
    const cw = Math.round(W * dpr), chh = Math.round(H * dpr);
    if (canvas.width !== cw || canvas.height !== chh) { canvas.width = cw; canvas.height = chh; }
    const ctx = canvas.getContext("2d");
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, W, H);
    const mid = H / 2;
    if (!a.peaks || !d) {
      ctx.fillStyle = "rgba(148,163,184,.28)";
      ctx.fillRect(0, mid - 1, W, 2);
      return;
    }
    const n = a.peaks.length;
    const hs = new Float32Array(W);
    for (let x = 0; x < W; x++) {
      const b0 = Math.floor((x / W) * n);
      const b1 = Math.max(b0 + 1, Math.floor(((x + 1) / W) * n));
      let mx = 0;
      for (let b = b0; b < b1; b++) if (a.peaks[b] > mx) mx = a.peaks[b];
      hs[x] = Math.max(1, mx * (H - 6));
    }
    const paint = (color) => {
      ctx.fillStyle = color;
      for (let x = 0; x < W; x++) ctx.fillRect(x, mid - hs[x] / 2, 1, hs[x]);
    };
    paint("rgba(148,163,184,.38)");
    ctx.save();
    ctx.beginPath();
    ctx.rect((s / d) * W, 0, Math.max(0, ((e - s) / d) * W), H);
    ctx.clip();
    paint("rgba(129,140,248,.95)");
    ctx.restore();
  }

  // ---- dựng hộp trim cho thẻ audio
  /** ---- dựng hộp trim cho thẻ audio */
  export function buildTrimBox(a) {
    const box = document.createElement("div");
    box.className = "trim-box adv-only"; // ô trim từng file chỉ hiện ở chế độ Nâng cao
    box.innerHTML = `
      <div class="trim-wave" data-testid="trim-wave">
        <canvas aria-hidden="true"></canvas>
        <div class="trim-sel" aria-hidden="true"></div>
        <div class="trim-msg" aria-live="polite"></div>
        <button type="button" class="trim-handle" data-side="start" role="slider" aria-label="Điểm bắt đầu đoạn giữ" aria-valuemin="0"></button>
        <button type="button" class="trim-handle" data-side="end" role="slider" aria-label="Điểm kết thúc đoạn giữ" aria-valuemin="0"></button>
      </div>
      <div class="trim-tools">
        <input class="trim-time" data-side="start" type="text" inputmode="decimal" aria-label="Bắt đầu đoạn giữ (mm:ss.s)" spellcheck="false" autocomplete="off">
        <span class="trim-sep">→</span>
        <input class="trim-time" data-side="end" type="text" inputmode="decimal" aria-label="Kết thúc đoạn giữ (mm:ss.s)" spellcheck="false" autocomplete="off">
        <button type="button" class="trim-btn teal" data-act="preview" title="Nghe thử đoạn đã chọn">▶ Nghe thử đoạn</button>
        <button type="button" class="trim-btn" data-act="silence" title="Dò im lặng đầu/cuối (silencedetect) và tự đặt điểm trim">✂ Cắt im lặng đầu/cuối</button>
        <button type="button" class="trim-btn" data-act="reset" title="Bỏ trim — dùng cả file">Đặt lại</button>
        <span class="trim-len"></span>
      </div>`;
    attachTrimBox(box, a);
    return box;
  }
  function cardOf(a) {
    const i = state.audioFiles.indexOf(a);
    return i >= 0 ? $("audio-list").children[i] || null : null;
  }
  // Vẽ lại một hộp trim theo trạng thái entry (tay, vùng chọn, ô giờ, nhãn, sóng).
  /** Vẽ lại một hộp trim theo trạng thái entry (tay, vùng chọn, ô giờ, nhãn, sóng). */
  export function paintTrimBox(a) {
    const card = cardOf(a);
    const box = card && card.querySelector(".trim-box");
    if (!box) return;
    const d = a.duration || 0;
    const [s, e] = trimRange(a);
    // Không có dạng sóng (file > 200MB / > 90 phút, hoặc giải mã lỗi) → chỉ nhập số, tắt tay kéo.
    const skipped = a.waveState === "skipped", waveErr = a.waveState === "error";
    const noWave = skipped || waveErr;
    const disabled = d < TRIM_MIN_SEC;
    const pct = (t) => `${d ? (t / d) * 100 : 0}%`;
    const wave = box.querySelector(".trim-wave");
    wave.classList.toggle("disabled", disabled);
    wave.classList.toggle("skipped", skipped);
    wave.classList.toggle("error", waveErr);
    box.querySelector(".trim-msg").textContent = skipped
      ? "File quá lớn (> 200MB hoặc > 90 phút) — không vẽ dạng sóng. Nhập thời gian bên dưới để chọn đoạn."
      : waveErr ? "Không giải mã được dạng sóng — nhập thời gian bên dưới để chọn đoạn." : "";
    box.querySelector(".trim-sel").style.left = pct(s);
    box.querySelector(".trim-sel").style.width = `${d ? ((e - s) / d) * 100 : 100}%`;
    for (const [side, val] of [["start", s], ["end", e]]) {
      const h = box.querySelector(`.trim-handle[data-side="${side}"]`);
      h.style.left = pct(val);
      h.disabled = disabled || noWave;
      h.setAttribute("aria-valuemax", d.toFixed(2));
      h.setAttribute("aria-valuenow", val.toFixed(2));
      h.setAttribute("aria-valuetext", fmtTrim(val));
      const inp = box.querySelector(`.trim-time[data-side="${side}"]`);
      inp.disabled = disabled;
      if (document.activeElement !== inp) inp.value = fmtTrim(val);
    }
    const len = box.querySelector(".trim-len");
    if (a.trim) { len.textContent = `giữ ${fmtTrim(e - s)} / ${fmtTrim(d)}`; len.classList.add("trimmed"); }
    else { len.textContent = d ? `toàn file · ${fmtTrim(d)}` : "đang đọc…"; len.classList.remove("trimmed"); }
    card.classList.toggle("trimmed", !!a.trim);
    const durEl = card.querySelector(".c-dur");
    if (durEl) durEl.textContent = a.trim ? `giữ ${formatDuration(e - s)} của ${formatDuration(d)}` : formatDuration(d);
    box.querySelector('.trim-btn[data-act="reset"]').disabled = !a.trim;
    box.querySelector('.trim-btn[data-act="preview"]').disabled = disabled;
    box.querySelector('.trim-btn[data-act="silence"]').disabled = disabled || a.silenceBusy;
    wave.title = a.waveState === "deferred" ? "Bật chế độ Nâng cao để vẽ dạng sóng và kéo chọn đoạn"
      : a.waveState === "skipped" ? "File > 200MB — không vẽ dạng sóng, nhập thời gian để chọn đoạn"
      : a.waveState === "error" ? "Không giải mã được dạng sóng — nhập thời gian để chọn đoạn"
      : a.waveState === "loading" ? "Đang vẽ dạng sóng…" : "Kéo 2 tay để chọn đoạn giữ (phím ← → ±0.1s, Shift ±1s)";
    drawWave(a, wave, s, e, d);
  }
  function attachTrimBox(box, a) {
    const wave = box.querySelector(".trim-wave");
    let drag = null; // { side: "start"|"end"|"move", pointerId, offStart, offEnd }
    const timeAt = (clientX) => {
      const r = wave.getBoundingClientRect();
      return Math.min(Math.max(0, (clientX - r.left) / Math.max(1, r.width)), 1) * (a.duration || 0);
    };
    const card = () => box.closest(".audio-card");
    wave.addEventListener("pointerdown", (e) => {
      if ((a.duration || 0) < TRIM_MIN_SEC) return;
      if (a.waveState === "skipped" || a.waveState === "error") return; // không có sóng → chỉ nhập số
      if (e.pointerType === "mouse" && e.button !== 0) return;
      e.preventDefault();
      if (card()) card().draggable = false;
      state.trimDragging = true;
      const t = timeAt(e.clientX);
      const [s, en] = trimRange(a);
      let handle = e.target.closest(".trim-handle");
      // Tay kéo ở sát mép: bấm đúng tâm tay (chính là mép sóng) có thể trúng canvas → xét theo khoảng cách
      // pixel tới tâm tay (≤ 10px) để luôn thấy là đang nắm tay kéo, không phải dời cả đoạn.
      if (!handle && a.duration > 0) {
        const r = wave.getBoundingClientRect();
        const dx = (v) => Math.abs(e.clientX - (r.left + (v / a.duration) * r.width));
        const ds = dx(s), de = dx(en);
        if (Math.min(ds, de) <= 10) handle = box.querySelector(`.trim-handle[data-side="${ds <= de ? "start" : "end"}"]`);
      }
      if (handle) drag = { side: handle.dataset.side };
      else if (t > s && t < en) drag = { side: "move", offStart: t - s, offEnd: en - t };
      else drag = { side: Math.abs(t - s) <= Math.abs(t - en) ? "start" : "end" };
      drag.pointerId = e.pointerId;
      drag.handle = box.querySelector(`.trim-handle[data-side="${drag.side}"]`);
      try { wave.setPointerCapture(e.pointerId); } catch { /* trình duyệt không hỗ trợ */ }
      if (drag.handle) { drag.handle.classList.add("dragging"); drag.handle.focus({ preventScroll: true }); }
      if (drag.side === "move") moveTrim(a, t - drag.offStart, t + drag.offEnd);
      else setTrimSide(a, drag.side, t);
    });
    wave.addEventListener("pointermove", (e) => {
      if (!drag || e.pointerId !== drag.pointerId) return;
      const t = timeAt(e.clientX);
      if (drag.side === "move") moveTrim(a, t - drag.offStart, t + drag.offEnd);
      else setTrimSide(a, drag.side, t);
    });
    const end = (e) => {
      if (!drag || e.pointerId !== drag.pointerId) return;
      if (drag.handle) drag.handle.classList.remove("dragging");
      if (card()) card().draggable = true;
      drag = null;
      state.trimDragging = false;
      // Báo cho split.js chạy lại dò im lặng sau khi tay kéo đã rời.
      window.dispatchEvent(new Event("rvm:trim-end"));
    };
    wave.addEventListener("pointerup", end);
    wave.addEventListener("pointercancel", end);
    // Bàn phím trên tay kéo: ← → ±0.1s (Shift ±1s), Home/End = mép cuối có thể của tay đó.
    for (const h of box.querySelectorAll(".trim-handle")) {
      h.addEventListener("keydown", (e) => {
        const side = h.dataset.side;
        const [s, en] = trimRange(a);
        const cur = side === "start" ? s : en;
        const step = e.shiftKey ? 1 : 0.1;
        let next = null;
        if (e.key === "ArrowLeft" || e.key === "ArrowDown") next = cur - step;
        else if (e.key === "ArrowRight" || e.key === "ArrowUp") next = cur + step;
        else if (e.key === "Home") next = side === "start" ? 0 : s + TRIM_MIN_SEC;
        else if (e.key === "End") next = side === "start" ? en - TRIM_MIN_SEC : a.duration;
        else return;
        e.preventDefault();
        setTrimSide(a, side, next);
      });
    }
    // Ô nhập mm:ss.s: áp dụng khi rời ô / Enter; sai định dạng → báo và hiện lại giá trị cũ.
    for (const inp of box.querySelectorAll(".trim-time")) {
      inp.addEventListener("change", () => {
        const v = parseTrimTime(inp.value);
        if (!Number.isFinite(v)) {
          paintTrimBox(a);
          toast("Thời gian không hợp lệ — nhập dạng mm:ss.s (vd. 00:12.5).", "err");
          return;
        }
        setTrimSide(a, inp.dataset.side, v);
        paintTrimBox(a);
      });
      inp.addEventListener("keydown", (e) => { if (e.key === "Enter") inp.blur(); });
      inp.addEventListener("pointerdown", (e) => e.stopPropagation());
    }
    box.querySelector('.trim-btn[data-act="reset"]').addEventListener("click", () => applyTrim(a, 0, a.duration));
    box.querySelector('.trim-btn[data-act="preview"]').addEventListener("click", () => previewTrim(a, box));
    box.querySelector('.trim-btn[data-act="silence"]').addEventListener("click", () => detectSilence(a, box));
  }

  // ---- nghe thử đoạn đã chọn (dừng đúng điểm end bằng rAF)
  const trimPlayer = new Audio();
  trimPlayer.preload = "metadata";
  export let trimPreview = null; // { entry, end, raf, btn }
  export function stopTrimPreview() {
    if (!trimPreview) return;
    cancelAnimationFrame(trimPreview.raf);
    if (trimPreview.btn) { trimPreview.btn.classList.remove("on"); trimPreview.btn.textContent = "▶ Nghe thử đoạn"; }
    trimPlayer.pause();
    trimPreview = null;
  }
  function previewTrim(a, box) {
    if (trimPreview && trimPreview.entry === a) { stopTrimPreview(); return; }
    stopTrimPreview();
    document.dispatchEvent(new CustomEvent("rvm-trim-preview")); // dừng mini player của thẻ khác
    const [, e] = trimRange(a);
    const btn = box.querySelector('.trim-btn[data-act="preview"]');
    const start = () => {
      try { trimPlayer.currentTime = a.trim ? a.trim.start : 0; } catch { /* chưa seek được */ }
      trimPlayer.play().catch(() => {});
      trimPreview = { entry: a, end: e, btn, raf: 0 };
      btn.classList.add("on");
      btn.textContent = "⏸ Dừng nghe";
      const tick = () => {
        if (!trimPreview) return;
        if (trimPlayer.currentTime >= trimPreview.end || trimPlayer.ended) { stopTrimPreview(); return; }
        trimPreview.raf = requestAnimationFrame(tick);
      };
      tick();
    };
    trimPlayer.src = a.url;
    if (trimPlayer.readyState >= 1) start();
    else trimPlayer.addEventListener("loadedmetadata", start, { once: true });
  }
  document.addEventListener("rvm-mini-playing", stopTrimPreview);

  // ---- cắt im lặng đầu/cuối: server chạy silencedetect (POST /api/audio-silence) → tự đặt trim
  async function detectSilence(a, box) {
    if (a.silenceBusy) return;
    a.silenceBusy = true;
    const btn = box.querySelector('.trim-btn[data-act="silence"]');
    const old = btn.textContent;
    btn.textContent = "Đang dò…";
    paintTrimBox(a);
    try {
      const form = new FormData();
      form.append("audio", a.file, a.file.name);
      const res = await fetch("/api/audio-silence", { method: "POST", body: form });
      const data = await res.json();
      if (!res.ok) throw new Error(data.error || `Lỗi HTTP ${res.status}`);
      const d = a.duration || data.duration || 0;
      if (Math.abs(data.start) < 0.05 && Math.abs(data.end - d) < 0.05) {
        toast(`"${a.file.name}": không có im lặng đầu/cuối đáng kể.`, "info");
      } else {
        applyTrim(a, data.start, data.end);
        toast(`"${a.file.name}": cắt im lặng → giữ ${fmtTrim(data.end - data.start)} / ${fmtTrim(data.duration ?? d)}.`, "ok");
      }
    } catch (err) {
      toast(`Dò im lặng lỗi: ${err.message}`, "err", 5000);
    }
    a.silenceBusy = false;
    btn.textContent = old;
    paintTrimBox(a);
  }
  // Đổi kích thước cửa sổ / cột → vẽ lại sóng theo bề rộng mới.
  if (window.ResizeObserver) new ResizeObserver(() => state.audioFiles.forEach(paintTrimBox)).observe($("audio-list"));
