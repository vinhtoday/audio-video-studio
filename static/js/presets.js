// presets.js — Danh sách preset khung xuất, chọn/bỏ chọn, preset tuỳ chỉnh, lỗi preset.

import { $, escapeHtml, fetchRetry, toast, updateStats } from "./ui.js";
import { restoreSettings, state } from "./state.js";
import { splitCount, updateDurationWarnings } from "./split.js";
import { updatePreviewFrame } from "./preview.js";
import { patternPayload } from "./mix.js";
import { refreshExportButton } from "./export.js";
import { updateOverlayPreview } from "./fonts.js";
  // ======================================================= presets
  /** Tải danh sách preset từ server và vẽ lưới chọn preset. */
  export async function loadPresets() {
    try {
      const d = await fetchRetry("/api/presets");
      state.presets = d.presets || [];
      renderPresets();
      updatePreviewFrame();
      updateOverlayPreview();
      updateStats();
    } catch {
      toast("Không tải được danh sách preset — thử lại sau.", "err");
    }
  }

  function renderPresets() {
    const grid = $("preset-grid");
    grid.innerHTML = "";
    for (const p of state.presets) {
      const chip = document.createElement("button");
      chip.type = "button";
      chip.className = "preset-chip";
      chip.dataset.id = p.id;
      const max = p.max_duration_sec ? `<span class="p-max">max ${Math.floor(p.max_duration_sec / 60)}:${String(Math.round(p.max_duration_sec % 60)).padStart(2, "0")}</span>` : "";
      const custom = p.id === "custom";
      const original = p.id === "original";
      const audioOnly = p.id === "audio_only"; // A1: tách âm thanh MP3
      const sizeLine = audioOnly
        ? `<div class="p-size">MP3 · 320 kbps</div><div class="p-ratio">chỉ audio, không video</div>`
        : custom
          ? `<div class="p-ratio">Nhập W × H tuỳ ý</div>`
          : original
            ? `<div class="p-size">Theo nguồn</div><div class="p-ratio">${escapeHtml(p.note || "giữ nguyên độ phân giải")}</div>`
            : `<div class="p-size">${p.width}×${p.height}</div><div class="p-ratio">${p.ratio || ""}</div>`;
      chip.innerHTML = `
        <span class="p-check">✓</span>
        <div class="p-name">${escapeHtml(p.name || p.label || p.id)}</div>
        ${sizeLine}
        ${max}`;
      chip.addEventListener("click", () => togglePreset(p.id));
      chip.addEventListener("keydown", (e) => {
        if (e.key === " " || e.key === "Enter") { e.preventDefault(); togglePreset(p.id); }
      });
      grid.appendChild(chip);
    }
    // M3: chip vừa render xong — đánh dấu selected theo state đã khôi phục
    // từ localStorage (restoreSettings chạy trước loadPresets async).
    document.querySelectorAll(".preset-chip").forEach((c) => {
      c.classList.toggle("selected", state.selectedPresets.has(c.dataset.id));
    });
    pokeAuto("presets");
  }

  import { pokeAuto } from "./ui.js";

  function togglePreset(id) {
    if (state.selectedPresets.has(id)) state.selectedPresets.delete(id);
    else state.selectedPresets.add(id);
    syncPresetUI();
  }

  export function syncPresetUI() {
    document.querySelectorAll(".preset-chip").forEach((c) => {
      c.classList.toggle("selected", state.selectedPresets.has(c.dataset.id));
    });
    const row = $("custom-size-row");
    if (state.selectedPresets.has("custom")) row.classList.add("show"), row.classList.remove("hidden"), row.hidden = false;
    else row.classList.remove("show"), row.hidden = true;
    updateDurationWarnings();
    updatePreviewFrame();
    updateOverlayPreview();
    updateStats();
    refreshExportButton();
    scheduleNamePreview(); // A2: đổi preset → đổi quy tắc tên file
    pokeAuto("presets");
  }

  // A2: xem trước tên file output theo "Tên sản phẩm" + preset đang chọn.
  // Debounce 250ms để không spam API khi gõ; lỗi mạng → im lặng giữ gợi ý cũ.
  let namePreviewTimer = null;
  export function scheduleNamePreview() {
    if (namePreviewTimer) clearTimeout(namePreviewTimer);
    namePreviewTimer = setTimeout(updateNamePreview, 250);
  }

  async function updateNamePreview() {
    const box = $("name-preview");
    if (!box) return;
    const name = $("opt-name").value.trim();
    const strip = $("opt-name-strip").checked;
    const presets = [...state.selectedPresets];
    // C2: mẫu đặt tên tuỳ chọn (khác rỗng/{ten}) → vẫn xem trước khi chưa có Tên sản phẩm.
    const pattern = $("opt-name-pattern").value.trim();
    const custom = !!pattern && pattern !== "{ten}";
    if (!name && !custom) {
      box.hidden = false;
      box.textContent = presets.length
        ? "Để trống → dùng tên mặc định (radio_<preset>)."
        : "Để trống → dùng tên mặc định (radio_<preset>). Chọn preset để xem tên cụ thể.";
      return;
    }
    try {
      const res = await fetch("/api/output-names", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(patternPayload(name, strip, presets, pattern, custom)),
      });
      if (!res.ok) {
        if (custom) {
          const e = await res.json().catch(() => ({}));
          box.textContent = `⚠ ${e.error || "Mẫu đặt tên không hợp lệ."}`;
        }
        return;
      }
      const data = await res.json();
      if (data.fallback) {
        box.textContent = "Tên sau khi làm sạch rỗng → dùng tên mặc định.";
        return;
      }
      const parts = [];
      // B2: chế độ chia phần → preset vượt giới hạn sinh N file "_phan1…_phanN".
      const label = (f) => {
        if (Array.isArray(f.parts) && f.parts.length > 1) {
          return `📁 ${f.parts[0]} … ${f.parts[f.parts.length - 1]} (${f.parts.length} phần)`;
        }
        const p = state.presets.find((x) => x.id === f.preset_id);
        if (state.splitMode !== "split" || !state.audioDuration || !p || !p.max_duration_sec || state.audioDuration <= p.max_duration_sec) {
          return `📁 ${f.name}`;
        }
        const base = f.name.replace(/\.[a-z0-9]+$/i, "");
        return `📁 ${base}_phan1 … ${base}_phan${splitCount(state.audioDuration, p.max_duration_sec)}${f.name.slice(base.length)}`;
      };
      if (presets.length <= 1) {
        parts.push(data.files.length ? label(data.files[0]) : `📁 ${data.stem}.mp4`);
      } else {
        for (const f of data.files) parts.push(label(f));
        if (data.zip) parts.push(`🗜 ${data.zip}`);
      }
      box.textContent = parts.join("   ·   ");
    } catch { /* offline/đổi trang — bỏ qua */ }
  }

  export function selectedTargets() {
    const out = [];
    for (const id of state.selectedPresets) {
      const preset = state.presets.find((p) => p.id === id);
      if (id === "custom") {
        out.push({
          id,
          preset: {
            width: parseInt($("custom-w").value, 10) || 0,
            height: parseInt($("custom-h").value, 10) || 0,
            max_duration_sec: 0,
          },
        });
      } else if (preset) {
        out.push({ id, preset });
      }
    }
    return out;
  }

  export function customPresetError(id) {
    if (!state.selectedPresets.has(id)) return null;
    const w = parseInt($("custom-w").value, 10);
    const h = parseInt($("custom-h").value, 10);
    if (!(w >= 16 && h >= 16 && w <= 7680 && h <= 7680)) {
      return "Preset tuỳ chỉnh: nhập W và H từ 16 đến 7680 (số chẵn).";
    }
    return null;
  }

  // Preset có video đang chọn — bản xem thử chỉ chạy 1 preset (mặc định cái đầu tiên).
