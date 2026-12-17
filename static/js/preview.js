// preview.js — Khung xem trước theo preset + xem thử 10 giây (C3) + lựa chọn preset bản xem thử.

import { syncSegAria, $, autoPlanNow, closeVideoModal, formatDuration, hideError, showError, toast } from "./ui.js";
import { state } from "./state.js";
import { customPresetError, scheduleNamePreview, selectedTargets } from "./presets.js";
import { refreshExportButton } from "./export.js";
import { startPolling } from "./progress.js";
import { pollQueue } from "./queue.js";
import { collectOverlayOptions, updateOverlayPreview } from "./fonts.js";
// M2: biên từng phần (điểm tay → kế hoạch server → ước lượng) cho ô chọn phần xem thử.
import { partBoundaries } from "./split.js";
import { imageFiles as ptImageFiles } from "./part_title.js";
  // ======================================================= preview frame
  $("fit-row").addEventListener("click", (e) => {
    const btn = e.target.closest("[data-fit]");
    if (!btn) return;
    $("fit-row").querySelectorAll(".seg-btn").forEach((b) => b.classList.toggle("selected", b === btn));
    syncSegAria($("fit-row"));
    state.fitMode = btn.dataset.fit;
    updatePreviewFrame();
  });

  $("opt-safezone").addEventListener("change", updatePreviewFrame);
  $("opt-autoplay").addEventListener("change", (e) => {
    if (e.target.checked) $("preview-video").play().catch(() => {});
    else $("preview-video").pause();
  });
  // M1: đồng bộ lớp nền blur với lớp chính — cùng chạy/cùng dừng/cùng seek.
  {
    const v = $("preview-video");
    const bg = $("preview-video-bg");
    v.addEventListener("play", () => bg.play().catch(() => {}));
    v.addEventListener("pause", () => bg.pause());
    v.addEventListener("seeked", () => { bg.currentTime = v.currentTime; });
    // Lặp lại từ đầu để nền không đứng hình khi chính đứng.
    v.addEventListener("ended", () => { bg.currentTime = 0; });
  }
  // A2: gõ tên / bật bỏ dấu → cập nhật xem trước tên file.
  $("opt-name").addEventListener("input", scheduleNamePreview);
  $("opt-name-strip").addEventListener("change", scheduleNamePreview);

  function currentSafeZone() {
    const t = selectedTargets().find((x) => x.preset && x.preset.width);
    return t?.preset?.safe_zone || null;
  }
  function currentFrameSize() {
    const t = selectedTargets().find((x) => x.preset && x.preset.width);
    return t ? { w: t.preset.width, h: t.preset.height } : null;
  }

  export function updatePreviewFrame() {
    updatePreviewFrameInner();
    updateOverlayPreview();
  }

  function updatePreviewFrameInner() {
    const wrap = $("frame-wrap");
    const video = $("preview-video");
    const videoBg = $("preview-video-bg");
    // M1 WYSIWYG: chế độ khung quyết định object-fit của preview (CSS theo
    // data-fit), đổi chế độ/preset đều gọi lại hàm này nên tự cập nhật.
    wrap.dataset.fit = state.fitMode;
    const first = state.clips[0];
    $("frame-empty").classList.toggle("hide", !!first);
    if (first) {
      if (video.src !== first.url) video.src = first.url;
      // Lớp nền blur: cùng nguồn, đồng bộ thời gian khi seek.
      if (videoBg.src !== first.url) videoBg.src = first.url;
      if ($("opt-autoplay").checked) video.play().catch(() => {});
    } else {
      video.removeAttribute("src");
      videoBg.removeAttribute("src");
    }
    const frame = currentFrameSize();
    const vw = first?.videoWidth || 1080;
    const vh = first?.videoHeight || 1920;
    const fw = frame?.w || vw;
    const fh = frame?.h || vh;
    wrap.style.setProperty("--frame-ar", `${fw} / ${fh}`);
    $("frame-size-label").textContent = frame ? `${fw}×${fh}` : `${vw}×${vh} (gốc)`;

    // Safe-zone overlay.
    const rect = $("safezone-rect");
    const safe = currentSafeZone();
    if ($("opt-safezone").checked && safe && frame) {
      const scale = Math.min(wrap.clientWidth / fw, wrap.clientHeight / fh);
      const dw = vw * scale, dh = vh * scale;
      const ox = (wrap.clientWidth - dw) / 2, oy = (wrap.clientHeight - dh) / 2;
      rect.style.display = "block";
      rect.style.left = `${ox + safe.left * scale}px`;
      rect.style.top = `${oy + safe.top * scale}px`;
      rect.style.width = `${dw - (safe.left + safe.right) * scale}px`;
      rect.style.height = `${dh - (safe.top + safe.bottom) * scale}px`;
      $("safezone-note").textContent = "Vùng vàng: safe-zone — nội dung quan trọng nên nằm trong này.";
    } else {
      rect.style.display = "none";
      $("safezone-note").textContent = first
        ? ($("opt-safezone").checked && safe ? "" : "Chọn video + preset có safe-zone để hiện vùng an toàn.")
        : "Chọn video để xem trước";
    }
    updateOverlayPreview();
  }
  window.addEventListener("resize", () => { updatePreviewFrameInner(); });

  // ======================================================= C3: xem thử 10 giây
  // Form multipart dùng chung cho "Xuất video" và "Xem thử 10 giây".
  /** Form multipart dùng chung cho "Xuất video" và "Xem thử 10 giây". */
  export function buildJobForm() {
    const form = new FormData();
    for (const clip of state.clips) form.append("videos", clip.file, clip.file.name);
    for (const a of state.audioFiles) form.append("audio", a.file, a.file.name);
    if (state.bgmFile) form.append("bgm", state.bgmFile, state.bgmFile.name); // C2: nhạc nền (1 file)
    const ov = collectOverlayOptions();
    if (ov.subtitle.enabled && state.subSource === "file" && state.subFile) {
      form.append("subtitle", state.subFile, state.subFile.name);
    }
    if (ov.watermark.enabled && ov.watermark.kind === "logo" && state.logoFile) {
      form.append("logo", state.logoFile, state.logoFile.name);
    }
    for (const [name, file] of state.fontUploads) {
      form.append("font", file, name);
    }
    // M3: ảnh nền thẻ tiêu đề (dùng chung + riêng từng phần).
    for (const [name, fname, file] of ptImageFiles()) form.append(name, file, fname);
    // Options gửi server luôn lấy từ autoPlan() — CÙNG hàm dựng thẻ "Tóm tắt
    // tự động" (auto_rules.js) nên request thật luôn khớp điều tóm tắt ghi.
    form.append("options", JSON.stringify(autoPlanNow().options));
    return form;
  }

  function previewPresetChoices() {
    return [...state.selectedPresets].filter((id) => id !== "audio_only");
  }
  /** Có đủ điều kiện xuất bản xem thử 10 giây? */
  export function canPreview() {
    return !state.busy
      && state.clips.length > 0
      && state.audioFiles.length > 0
      && previewPresetChoices().length > 0
      && state.audioDuration > 0;
  }
  // Đổ select preset xem thử; chỉ dựng lại khi danh sách đổi (giữ lựa chọn của người dùng).
  /** Đổ select preset xem thử; chỉ dựng lại khi danh sách đổi (giữ lựa chọn của người dùng). */
  export function syncPreviewPresetOptions() {
    const sel = $("opt-preview-preset");
    if (!sel) return;
    const ids = previewPresetChoices();
    const sig = `${ids.join("|")}#${state.presets.length}`;
    if (sel.dataset.sig === sig) return;
    const prev = sel.value;
    sel.innerHTML = "";
    for (const id of ids) {
      const p = state.presets.find((x) => x.id === id);
      const o = document.createElement("option");
      o.value = id;
      o.textContent = p ? (p.name || p.label || id) : id;
      sel.appendChild(o);
    }
    sel.dataset.sig = sig;
    if (ids.includes(prev)) sel.value = prev; // không có → mặc định preset đầu tiên
  }

  // M2: "Xem thử từ phần N" — đổ danh sách phần theo kế hoạch chia đang có
  // của preset đang chọn (≥ 2 phần mới hiện). Chọn phần → ô giây bị khoá vì
  // server tự đặt cửa sổ vào ĐẦU phần đó theo đúng kế hoạch của bản xuất.
  export function syncPreviewPartOptions() {
    const sel = $("opt-preview-part");
    if (!sel) return;
    const id = $("opt-preview-preset")?.value || "";
    const bounds = id ? partBoundaries(id) : [];
    const sig = `${id}#${bounds.length}#${bounds.map((b) => b.start.toFixed(2)).join(",")}`;
    if (sel.dataset.sig === sig) {
      sel.hidden = bounds.length < 2; // cùng kế hoạch → chỉ cập nhật hiện/ẩn
      return;
    }
    const prev = sel.value;
    sel.innerHTML = "";
    const head = document.createElement("option");
    head.value = "";
    head.textContent = "Từ giây…";
    sel.appendChild(head);
    bounds.forEach((b, i) => {
      const o = document.createElement("option");
      o.value = String(i + 1);
      o.textContent = `Phần ${i + 1} (từ ${formatDuration(b.start)})`;
      sel.appendChild(o);
    });
    sel.dataset.sig = sig;
    sel.hidden = bounds.length < 2;
    sel.value = bounds.length >= 2 && bounds.some((_, i) => String(i + 1) === prev) ? prev : "";
    syncPreviewStartLock();
  }

  // Chọn phần → khoá ô "bắt đầu từ giây" (mốc do phần quyết định).
  function syncPreviewStartLock() {
    const start = $("opt-preview-start");
    const part = $("opt-preview-part");
    if (!start || !part) return;
    const usePart = part.value !== "" && !part.hidden;
    start.disabled = usePart;
    start.title = usePart ? "Đang xem thử theo phần — xoá chọn phần để tự nhập giây" : "";
  }

  document.addEventListener("rvm:split-plan", () => syncPreviewPartOptions());
  document.addEventListener("change", (e) => {
    if (e.target && e.target.id === "opt-preview-preset") syncPreviewPartOptions();
    if (e.target && e.target.id === "opt-preview-part") syncPreviewStartLock();
  });

  // Xoá job bản xem thử (file tạm) — gọi khi đóng hộp xem, huỷ hoặc lỗi.
  /** Xoá job bản xem thử (file tạm) — gọi khi đóng hộp xem, huỷ hoặc lỗi. */
  export function discardPreviewJob() {
    if (!state.jobIsPreview) return;
    state.jobIsPreview = false;
    const id = state.jobId;
    state.jobId = null;
    state.jobIds = [];
    if (id) fetch(`/api/jobs/${id}`, { method: "DELETE" }).then(() => pollQueue(), () => {});
  }

  $("btn-preview").addEventListener("click", async () => {
    if (!canPreview()) return;
    hideError();
    if (customPresetError("custom") && $("opt-preview-preset").value === "custom") {
      showError(customPresetError("custom"));
      return;
    }
    const startRaw = $("opt-preview-start").value.trim();
    const startSec = startRaw === "" ? 0 : Number(startRaw);
    if (!Number.isFinite(startSec) || startSec < 0) {
      showError("Giây bắt đầu xem thử phải là một số ≥ 0 (0 = từ đầu audio).");
      return;
    }

    state.busy = true;
    closeVideoModal(); // hộp xem cũ (nếu là bản xem thử) → xoá file tạm của nó
    state.jobIsPreview = true;
    refreshExportButton();
    toast("Đang render bản xem thử 10 giây…", "info");

    try {
      const form = buildJobForm();
      form.append("start_sec", String(startSec));
      form.append("preset", $("opt-preview-preset").value);
      // M2: chọn phần → server đặt cửa sổ vào đầu phần đó (đúng pha nền + nhạc).
      const partN = parseInt($("opt-preview-part")?.value, 10);
      if (Number.isFinite(partN) && partN >= 1) {
        const o = JSON.parse(form.get("options"));
        o.preview = { part: partN };
        form.set("options", JSON.stringify(o));
      }

      const res = await fetch("/api/preview", { method: "POST", body: form });
      const data = await res.json();
      if (!res.ok) throw new Error(data.error || `Lỗi HTTP ${res.status}`);
      state.jobId = data.job_id;
      // C4: chế độ ghép có thể tạo nhiều job anh em — theo dõi hết tất cả.
      state.jobIds = data.job_ids && data.job_ids.length ? data.job_ids : [data.job_id];
      startPolling();
    } catch (err) {
      state.busy = false;
      state.jobIsPreview = false;
      refreshExportButton();
      showError(`Không tạo được bản xem thử: ${err.message}`);
    }
  });

