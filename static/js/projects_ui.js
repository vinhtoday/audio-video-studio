// projects_ui.js — Lưu/mở dự án (0.8): lưu toàn bộ tuỳ chọn + file đang chọn,
// mở lại điền đủ ô điều khiển và nạp file từ media/ của dự án (không tải lại).

import { $, formatBytes, hideError, showError, toast } from "./ui.js";
import { state } from "./state.js";
import { buildJobForm } from "./preview.js";
import { applyOptionsToControls } from "./templates.js";
import { refreshOptionUI, setBgmFile } from "./mix.js";
import { addAudioFile, addClip, clearAllSources, onAudioChanged } from "./clips.js";
import { setLogoFile } from "./post.js";
import { setSubFile } from "./overlay.js";
import { updateDurationWarnings } from "./split.js";
// K5: ảnh thẻ (dùng chung + riêng từng phần) nạp lại khi mở dự án.
import { clearImages as clearPartImages, setPartImageFile, setSharedImageFile } from "./part_title.js";
import { trackBatch } from "./batch.js";

  // ======================================================= tiện ích
  function fmtDate(iso) {
    if (!iso) return "";
    const d = new Date(iso);
    return Number.isNaN(d.getTime()) ? "" : d.toLocaleString("vi-VN", { dateStyle: "short", timeStyle: "short" });
  }

  async function fetchProjectFile(url, name) {
    const res = await fetch(url);
    if (!res.ok) throw new Error(`HTTP ${res.status} khi tải ${name}`);
    const blob = await res.blob();
    return new File([blob], name, { type: blob.type || "application/octet-stream" });
  }

  // ======================================================= lưu dự án
  /** Lưu toàn bộ tuỳ chọn + file đang chọn thành một dự án trên server. */
  export async function saveProject() {
    const name = (window.prompt("Tên dự án (lưu cả video, audio, phụ đề, logo, font và mọi tuỳ chọn):") || "").trim();
    if (!name) return;
    const form = buildJobForm();
    form.append("name", name);
    const btn = $("btn-project-save");
    btn.disabled = true;
    try {
      const res = await fetch("/api/projects", { method: "POST", body: form });
      const d = await res.json();
      if (!res.ok) throw new Error(d.error || `HTTP ${res.status}`);
      hideError();
      toast(`Đã lưu dự án "${d.name}".`, "ok");
      await loadProjectList();
    } catch (e) {
      // 409 (đủ số dự án) / 507 (vượt dung lượng) → thông điệp server đã rõ.
      showError(`Không lưu được dự án: ${e.message}`);
    } finally {
      btn.disabled = false;
    }
  }

  // ======================================================= danh sách dự án
  async function loadProjectList() {
    const list = $("project-list");
    try {
      const res = await fetch("/api/projects");
      const d = await res.json();
      if (!res.ok) throw new Error(d.error || `HTTP ${res.status}`);
      const items = Array.isArray(d.projects) ? d.projects : [];
      const usage = $("project-usage");
      if (usage) {
        usage.textContent = `Đã dùng ${items.length}/${d.max_projects ?? "?"} dự án · ${formatBytes(d.used_bytes || 0)}/${d.max_gb ?? "?"} GB`;
      }
      list.innerHTML = "";
      if (!items.length) {
        const empty = document.createElement("div");
        empty.className = "project-empty";
        empty.textContent = "Chưa có dự án nào — bấm “Lưu dự án” để giữ lại lần xuất này.";
        list.appendChild(empty);
        return;
      }
      const all = $("project-select-all");
      if (all) {
        all.checked = false;
        all.disabled = false;
      }
      for (const p of items) {
        const row = document.createElement("div");
        row.className = "project-row";
        row.dataset.slug = p.slug;

        // K5: ô chọn để xuất hàng loạt (Batch Dashboard).
        const pick = document.createElement("input");
        pick.type = "checkbox";
        pick.className = "p-sel";
        pick.dataset.slug = p.slug;
        pick.title = `Chọn "${p.name || p.slug}" để xuất hàng loạt`;
        pick.setAttribute("aria-label", `Chọn dự án ${p.name || p.slug}`);
        pick.addEventListener("change", syncBatchButton);
        row.appendChild(pick);

        const name = document.createElement("div");
        name.className = "p-name";
        name.textContent = p.name || p.slug;
        const meta = document.createElement("div");
        meta.className = "p-meta";
        const bits = [fmtDate(p.updated_at), formatBytes(p.bytes || 0)];
        bits.push(`${p.videos || 0} video · ${p.audios || 0} audio`);
        if (p.bgm) bits.push("nhạc nền");
        if (p.subtitle) bits.push("phụ đề");
        if (p.logo) bits.push("logo");
        if (p.font) bits.push("font");
        meta.textContent = bits.filter(Boolean).join(" · ");
        row.appendChild(name);
        row.appendChild(meta);

        const actions = document.createElement("div");
        actions.className = "p-actions";
        const mk = (label, title, fn) => {
          const b = document.createElement("button");
          b.type = "button";
          b.className = "btn btn-ghost";
          b.textContent = label;
          b.title = title;
          b.addEventListener("click", fn);
          actions.appendChild(b);
        };
        mk("Mở", `Mở dự án "${p.name}"`, () => openProject(p.slug));
        mk("Đổi tên", "Đổi tên dự án", () => renameProject(p.slug, p.name || p.slug));
        mk("Xoá", "Xoá dự án", () => deleteProject(p.slug, p.name || p.slug));
        row.appendChild(actions);
        list.appendChild(row);
      }
      syncBatchButton();
    } catch (e) {
      list.innerHTML = "";
      const err = document.createElement("div");
      err.className = "project-empty";
      err.textContent = `Không tải được danh sách dự án: ${e.message}`;
      list.appendChild(err);
    }
  }

  // ======================================================= mở dự án
  async function waitForAudioDuration(ms = 6000) {
    const t0 = Date.now();
    while (!state.audioDuration && Date.now() - t0 < ms) {
      await new Promise((r) => setTimeout(r, 100));
    }
    return state.audioDuration;
  }

  /** Mở một dự án: điền lại mọi tuỳ chọn + nạp file từ media/ của dự án. */
  export async function openProject(slug) {
    const enc = encodeURIComponent(slug);
    try {
      const res = await fetch(`/api/projects/${enc}`);
      const d = await res.json();
      if (!res.ok) throw new Error(d.error || `HTTP ${res.status}`);

      hideError();
      // Xoá nguồn cũ (kể cả trim/điểm cắt tay) rồi điền lại từ dự án.
      clearAllSources();
      state.manualCuts = {};
      setBgmFile(null);
      setSubFile(null);
      setLogoFile(null);
      clearPartImages();
      state.fontUploads.clear();
      state.fontPick = null;
      const fontBadge = $("txt-font-badge");
      if (fontBadge) fontBadge.hidden = true;
      $("opt-name").value = "";

      // 1) Tuỳ chọn (đúng JobOptions của job) → mọi ô điều khiển.
      applyOptionsToControls(d.options || {});
      refreshOptionUI();

      // 2) File trong media/ của dự án — tải về rồi nạp như file người dùng chọn.
      const files = Array.isArray(d.files) ? d.files : [];
      const byRole = (role) => files.filter((f) => f.role === role);
      for (const f of byRole("videos")) {
        addClip(await fetchProjectFile(f.url, f.label || f.media || "video.mp4"));
      }
      for (const f of byRole("audios")) {
        addAudioFile(await fetchProjectFile(f.url, f.label || f.media || "audio.mp3"));
      }
      const bgm = byRole("bgm")[0];
      if (bgm) setBgmFile(await fetchProjectFile(bgm.url, bgm.label || bgm.media || "bgm.mp3"));
      const sub = byRole("subtitle")[0];
      if (sub) setSubFile(await fetchProjectFile(sub.url, sub.label || sub.media || "subtitle.srt"), "từ dự án");
      const logo = byRole("logo")[0];
      if (logo) setLogoFile(await fetchProjectFile(logo.url, logo.label || logo.media || "logo.png"), `${logo.label || "logo"} (từ dự án)`);
      const font = byRole("font")[0];
      if (font) {
        const file = await fetchProjectFile(font.url, font.label || font.media || "font.ttf");
        state.fontUploads.set(file.name, file);
        state.fontPick = file.name;
        const badge = $("txt-font-badge");
        if (badge) {
          badge.hidden = false;
          badge.textContent = `✓ ${file.name} (${formatBytes(file.size)}) — từ dự án`;
        }
      }

      // K5: ảnh thẻ tiêu đề — dùng chung + riêng từng phần (trước đây chỉ có
      // trong `inputs`, không nằm trong `files` nên mở lại dự án mất ảnh).
      const sharedCard = byRole("part_title_image")[0];
      if (sharedCard) setSharedImageFile(await fetchProjectFile(sharedCard.url, sharedCard.label || sharedCard.media || "part_title_image.png"));
      for (const f of byRole("part_images")) {
        setPartImageFile(f.index, await fetchProjectFile(f.url, f.label || f.media || `part_image_${f.index}.png`));
      }

      // 3) Trim theo file (audio_trim) — đặt trước khi vẽ lại danh sách.
      const trims = Array.isArray(d.options?.audio_trim) ? d.options.audio_trim : [];
      for (const t of trims) {
        const a = state.audioFiles[t.index];
        if (a && Number.isFinite(t.start) && Number.isFinite(t.end)) a.trim = { start: t.start, end: t.end };
      }
      if (trims.length) onAudioChanged(true);

      // 4) Điểm cắt tay (split.cuts) cần độ dài audio đã biết.
      await waitForAudioDuration();
      const cuts = d.options?.split && typeof d.options.split.cuts === "object" ? d.options.split.cuts : {};
      for (const [pid, list] of Object.entries(cuts)) {
        if (Array.isArray(list) && list.length && state.audioDuration > 0) {
          state.manualCuts[pid] = { duration: state.audioDuration, cuts: list.slice() };
        }
      }
      updateDurationWarnings();
      refreshOptionUI();
      toast(`Đã mở dự án "${d.name}" — ${files.length} file, tuỳ chọn đã điền lại.`, "ok", 5000);
    } catch (e) {
      showError(`Không mở được dự án: ${e.message}`);
    }
  }

  // ======================================================= đổi tên / xoá
  async function renameProject(slug, oldName) {
    const name = (window.prompt("Tên dự án mới:", oldName) || "").trim();
    if (!name || name === oldName) return;
    const form = new FormData();
    form.append("name", name);
    try {
      const res = await fetch(`/api/projects/${encodeURIComponent(slug)}`, { method: "PUT", body: form });
      const d = await res.json();
      if (!res.ok) throw new Error(d.error || `HTTP ${res.status}`);
      toast(`Đã đổi tên thành "${d.name}".`, "ok");
      await loadProjectList();
    } catch (e) {
      showError(`Không đổi được tên dự án: ${e.message}`);
    }
  }

  async function deleteProject(slug, name) {
    if (!window.confirm(`Xoá dự án "${name}"?\nToàn bộ file media của dự án sẽ bị xoá (không ảnh hưởng kho video).`)) return;
    try {
      const res = await fetch(`/api/projects/${encodeURIComponent(slug)}`, { method: "DELETE" });
      const d = await res.json().catch(() => ({}));
      if (!res.ok) throw new Error(d.error || `HTTP ${res.status}`);
      toast(`Đã xoá dự án "${name}".`, "ok");
      await loadProjectList();
    } catch (e) {
      showError(`Không xoá được dự án: ${e.message}`);
    }
  }

  // ======================================================= K5: xuất hàng loạt
  /** Các dự án đang được chọn (theo thứ tự trong danh sách). */
  function pickedSlugs() {
    return [...document.querySelectorAll("#project-list .p-sel:checked")].map((el) => el.dataset.slug);
  }

  function syncBatchButton() {
    const n = pickedSlugs().length;
    const btn = $("btn-project-batch");
    if (btn) {
      btn.disabled = n === 0;
      btn.textContent = n ? `▶ Xuất hàng loạt (${n})` : "▶ Xuất hàng loạt";
      btn.title = n ? `Xếp ${n} dự án vào hàng đợi và theo dõi tiến độ ở thẻ “Lô dự án”` : "Chọn ít nhất một dự án trong danh sách";
    }
    const all = $("project-select-all");
    const boxes = document.querySelectorAll("#project-list .p-sel");
    if (all && boxes.length) {
      all.checked = n === boxes.length;
      all.indeterminate = n > 0 && n < boxes.length;
    }
  }

  async function exportBatch() {
    const slugs = pickedSlugs();
    if (!slugs.length) return;
    const btn = $("btn-project-batch");
    btn.disabled = true;
    try {
      const res = await fetch("/api/batches", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ slugs }),
      });
      const d = await res.json();
      if (!res.ok) {
        const e = d && d.error;
        throw new Error(e ? (typeof e === "object" ? e.message : String(e)) : `HTTP ${res.status}`);
      }
      const failed = (d.projects || []).filter((p) => p.status === "error");
      toast(`Đã xếp ${slugs.length} dự án vào hàng đợi${failed.length ? ` (${failed.length} dự án lỗi)` : ""}.`, failed.length ? "info" : "ok", 5000);
      for (const el of document.querySelectorAll("#project-list .p-sel:checked")) el.checked = false;
      syncBatchButton();
      trackBatch(d.id);
      loadProjectList();
    } catch (e) {
      showError(`Không xếp được lô: ${e.message}`);
    } finally {
      syncBatchButton();
      btn.disabled = pickedSlugs().length === 0;
    }
  }

  $("btn-project-batch").addEventListener("click", exportBatch);
  $("project-select-all").addEventListener("change", (e) => {
    const on = !!e.target.checked;
    for (const el of document.querySelectorAll("#project-list .p-sel")) el.checked = on;
    syncBatchButton();
  });
  // Lô: bấm tên dự án trong thẻ Lô → mở dự án đó (đi qua sự kiện để batch.js
  // không phải import module này).
  document.addEventListener("rvm:open-project", (e) => {
    const slug = e.detail?.slug;
    if (slug && !e.detail?.live) openProject(slug);
  });

  // ======================================================= gắn nút
  $("btn-project-save").addEventListener("click", saveProject);
  $("btn-project-refresh").addEventListener("click", loadProjectList);
  $("btn-project-open").addEventListener("click", () => {
    const panel = $("project-panel");
    const show = panel.hidden;
    panel.hidden = !show;
    $("btn-project-open").setAttribute("aria-expanded", String(show));
    if (show) loadProjectList();
  });
