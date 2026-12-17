// overlay.js — Chữ overlay, phụ đề, watermark, ASR engine + bảng cue (F3).

import { $, fetchRetry, formatBytes, syncSegAria, toast, updateStats } from "./ui.js";
import { state } from "./state.js";
import { updateDurationWarnings } from "./split.js";
import { updateLoopNote } from "./clips.js";
import { downloadBlob } from "./templates.js";
import { clockTenths } from "./auto.js";
import { collectOverlayOptions, updateOverlayPreview } from "./fonts.js";
  // ======================================================= overlay
  /** Tải danh sách font hệ thống + font upload cho các ô chọn font. */
  export function loadFonts() {
    fetchRetry("/api/fonts")
      .then((d) => {
        state.fonts = d.fonts || [];
        for (const sel of ["txt-font", "sub-font"]) {
          const el = $(sel);
          if (!el) continue;
          for (const f of state.fonts) {
            const o = document.createElement("option");
            o.value = f;
            o.textContent = f;
            el.appendChild(o);
          }
        }
      })
      .catch(() => {});
  }

  $("ovl-tabs").addEventListener("click", (e) => {
    const btn = e.target.closest(".tab-btn");
    if (!btn) return;
    document.querySelectorAll("#ovl-tabs .tab-btn").forEach((b) => b.classList.toggle("selected", b === btn));
    document.querySelectorAll(".tab-panel").forEach((p) => p.classList.remove("show"));
    $("tab-" + btn.dataset.tab).classList.add("show");
  });

  export function bindSegRow(rowId, cb) {
    $(rowId).addEventListener("click", (e) => {
      const btn = e.target.closest(".seg-btn");
      if (!btn) return;
      $(rowId).querySelectorAll(".seg-btn").forEach((b) => b.classList.toggle("selected", b === btn));
      syncSegAria($(rowId));
      cb(btn.dataset);
      updateOverlayPreview();
    });
  }
  export function segValue(rowId) {
    const s = $(rowId).querySelector(".seg-btn.selected");
    return s ? s.dataset : null;
  }

  function bindColorPair(pickerId, hexId) {
    $(pickerId).addEventListener("input", (e) => { $(hexId).value = e.target.value.toUpperCase(); updateOverlayPreview(); });
    $(hexId).addEventListener("change", (e) => {
      const v = e.target.value.trim();
      if (/^#[0-9a-fA-F]{6}$/.test(v)) $(pickerId).value = v.toLowerCase();
      updateOverlayPreview();
    });
  }
  bindColorPair("txt-color", "txt-color-hex");
  bindColorPair("txt-border-color", "txt-border-color-hex");
  bindColorPair("sub-color", "sub-color-hex");
  bindColorPair("wm-color", "wm-color-hex");

  // Slider fill gradient + value.
  /** Tô màu phần đã kéo của input[type=range]. */
  export function paintSlider(el) {
    const min = Number(el.min) || 0, max = Number(el.max) || 100;
    const pct = ((Number(el.value) - min) / (max - min)) * 100;
    el.style.setProperty("--fill", `${pct}%`);
  }
  export function bindSlider(id, labelId, suffix, fmt) {
    const el = $(id);
    paintSlider(el);
    el.addEventListener("input", () => {
      $(labelId).textContent = fmt ? fmt(el.value) : el.value + suffix;
      paintSlider(el);
      updateOverlayPreview();
    });
  }
  bindSlider("txt-size", "txt-size-value", "");
  bindSlider("txt-border", "txt-border-value", "");
  bindSlider("txt-spacing", "txt-spacing-value", "");
  bindSlider("sub-size", "sub-size-value", "");
  bindSlider("wm-size", "wm-size-value", "");
  bindSlider("wm-opacity", "wm-opacity-value", "%", (v) => `${v}%`);
  bindSlider("wm-margin", "wm-margin-value", "");
  bindSlider("wm-border", "wm-border-value", "");
  bindSlider("wm-logo-scale", "wm-logo-scale-value", "%", (v) => `${v}%`);
  bindSlider("opt-volume", "volume-value", "%", (v) => `${v}%`);
  bindSlider("opt-fade", "fade-value", " giây", (v) => `${v} giây`);
  bindSlider("opt-xfade", "xfade-value", "", (v) => (Number(v) === 0 ? "Tắt" : `${v} giây`));
  bindSlider("opt-loop-crossfade", "loop-crossfade-value", "", (v) => (Number(v) === 0 ? "Tắt" : `${v} giây`));
  // B4: đổi xfade/crossfade → độ dài chuỗi và trạng thái crossfade trên ghi chú lặp đổi theo.
  $("opt-xfade").addEventListener("input", updateLoopNote);
  $("opt-loop-crossfade").addEventListener("input", updateLoopNote);

  // Control style bản 0.3: hiện/ẩn pair, đổi màu đổi preview ngay.
  $("txt-box-enable").addEventListener("change", (e) => {
    $("txt-box-pair").hidden = !e.target.checked;
    updateOverlayPreview();
  });
  $("txt-shadow-enable").addEventListener("change", (e) => {
    $("txt-shadow-pair").hidden = !e.target.checked;
    updateOverlayPreview();
  });
  for (const id of ["txt-box-color", "txt-shadow-color", "txt-box-opacity", "txt-box-padding", "txt-shadow-offset"]) {
    $(id).addEventListener("input", updateOverlayPreview);
  }
  $("txt-uppercase").addEventListener("change", updateOverlayPreview);

  for (const id of ["txt-content", "txt-start", "txt-end", "txt-font", "sub-font", "wm-name", "wm-position", "wm-move-every", "custom-w", "custom-h"]) {
    const el = $(id);
    el.addEventListener("input", () => { updateOverlayPreview(); updateDurationWarnings(); updateStats(); });
    el.addEventListener("change", () => { updateOverlayPreview(); updateDurationWarnings(); });
  }
  for (const id of ["txt-enable", "sub-enable", "wm-enable", "wm-shadow", "wm-moving", "opt-fast", "opt-progress", "opt-viz", "opt-quality"]) {
    $(id).addEventListener("change", updateOverlayPreview);
  }

  // M4: hiện/ẩn + nhãn live cho các điều khiển visualizer / màu thanh tiến độ.
  /** M4: hiện/ẩn + nhãn live cho các điều khiển visualizer / màu thanh tiến độ. */
  import { pokeAuto } from "./ui.js";

  export function syncVizControls() {
    const vizOn = $("opt-viz").value !== "none";
    $("viz-opts").hidden = !vizOn;
    $("progress-color-field").hidden = !$("opt-progress").checked;
    $("progress-scope-field").hidden = !$("opt-progress").checked;
    $("viz-height-value").textContent = `${$("opt-viz-height").value}%`;
    $("viz-opacity-value").textContent = `${$("opt-viz-opacity").value}%`;
  }
  for (const id of ["opt-viz", "opt-progress", "opt-viz-position", "opt-viz-height", "opt-viz-color", "opt-viz-opacity", "opt-progress-color", "opt-progress-scope"]) {
    $(id).addEventListener("input", syncVizControls);
    $(id).addEventListener("change", syncVizControls);
  }

  // Chế độ nguồn phụ đề: Tự động (ASR) hay Tệp .srt.
  $("sub-source-row").addEventListener("click", (e) => {
    const btn = e.target.closest("[data-subsrc]");
    if (!btn) return;
    $("sub-source-row").querySelectorAll(".seg-btn").forEach((b) => b.classList.toggle("selected", b === btn));
    syncSegAria($("sub-source-row"));
    state.subSource = btn.dataset.subsrc;
    $("sub-file-field").style.display = state.subSource === "file" ? "" : "none";
    $("sub-auto-note").style.display = state.subSource === "auto" ? "" : "none";
    $("sub-engine-block").style.display = state.subSource === "auto" ? "" : "none";
    updateOverlayPreview();
    pokeAuto("sub");
  });
  $("sub-file-field").style.display = "none";
  $("sub-auto-note").style.display = "";
  $("sub-engine-block").style.display = "";

  // 0.8: setter dùng chung cho ô upload và khi nạp phụ đề từ dự án đã lưu.
  export function setSubFile(file, note = "") {
    state.subFile = file || null;
    const badge = $("sub-file-badge");
    badge.hidden = !state.subFile;
    badge.textContent = state.subFile ? `✓ ${state.subFile.name} (${formatBytes(state.subFile.size)})${note ? ` — ${note}` : ""}` : "";
    updateOverlayPreview();
  }
  $("sub-file").addEventListener("change", (e) => {
    setSubFile(e.target.files[0] || null);
    if (!state.subFile) return;
    // Có file .srt → dùng file này khi xuất (nguồn "Tệp .srt") và bật phụ đề.
    state.subSource = "file";
    $("sub-enable").checked = true;
    $("sub-source-row").querySelectorAll(".seg-btn").forEach((b) => b.classList.toggle("selected", b.dataset.subsrc === "file"));
    syncSegAria($("sub-source-row"));
    pokeAuto("sub");
  });

  // ================================================== F3: ASR engine + bảng cue
  let cueState = [];          // [{start, end, text}] đang sửa trong bảng
  let asrJobId = null;
  let asrAssText = "";        // .ass job trả về (karaoke khi bật)

  function updateAsrEngineUI() {
    const local = $("sub-asr-engine").value === "local";
    $("asr-engine-label").textContent = local ? "Chạy trên máy bạn" : "Dùng dịch vụ online";
    $("subsrc-auto-label").textContent = local ? "Chạy trên máy bạn" : "Dùng dịch vụ online";
    $("sub-asr-model").disabled = !local;
    if (local) {
      $("asr-engine-note").textContent = state.asrLocalAvailable === false
        ? "whisper-cli chưa cài trên máy — job sẽ báo kèm hướng dẫn cài. Cài xong mới chạy local được."
        : "Audio không rời máy bạn. Model tự tải ở lần đầu dùng (kiểm SHA-256).";
    } else {
      $("asr-engine-note").textContent = "Đang dùng dịch vụ online — audio được gửi tới máy chủ nhận dạng z.ai.";
    }
  }
  $("sub-asr-engine").addEventListener("change", updateAsrEngineUI);

  export async function loadAsrCapabilities() {
    try {
      const res = await fetch("/api/capabilities");
      const d = await res.json();
      const a = d.asr || {};
      state.asrLocalAvailable = !!a.local_available;
      // "Local mặc định khi sẵn sàng": máy chưa có whisper-cli → chọn online.
      if (!a.local_available && $("sub-asr-engine").value === "local") {
        $("sub-asr-engine").value = "online";
      }
    } catch (e) {
      state.asrLocalAvailable = null;
    }
    updateAsrEngineUI();
    pokeAuto("asr");
  }

  // Ô thời gian của bảng cue: "mm:ss.s", từ 1 giờ "h:mm:ss.s". Làm tròn về
  // 0,1s TRƯỚC khi tách phút (auto.js clockTenths) — cue kết thúc ở 59.96s
  // hiện "01:00.0", không phải "00:60.0".
  function fmtCueTime(sec) {
    return clockTenths(sec);
  }
  function parseCueTime(v) {
    const t = String(v || "").trim().replace(",", ".");
    let m = t.match(/^(\d+):(\d{1,2}):(\d+(?:\.\d+)?)$/); // h:mm:ss(.s)
    if (m) return Number(m[1]) * 3600 + Number(m[2]) * 60 + Number(m[3]);
    m = t.match(/^(\d+):(\d+(?:\.\d+)?)$/); // m:ss(.s)
    if (m) return Number(m[1]) * 60 + Number(m[2]);
    const n = Number(t);
    return isFinite(n) && n >= 0 ? n : null;
  }

  function renderCueTable() {
    const tb = $("cue-tbody");
    tb.innerHTML = "";
    cueState.forEach((c, i) => {
      const tr = document.createElement("tr");
      tr.style.borderTop = "1px solid var(--border)";
      const td = (html) => {
        const el = document.createElement("td");
        el.style.padding = "4px 6px";
        el.innerHTML = html;
        return el;
      };
      tr.appendChild(td(`${i + 1}`));
      const mkInput = (value, cls, maxlen, label) => {
        const inp = document.createElement("input");
        inp.type = "text";
        inp.value = value;
        inp.className = cls;
        inp.setAttribute("aria-label", label);
        inp.maxLength = maxlen;
        inp.style.cssText = "font-size:.78rem;padding:3px 6px;border:1px solid var(--border);border-radius:6px;background:transparent;color:inherit;";
        return inp;
      };
      // "h:mm:ss.s" dài 10 ký tự (cũ: 9 — thiếu khi cue vượt 1 giờ).
      const cStart = mkInput(fmtCueTime(c.start), "cue-start", 10, `Bắt đầu cue ${i + 1}`);
      const cEnd = mkInput(fmtCueTime(c.end), "cue-end", 10, `Kết thúc cue ${i + 1}`);
      const cText = mkInput(c.text, "cue-text", 500, `Nội dung cue ${i + 1}`);
      cText.style.width = "100%";
      const set = (fn) => (e) => { fn(e.target.value, cueState.indexOf(c)); };
      cStart.addEventListener("change", set((v, i) => { const t = parseCueTime(v); if (t !== null) cueState[i].start = t; cStart.value = fmtCueTime(cueState[i].start); }));
      cEnd.addEventListener("change", set((v, i) => { const t = parseCueTime(v); if (t !== null) cueState[i].end = t; cEnd.value = fmtCueTime(cueState[i].end); }));
      cText.addEventListener("input", set((v, i) => { cueState[i].text = v; }));
      const t1 = td(""); t1.appendChild(cStart); tr.appendChild(t1);
      const t2 = td(""); t2.appendChild(cEnd); tr.appendChild(t2);
      const t3 = td(""); t3.appendChild(cText); tr.appendChild(t3);
      const del = document.createElement("button");
      del.type = "button";
      del.className = "btn";
      del.textContent = "✕";
      del.style.cssText = "font-size:.72rem;padding:2px 8px;";
      del.addEventListener("click", () => { cueState.splice(i, 1); renderCueTable(); });
      const t4 = td(""); t4.appendChild(del); tr.appendChild(t4);
      tb.appendChild(tr);
    });
  }

  function cuesToSrt(cues) {
    return cues
      .map((c, i) => `${i + 1}\n${srtStamp(c.start)} --> ${srtStamp(c.end)}\n${String(c.text || "").replace(/\r?\n/g, " ")}\n`)
      .join("\n");
  }
  function srtStamp(sec) {
    const s = Math.max(0, Number(sec) || 0);
    const ms = Math.round(s * 1000);
    const p = (n, w) => String(n).padStart(w, "0");
    return `${p(Math.floor(ms / 3600000), 2)}:${p(Math.floor(ms / 60000) % 60, 2)}:${p(Math.floor(ms / 1000) % 60, 2)},${p(ms % 1000, 3)}`;
  }
  function parseSrtText(text) {
    const cues = [];
    const re = /(\d+)\s*(\d{1,2}):(\d{2}):(\d{2})[,.](\d{1,3})\s*-->\s*(\d{1,2}):(\d{2}):(\d{2})[,.](\d{1,3})\r?\n([\s\S]*?)(?:\r?\n\r?\n|$)/g;
    let m;
    while ((m = re.exec(text)) !== null) {
      cues.push({
        start: (+m[2]) * 3600 + (+m[3]) * 60 + (+m[4]) + (+m[5].padEnd(3, "0")) / 1000,
        end: (+m[6]) * 3600 + (+m[7]) * 60 + (+m[8]) + (+m[9].padEnd(3, "0")) / 1000,
        text: m[10].split(/\r?\n/).join("\n").trim(),
      });
    }
    return cues;
  }

  function onAsrDone(d) {
    const asr = d.asr || {};
    $("asr-status").textContent = `Xong — ${asr.engine_label || ""}${(asr.warnings || []).length ? ` · ${(asr.warnings || []).length} lưu ý` : ""}`;
    (asr.warnings || []).forEach((w) => toast(w, "info", 7000));
    asrAssText = asr.ass || "";
    cueState = (asr.cues || []).map((c) => ({ start: c.start, end: c.end, text: c.text }));
    $("cue-block").hidden = cueState.length === 0;
    renderCueTable();
  }

  async function pollAsrJob() {
    const t0 = Date.now();
    for (;;) {
      const res = await fetch(`/api/jobs/${asrJobId}`);
      const d = await res.json();
      if (!res.ok) throw new Error(d.error ? d.error.message : `HTTP ${res.status}`);
      const pct = Math.round(d.progress || 0);
      if (d.status === "queued") $("asr-status").textContent = `Đang chờ (vị trí ${d.queue_pos ?? "?"})…`;
      else if (d.status === "running") $("asr-status").textContent = `Đang nhận dạng… ${pct}%`;
      else if (d.status === "done") { onAsrDone(d); return; }
      else if (d.status === "error") throw new Error(d.error || "Job nhận dạng lỗi");
      else if (d.status === "cancelled") { $("asr-status").textContent = "Đã huỷ nhận dạng."; return; }
      if (Date.now() - t0 > 60 * 60 * 1000) throw new Error("Quá 60 phút");
      await new Promise((r) => setTimeout(r, 700));
    }
  }

  async function runAsrNow() {
    if (!state.audioFiles.length) { toast("Chưa có file audio để nhận dạng.", "err"); return; }
    const fd = new FormData();
    state.audioFiles.forEach((a) => fd.append("audio", a.file, a.file.name));
    const sub = collectOverlayOptions().subtitle;
    const trims = state.audioFiles
      .map((a, index) => (a.trim ? { index, start: a.trim.start, end: a.trim.end } : null))
      .filter(Boolean);
    fd.append("options", JSON.stringify({
      engine: sub.asr_engine, model: sub.asr_model, language: sub.asr_lang,
      karaoke: sub.karaoke, karaoke_read_color: sub.karaoke_read_color,
      karaoke_unread_color: sub.karaoke_unread_color,
      max_chars_per_line: 42, max_lines: 2, audio_trim: trims,
    }));
    $("btn-asr-run").disabled = true;
    $("btn-asr-cancel").hidden = false;
    $("asr-status").textContent = "Đang gửi audio…";
    try {
      const res = await fetch("/api/asr", { method: "POST", body: fd });
      const d = await res.json();
      if (!res.ok) throw new Error(d.error ? d.error.message : `HTTP ${res.status}`);
      asrJobId = d.id;
      await pollAsrJob();
    } catch (e) {
      $("asr-status").textContent = "";
      toast(`Nhận dạng lỗi: ${e.message}`, "err", 9000);
    } finally {
      $("btn-asr-run").disabled = false;
      $("btn-asr-cancel").hidden = true;
    }
  }
  $("btn-asr-run").addEventListener("click", runAsrNow);
  $("btn-asr-cancel").addEventListener("click", async () => {
    if (!asrJobId) return;
    try { await fetch(`/api/jobs/${asrJobId}/cancel`, { method: "POST" }); } catch (e) {}
  });

  $("btn-cue-replace").addEventListener("click", () => {
    const find = $("cue-find").value;
    if (!find) { toast("Nhập chữ cần tìm trước.", "err"); return; }
    const rep2 = $("cue-replace").value;
    let n = 0;
    cueState.forEach((c) => {
      const t = String(c.text).split(find).length - 1;
      if (t) { c.text = String(c.text).split(find).join(rep2); n += t; }
    });
    renderCueTable();
    toast(n ? `Đã thay ${n} chỗ.` : "Không tìm thấy.", n ? "ok" : "info");
  });

  $("btn-cue-open-srt").addEventListener("click", () => $("cue-srt-input").click());
  $("cue-srt-input").addEventListener("change", async (e) => {
    const f = e.target.files[0];
    if (!f) return;
    const text = await f.text();
    cueState = parseSrtText(text);
    $("cue-block").hidden = cueState.length === 0;
    renderCueTable();
    if (!cueState.length) toast("File .srt không đọc được cue nào.", "err");
    else toast(`Đã mở ${cueState.length} cue từ ${f.name}.`, "ok");
    e.target.value = "";
  });

  $("btn-cue-download").addEventListener("click", () => {
    if (!cueState.length) { toast("Chưa có cue nào.", "err"); return; }
    downloadBlob(new Blob([cuesToSrt(cueState)], { type: "application/x-subrip" }), "phu_de.srt");
  });

  $("btn-cue-use").addEventListener("click", () => {
    if (!cueState.length) { toast("Chưa có cue nào.", "err"); return; }
    const file = new File([cuesToSrt(cueState)], "phu_de.srt", { type: "application/x-subrip" });
    state.subFile = file;
    // Đổi sang nguồn "Tệp .srt" để lần xuất dùng đúng phụ đề đã sửa.
    state.subSource = "file";
    $("sub-source-row").querySelectorAll(".seg-btn").forEach((b) => b.classList.toggle("selected", b.dataset.subsrc === "file"));
    syncSegAria($("sub-source-row"));
    $("sub-file-field").style.display = "";
    $("sub-auto-note").style.display = "none";
    $("sub-engine-block").style.display = "none";
    const badge = $("sub-file-badge");
    badge.hidden = false;
    badge.textContent = `✓ ${file.name} (${formatBytes(file.size)}) — đã nhận dạng + sửa`;
    toast("Đã gắn phụ đề đã sửa — lần xuất sẽ dùng file này.", "ok");
    updateOverlayPreview();
  });
