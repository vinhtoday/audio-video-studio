// clips.js — Nguồn: drop zones, danh sách audio nhiều file, danh sách clip video.

import { $, formatBytes, formatDuration, hideError, showError, updateStats } from "./ui.js";
import { state } from "./state.js";
import { updateDurationWarnings } from "./split.js";
import { buildTrimBox, loadWaveform, paintTrimBox, stopTrimPreview, trimPreview } from "./trim.js";
import { updatePreviewFrame } from "./preview.js";
import { refreshExportButton } from "./export.js";
import { renderCreditRows } from "./post.js";
  // ======================================================= drop zones
  function setupDropZone(zoneId, inputId, handler) {
    const zone = $(zoneId);
    const input = $(inputId);
    zone.addEventListener("click", () => input.click());
    zone.addEventListener("keydown", (e) => {
      if (e.key === " " || e.key === "Enter") { e.preventDefault(); input.click(); }
    });
    input.addEventListener("change", () => {
      handler(input.files);
      input.value = "";
    });
    for (const ev of ["dragenter", "dragover"]) {
      zone.addEventListener(ev, (e) => {
        e.preventDefault();
        zone.classList.add("drag");
      });
    }
    for (const ev of ["dragleave", "drop"]) {
      zone.addEventListener(ev, (e) => {
        e.preventDefault();
        zone.classList.remove("drag");
      });
    }
    zone.addEventListener("drop", (e) => {
      handler(e.dataTransfer.files);
    });
  }

  setupDropZone("dz-video", "file-video", (files) => {
    for (const f of files || []) addClip(f);
  });

  setupDropZone("dz-audio", "file-audio", (files) => {
    for (const f of files || []) {
      hideError();
      // KHÔNG chặn theo MIME type: .m4a đôi khi báo "video/mp4", file lạ
      // type trống — server đã probe bằng ffprobe và báo lỗi rõ nếu hỏng.
      addAudioFile(f);
    }
  });

  // 0.8: xoá toàn bộ nguồn đang chọn (dùng trước khi nạp một dự án).
  export function clearAllSources() {
    for (const c of state.clips) URL.revokeObjectURL(c.url);
    state.clips = [];
    for (const a of state.audioFiles) URL.revokeObjectURL(a.url);
    state.audioFiles = [];
    state.audioDuration = 0;
    renderClips();
    renderAudioList();
    updateLoopNote();
    updatePreviewFrame();
    updateStats();
    refreshExportButton();
  }

  // ======================================================= audio list (nhiều file)
  export function addAudioFile(file) {
    const probeAudio = document.createElement("audio");
    probeAudio.preload = "metadata";
    // B4: entry giữ cả URL object (dùng chung cho probe + nghe thử đoạn) và trim riêng của file.
    // Bỏ file → mất trim của file đó; thêm file mới → không có trim.
    const entry = { file, duration: 0, url: URL.createObjectURL(file), trim: null, peaks: null, waveState: null, silenceBusy: false };
    state.audioFiles.push(entry);
    // Gắn listener TRƯỚC khi gán src: file nhỏ load metadata gần như tức thời.
    probeAudio.addEventListener("loadedmetadata", () => {
      entry.duration = probeAudio.duration || 0;
      onAudioChanged(true);
      loadWaveform(entry);
    });
    probeAudio.src = entry.url;
    renderAudioList();
    $("dz-audio").classList.add("has-file");
    updateStats();
    refreshExportButton();
  }

  // B4: độ dài sau trim của một file (không trim → cả file).
  function audioLen(a) {
    return a.trim ? a.trim.end - a.trim.start : (a.duration || 0);
  }
  function updateAudioTotals() {
    renderCreditRows();
    // Tổng dùng độ dài SAU trim → cảnh báo giới hạn / chia phần / lặp đều tính theo số này.
    state.audioDuration = state.audioFiles.reduce((s, a) => s + audioLen(a), 0);
  }

  // Đổi audio (thêm/bỏ/trim) → làm mới mọi thứ phụ thuộc độ dài audio. `structural`
  // = danh sách thẻ cần dựng lại; kéo tay trim thì chỉ vẽ lại tại chỗ (không mất focus).
  /** = danh sách thẻ cần dựng lại; kéo tay trim thì chỉ vẽ lại tại chỗ (không mất focus). */
  export function onAudioChanged(structural) {
    updateAudioTotals();
    if (structural) renderAudioList();
    else state.audioFiles.forEach(paintTrimBox);
    updateLoopNote();
    updateDurationWarnings();
    updateStats();
    refreshExportButton();
  }

  function removeAudio(index) {
    const [a] = state.audioFiles.splice(index, 1);
    if (a) {
      if (trimPreview && trimPreview.entry === a) stopTrimPreview();
      URL.revokeObjectURL(a.url);
      // ux.js giữ File theo tên cho mini player → báo xoá để không chặn GC.
      window.dispatchEvent(new CustomEvent("rvm:audio-removed", { detail: { name: a.file.name } }));
    }
    onAudioChanged(true);
  }

  let audioDragIndex = null;

  function renderAudioList() {
    const list = $("audio-list");
    list.innerHTML = "";
    state.audioFiles.forEach((a, i) => {
      const card = document.createElement("div");
      card.className = "audio-card";
      card.draggable = true;
      card.dataset.index = i;

      const idx = document.createElement("div");
      idx.className = "c-idx";
      idx.textContent = i + 1;
      card.appendChild(idx);

      const info = document.createElement("div");
      const name = document.createElement("div");
      name.className = "c-name";
      name.textContent = a.file.name;
      name.title = a.file.name;
      const meta = document.createElement("div");
      meta.className = "c-meta";
      meta.innerHTML = `<span>${formatBytes(a.file.size)}</span> · <span class="c-dur">${formatDuration(a.duration)}</span>`;
      info.appendChild(name);
      info.appendChild(meta);
      card.appendChild(info);

      const remove = document.createElement("button");
      remove.className = "icon-btn";
      remove.type = "button";
      remove.textContent = "×";
      remove.title = "Bỏ audio";
      remove.addEventListener("click", (e) => {
        e.stopPropagation();
        removeAudio(i);
      });
      card.appendChild(remove);
      card.appendChild(buildTrimBox(a));

      card.addEventListener("dragstart", (e) => {
        // B4: đang bấm trong hộp trim thì không kéo thẻ (tay kéo đã chiếm pointer).
        if (!card.draggable) { e.preventDefault(); return; }
        audioDragIndex = i;
        card.classList.add("dragging");
        e.dataTransfer.effectAllowed = "move";
        try { e.dataTransfer.setData("text/plain", String(i)); } catch { /* IE */ }
      });
      card.addEventListener("dragend", () => {
        card.classList.remove("dragging");
        audioDragIndex = null;
      });
      card.addEventListener("dragover", (e) => {
        e.preventDefault();
        if (audioDragIndex !== null && audioDragIndex !== i) card.classList.add("drag-over");
      });
      card.addEventListener("dragleave", () => card.classList.remove("drag-over"));
      card.addEventListener("drop", (e) => {
        e.preventDefault();
        card.classList.remove("drag-over");
        if (audioDragIndex === null || audioDragIndex === i) return;
        const [moved] = state.audioFiles.splice(audioDragIndex, 1);
        state.audioFiles.splice(i, 0, moved);
        audioDragIndex = null;
        renderAudioList();
        updateStats();
      });

      list.appendChild(card);
    });
    $("dz-audio").classList.toggle("has-file", state.audioFiles.length > 0);
    // B4: vẽ trim sau khi layout có kích thước thật (canvas cần clientWidth).
    requestAnimationFrame(() => state.audioFiles.forEach(paintTrimBox));
  }

  // ======================================================= clips
  export function addClip(file) {
    hideError();
    if (file.type && !file.type.startsWith("video/")) {
      showError(`File "${file.name}" không phải định dạng video.`);
      return;
    }
    const url = URL.createObjectURL(file);
    const clip = { file, url, duration: 0, videoWidth: 0, videoHeight: 0, thumbURL: null };
    state.clips.push(clip);

    const probeVideo = document.createElement("video");
    probeVideo.preload = "metadata";
    probeVideo.muted = true;
    probeVideo.src = url;
    probeVideo.addEventListener("loadedmetadata", () => {
      clip.duration = probeVideo.duration || 0;
      clip.videoWidth = probeVideo.videoWidth || 0;
      clip.videoHeight = probeVideo.videoHeight || 0;
      updateLoopNote();
      renderClips();
      updatePreviewFrame();
      updateStats();
    });
    probeVideo.addEventListener("loadeddata", () => {
      try { probeVideo.currentTime = 0.1; } catch { /* bỏ qua */ }
    });
    probeVideo.addEventListener("seeked", () => {
      try {
        const canvas = document.createElement("canvas");
        const scale = 160 / (probeVideo.videoWidth || 160);
        canvas.width = 160;
        canvas.height = Math.max(1, Math.round((probeVideo.videoHeight || 90) * scale));
        canvas.getContext("2d").drawImage(probeVideo, 0, 0, canvas.width, canvas.height);
        clip.thumbURL = canvas.toDataURL("image/jpeg", 0.6);
        renderClips();
      } catch { /* CORS/metadata chưa sẵn sàng */ }
    }, { once: true });

    renderClips();
    refreshExportButton();
    updateStats();
  }

  function removeClip(index) {
    const clip = state.clips[index];
    if (clip) {
      URL.revokeObjectURL(clip.url);
      state.clips.splice(index, 1);
    }
    renderClips();
    updateLoopNote();
    updatePreviewFrame();
    updateStats();
    refreshExportButton();
  }

  let dragIndex = null;

  function renderClips() {
    const list = $("clips-list");
    list.innerHTML = "";

    state.clips.forEach((clip, i) => {
      const card = document.createElement("div");
      card.className = "clip-card";
      card.draggable = true;
      card.dataset.index = i;

      const img = document.createElement("img");
      img.className = "thumb";
      img.alt = "";
      img.src = clip.thumbURL || "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='160' height='90'%3E%3Crect width='160' height='90' fill='%23171a21'/%3E%3C/svg%3E";
      card.appendChild(img);

      const mid = document.createElement("div");
      mid.style.display = "flex";
      mid.style.gap = "8px";
      mid.style.alignItems = "center";
      const badge = document.createElement("div");
      badge.className = "c-idx";
      badge.textContent = i + 1;
      mid.appendChild(badge);
      const info = document.createElement("div");
      const name = document.createElement("div");
      name.className = "c-name";
      name.textContent = clip.file.name;
      name.title = clip.file.name;
      const meta = document.createElement("div");
      meta.className = "c-meta";
      meta.innerHTML = `<span>${formatBytes(clip.file.size)}</span><span> · ${formatDuration(clip.duration)}</span>${clip.videoWidth ? `<span> · ${clip.videoWidth}×${clip.videoHeight}</span>` : ""}`;
      info.appendChild(name);
      info.appendChild(meta);
      mid.appendChild(info);
      card.appendChild(mid);

      const remove = document.createElement("button");
      remove.className = "icon-btn";
      remove.type = "button";
      remove.textContent = "×";
      remove.title = "Bỏ clip";
      remove.addEventListener("click", (e) => {
        e.stopPropagation();
        removeClip(i);
      });
      card.appendChild(remove);

      card.addEventListener("dragstart", (e) => {
        dragIndex = i;
        card.classList.add("dragging");
        e.dataTransfer.effectAllowed = "move";
        try { e.dataTransfer.setData("text/plain", String(i)); } catch { /* IE */ }
      });
      card.addEventListener("dragend", () => {
        card.classList.remove("dragging");
        dragIndex = null;
      });
      card.addEventListener("dragover", (e) => {
        e.preventDefault();
        if (dragIndex !== null && dragIndex !== i) card.classList.add("drag-over");
      });
      card.addEventListener("dragleave", () => card.classList.remove("drag-over"));
      card.addEventListener("drop", (e) => {
        e.preventDefault();
        card.classList.remove("drag-over");
        if (dragIndex === null || dragIndex === i) return;
        const [moved] = state.clips.splice(dragIndex, 1);
        state.clips.splice(i, 0, moved);
        dragIndex = null;
        renderClips();
        updatePreviewFrame();
        updateStats();
      });

      list.appendChild(card);
    });
  }

  // Độ dài ước lượng của chuỗi video đã ghép C (sau xfade giữa clip nếu có) — khớp cách
  // server tính: tổng clip − xfade × (số clip − 1).
  function chainDurationEstimate() {
    const total = state.clips.reduce((s, c) => s + (c.duration || 0), 0);
    const x = state.clips.length >= 2 ? Number($("opt-xfade").value) : 0;
    return Math.max(0, total - x * (state.clips.length - 1));
  }
  // Gương của ffmpeg::loop_crossfade_sec: f = min(f_yêu_cầu, (D − 0.5) / 2); tắt khi D < 1s.
  function loopCrossfadeEstimate(d, requested) {
    if (!(requested > 0) || !(d >= 1)) return 0;
    return Math.min(requested, (d - 0.5) / 2);
  }

  import { pokeAuto } from "./ui.js";

  export function updateLoopNote() {
    pokeAuto("clips");
    const note = $("loop-note");
    const total = state.clips.reduce((s, c) => s + (c.duration || 0), 0);
    if (!state.clips.length || !state.audioFiles.length || !total || !state.audioDuration) {
      note.hidden = true;
      return;
    }
    note.hidden = false;
    const parts = [];
    parts.push(`${state.clips.length} clip · tổng ${formatDuration(total)}`);
    const trimmed = state.audioFiles.some((a) => a.trim);
    const audioLabel = `${formatDuration(state.audioDuration)}${state.audioFiles.length > 1 ? ` · ${state.audioFiles.length} file` : ""}${trimmed ? " · sau trim" : ""}`;
    const chain = chainDurationEstimate();
    if (chain < state.audioDuration) {
      if (chain <= 0) {
        parts.push(`⚠ chuỗi video quá ngắn sau chuyển cảnh (${(state.clips.reduce((s2, c) => s2 + (c.duration || 0), 0)).toFixed(2)}s − xfade × ${state.clips.length - 1}) — hãy giảm thời gian chuyển cảnh hoặc dùng clip dài hơn`);
      } else {
      const times = state.audioDuration / chain;
      const rounded = times >= 10 ? Math.round(times) : Math.round(times * 10) / 10;
      parts.push(`chuỗi sẽ lặp ~${rounded} lần cho hết audio (${audioLabel})`);
      // B4: trạng thái crossfade điểm nối theo độ dài chuỗi (giao diện báo trước, server quyết).
      const req = Number($("opt-loop-crossfade").value);
      if (req <= 0) parts.push("crossfade điểm nối: Tắt (cắt cứng)");
      else if (chain < 1) parts.push(`⚠ crossfade điểm nối bị TẮT — chuỗi video chỉ dài ${chain.toFixed(2)}s (cần ≥ 1s)`);
      else {
        const f = loopCrossfadeEstimate(chain, req);
        if (f + 1e-9 < req) parts.push(`⚠ crossfade điểm nối giảm còn ${f.toFixed(2)}s (yêu cầu ${req}s) vì chuỗi video chỉ dài ${chain.toFixed(1)}s (cần ≥ 2f + 0.5s)`);
        else parts.push(`crossfade điểm nối ${f.toFixed(1)}s`);
      }
      }
    } else {
      parts.push(`chuỗi dài hơn audio — cắt tại ${formatDuration(state.audioDuration)}${trimmed ? " (sau trim)" : ""}`);
    }
    if (state.clips.length >= 2 && Number($("opt-xfade").value) > 0) {
      parts.push(`chuyển cảnh ${$("opt-xfade").value}s giữa các clip`);
    }
    note.textContent = parts.join(" — ");
  }

  // Bật Nâng cao → vẽ lại dạng sóng cho các file đã bị hoãn ở Cơ bản.
  window.addEventListener("rvm:mode", (e) => {
    if (!e.detail || e.detail.mode !== "advanced") return;
    for (const a of state.audioFiles) {
      if (a.waveState === "deferred") {
        a.waveState = null;
        loadWaveform(a);
      }
    }
  });
