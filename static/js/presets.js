// presets.js — Danh sách preset khung xuất, chọn/bỏ chọn, preset tuỳ chỉnh, lỗi preset.
// K2: giới hạn nền tảng theo cấu hình — tier / số phút tuỳ chỉnh của người dùng
// lưu ở server qua /api/preset-limits (settings.json, KHÔNG đụng
// presets_config.json). Giới hạn có hiệu lực tính bằng MỘT hàm
// (effectiveLimitSec trong auto.js); selectedTargets() dưới đây là nguồn
// duy nhất mà cảnh báo, tóm tắt, thanh điểm cắt và request cùng đọc.

import { $, escapeHtml, fetchRetry, toast, updateStats } from "./ui.js";
import { state } from "./state.js";
import { overLimit, effectiveLimitSec, activeTierLabel, limitStale } from "./auto.js";
import { splitPlan, updateDurationWarnings, strategyPlanLimit } from "./split.js";
import { updatePreviewFrame } from "./preview.js";
import { patternPayload } from "./mix.js";
import { refreshExportButton } from "./export.js";
import { updateOverlayPreview } from "./fonts.js";
import { pokeAuto } from "./ui.js";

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
    // K2: lựa chọn giới hạn đã lưu ở server tải SAU danh sách preset — số
    // phần và tóm tắt phụ thuộc vào giới hạn có hiệu lực.
    await loadPresetLimits();
  }

  /** K2: GET /api/preset-limits → {preset_id: {tier?, custom_sec?}}. */
  export async function loadPresetLimits() {
    try {
      const d = await fetchRetry("/api/preset-limits");
      state.presetLimits = d && typeof d === "object" && !Array.isArray(d) ? d : {};
    } catch {
      state.presetLimits = {};
      toast("Không tải được giới hạn nền tảng đã lưu — tạm dùng mặc định.", "err");
    }
    syncPresetUI();
  }

  function renderPresets() {
    const grid = $("preset-grid");
    grid.innerHTML = "";
    for (const p of state.presets) {
      const chip = document.createElement("button");
      chip.type = "button";
      chip.className = "preset-chip";
      chip.dataset.id = p.id;
      const custom = p.id === "custom";
      const original = p.id === "original";
      const audioOnly = p.id === "audio_only"; // A1: tách âm thanh MP3
      const sizeLine = audioOnly
        ? `<div class="p-size">MP3 · 320 kbps</div><div class="p-ratio">chỉ audio, không video</div>`
        : custom
          ? `<div class="p-ratio">Nhập W × H tuỳ ý</div>`
          : original
            ? `<div class="p-size">Theo nguồn</div><div class="p-ratio">${escapeHtml(p.note || "giữ nguyên độ phân giải")}</div>`
            : `<div class="p-size">${p.width}×${p.height}</div><div class="p-ratio">${escapeHtml(p.ratio || "")}</div>`;
      // K2: giới hạn hiện ở dòng "Giới hạn: …" (Cơ bản) và bảng "Giới hạn nền
      // tảng" (Nâng cao) theo tier đang chọn — không in cứng trên thẻ nữa.
      chip.innerHTML = `
        <span class="p-check">✓</span>
        <div class="p-name">${escapeHtml(p.name || p.label || p.id)}</div>
        ${sizeLine}`;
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
    renderLimits(); // K2: dòng "Giới hạn: …" (Cơ bản) + bảng (Nâng cao)
    scheduleNamePreview(); // A2: đổi preset → đổi quy tắc tên file
    pokeAuto("presets");
  }

  // 0.9.1: ô "Tên sản phẩm" gọn thành MỘT dòng khi CHƯA dùng — tên đang trống
  // và không có mẫu đặt tên riêng (mẫu trống / {ten}). auto.css (chỉ ở Cơ bản)
  // ẩn nhãn khỏi màn hình (vẫn trong cây tiếp cận) và thẻ xem trước tên;
  // placeholder nói cùng ý. Gõ tên, đặt mẫu riêng → hết .idle mà hiện lại đủ;
  // Nâng cao luôn hiện đủ (CSS theo data-mode). Ô nhập không bao giờ bị ẩn.
  const NAME_PH_FULL = "VD: Kem chống nắng — để trống thì đặt tên mặc định";
  const NAME_PH_IDLE = "✎ Tên sản phẩm — để trống thì tự đặt tên theo nền tảng";
  export function syncNameField() {
    const field = $("output-name-field");
    const inp = $("opt-name");
    const pattern = $("opt-name-pattern");
    if (!field || !inp || !pattern) return;
    const pat = pattern.value.trim();
    const idle = !inp.value.trim() && (!pat || pat === "{ten}");
    field.classList.toggle("idle", idle);
    inp.placeholder = idle ? NAME_PH_IDLE : NAME_PH_FULL;
  }

  // A2: xem trước tên file output theo "Tên sản phẩm" + preset đang chọn.
  // Debounce 250ms để không spam API khi gõ; lỗi mạng → im lặng giữ gợi ý cũ.
  let namePreviewTimer = null;
  export function scheduleNamePreview() {
    syncNameField(); // chạy tức thì — không chờ debounce của phần xem trước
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
        // K2/K3: GIỚI HẠN CÓ HIỆU LỰC (tier / số phút tuỳ chỉnh / chốt trong
        // dự án-template) — lấy từ selectedTargets() để khớp tóm tắt tự động
        // và bản xuất thật; preset thô từ /api/presets không mang các tuỳ chọn đó.
        const p = state.presets.find((x) => x.id === f.preset_id);
        const tgt = selectedTargets()
          .find((x) => x.id === f.preset_id || f.preset_id.startsWith(x.id + "_"));
        const max = tgt
          ? (state.splitStrategy === "none"
              ? (Number(tgt.preset.max_duration_sec) || 0)
              : strategyPlanLimit(tgt))
          : (p ? limitFor(p.id).sec : 0);
        if (state.splitMode !== "split" || !p || state.splitStrategy === "none"
          || !overLimit(state.audioDuration, max)) {
          return `📁 ${f.name}`;
        }
        const base = f.name.replace(/\.[a-z0-9]+$/i, "");
        return `📁 ${base}_phan1 … ${base}_phan${splitPlan(p.id, state.audioDuration, max).count}${f.name.slice(base.length)}`;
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

  // ======================= K2: giới hạn nền tảng =======================

  /** Lựa chọn giới hạn người dùng đã lưu cho một preset (từ /api/preset-limits). */
  function limitChoice(id) {
    const c = state.presetLimits && state.presetLimits[id];
    if (!c || typeof c !== "object") return {};
    return {
      tier: typeof c.tier === "string" && c.tier ? c.tier : null,
      custom_sec: Number.isFinite(c.custom_sec) ? c.custom_sec : null,
    };
  }

  /** Giới hạn đã chốt trong dự án/template đang mở (thắng cài đặt người dùng). */
  function limitOverride(id) {
    const v = state.limitOverrides && state.limitOverrides[id];
    return Number.isFinite(v) ? v : null;
  }

  /** Giới hạn có hiệu lực (giây; 0 = không giới hạn) + nhãn tier của một preset. */
  export function limitFor(id) {
    const p = state.presets.find((x) => x.id === id);
    if (!p) return { sec: 0, tier: "" };
    const choice = limitChoice(id);
    const override = limitOverride(id);
    return {
      sec: effectiveLimitSec(p, choice, override),
      tier: activeTierLabel(p, choice, override),
    };
  }

  /** Phần giới hạn đưa vào options.presets[i] khi xuất — project.json tự đủ
   *  thông tin, render CLI cho kết quả giống UI. */
  export function limitPayload(id) {
    const p = state.presets.find((x) => x.id === id);
    if (!p) return {};
    const out = { max_duration_sec: limitFor(id).sec };
    if (Number(p.recommended_sec) > 0) out.recommended_sec = Math.round(Number(p.recommended_sec));
    return out;
  }

  /** Nền tảng đang chọn kèm giới hạn có hiệu lực — nguồn DUY NHẤT cho cảnh
   *  báo, tóm tắt, thanh điểm cắt và request (K1+K2). */
  export function selectedTargets() {
    const out = [];
    for (const id of state.selectedPresets) {
      const preset = state.presets.find((p) => p.id === id);
      if (id === "custom") {
        const { sec, tier } = limitFor("custom");
        out.push({
          id,
          preset: {
            width: parseInt($("custom-w").value, 10) || 0,
            height: parseInt($("custom-h").value, 10) || 0,
            max_duration_sec: sec,
          },
          tier,
        });
      } else if (preset) {
        const { sec, tier } = limitFor(id);
        out.push({ id, preset: { ...preset, max_duration_sec: sec }, tier });
      }
    }
    return out;
  }

  /** 600 → "10:00"; 43200 → "12:00:00" — cho dòng/bảng giới hạn. */
  function limitClock(sec) {
    const t = Math.max(0, Math.round(Number(sec) || 0));
    const h = Math.floor(t / 3600), m = Math.floor((t % 3600) / 60), s = t % 60;
    const mm = String(m).padStart(2, "0"), ss = String(s).padStart(2, "0");
    return h ? `${h}:${mm}:${ss}` : `${m}:${ss}`;
  }

  let limitsSig = "";
  /** Vẽ lại dòng "Giới hạn: …" (Cơ bản) và bảng (Nâng cao) — chỉ khi dữ liệu
   *  thật sự đổi để không phá focus của người dùng đang nhập trong bảng. */
  function renderLimits() {
    const sig = JSON.stringify([state.presetLimits, state.limitOverrides, state.presets.length, [...state.selectedPresets]]);
    if (sig === limitsSig) return;
    limitsSig = sig;
    renderLimitLines();
    renderLimitsTable();
  }

  /** Cơ bản: mỗi nền tảng đang chọn hiện đúng 1 dòng nhỏ "Giới hạn: … [Đổi]". */
  function renderLimitLines() {
    const box = $("limit-lines");
    if (!box) return;
    box.innerHTML = "";
    const ids = [...state.selectedPresets];
    const many = ids.length > 1;
    for (const id of ids) {
      const p = state.presets.find((x) => x.id === id);
      if (!p) continue;
      const { sec, tier } = limitFor(id);
      const stale = limitStale(p.verified_at);
      const row = document.createElement("div");
      row.className = "limit-line" + (stale ? " stale" : "");
      const name = p.name || p.label || p.id;
      const text = [
        many ? `${name} —` : "",
        `Giới hạn: ${sec ? limitClock(sec) : "không giới hạn"}${tier ? ` (${tier})` : ""}`,
        `(${p.limit_note || "kiểm tra lại theo tài khoản"})`,
        stale ? "· nên kiểm tra lại giới hạn" : "",
      ].filter(Boolean).join(" ");
      const span = document.createElement("span");
      span.className = "ll-text";
      span.textContent = text;
      const go = document.createElement("button");
      go.type = "button";
      go.className = "btn btn-ghost";
      go.textContent = "Đổi";
      go.setAttribute("aria-label", `Đổi giới hạn của ${name}`);
      go.addEventListener("click", () => openLimits(id));
      row.appendChild(span);
      row.appendChild(go);
      box.appendChild(row);
    }
  }

  /** Nâng cao: bảng "Giới hạn nền tảng" — dropdown tier, ô số phút tuỳ chỉnh
   *  (0 = không giới hạn), nút "Về mặc định", nhãn ghi chú + ngày xác minh. */
  function renderLimitsTable() {
    const box = $("limits-table");
    if (!box) return;
    box.innerHTML = "";
    for (const p of state.presets) {
      const c = limitChoice(p.id);
      const ov = limitOverride(p.id);
      const hasTiers = Array.isArray(p.tiers) && p.tiers.length > 0;
      const { sec, tier } = limitFor(p.id);
      const row = document.createElement("div");
      row.className = "limit-row" + (limitStale(p.verified_at) ? " stale" : "");
      row.dataset.id = p.id;

      const name = document.createElement("div");
      name.className = "lr-name";
      name.textContent = p.name || p.label || p.id;
      row.appendChild(name);

      const sel = document.createElement("select");
      sel.setAttribute("aria-label", `Mức giới hạn của ${name.textContent}`);
      if (hasTiers) {
        const def = p.tiers.find((t) => t.id === p.default_tier) || p.tiers[0];
        const first = document.createElement("option");
        first.value = "";
        first.textContent = `Mặc định — ${def.label} (${limitClock(def.max_sec)})`;
        sel.appendChild(first);
        for (const t of p.tiers) {
          const o = document.createElement("option");
          o.value = t.id;
          o.textContent = `${t.label} — ${limitClock(t.max_sec)}`;
          sel.appendChild(o);
        }
        sel.value = c.tier && p.tiers.some((t) => t.id === c.tier) ? c.tier : "";
        sel.addEventListener("change", () => saveLimit(p.id, { tier: sel.value || null, custom_sec: c.custom_sec }));
      } else {
        const o = document.createElement("option");
        o.textContent = sec ? limitClock(sec) : "không giới hạn";
        sel.appendChild(o);
        sel.disabled = true;
      }
      row.appendChild(sel);

      const num = document.createElement("input");
      num.type = "number";
      num.min = "0";
      num.max = "1440";
      num.step = "0.5";
      num.placeholder = "số phút";
      num.value = ov != null ? String(ov / 60) : c.custom_sec != null ? String(c.custom_sec / 60) : "";
      num.setAttribute("aria-label", `Giới hạn riêng của ${name.textContent} (phút; 0 = không giới hạn)`);
      num.addEventListener("change", () => {
        const v = Number(num.value);
        if (!Number.isFinite(v) || v < 0) {
          toast("Số phút phải ≥ 0 (0 = không giới hạn).", "err");
          num.value = "";
          return;
        }
        // Trần 600 phút = 86400 giây, giống MAX_PRESET_LIMIT_SEC phía server.
        saveLimit(p.id, { tier: c.tier, custom_sec: Math.min(86400, Math.round(v * 60)) });
      });
      row.appendChild(num);

      const reset = document.createElement("button");
      reset.type = "button";
      reset.className = "btn btn-ghost";
      reset.textContent = "Về mặc định";
      reset.hidden = !c.tier && c.custom_sec == null && ov == null;
      reset.addEventListener("click", () => saveLimit(p.id, {}));
      row.appendChild(reset);

      const meta = document.createElement("div");
      meta.className = "lr-meta";
      meta.textContent = [
        `Giới hạn: ${sec ? limitClock(sec) : "không giới hạn"}${tier ? ` (${tier})` : ""}`,
        Number(p.recommended_sec) > 0 ? `khuyến nghị ${limitClock(p.recommended_sec)}` : "",
        p.limit_note ? `(${p.limit_note})` : "",
        p.verified_at ? `xác minh ${p.verified_at}` : "chưa ghi ngày xác minh",
        limitStale(p.verified_at) ? "· nên kiểm tra lại giới hạn" : "",
      ].filter(Boolean).join(" ");
      row.appendChild(meta);

      box.appendChild(row);
    }
  }

  /** Người dùng quyết định lại giới hạn → lựa chọn của họ thắng giá trị đã
   *  chốt trong dự án/template đang mở cho riêng preset đó. */
  function saveLimit(id, choice) {
    if (state.limitOverrides) delete state.limitOverrides[id];
    const next = { ...(state.presetLimits || {}) };
    if (choice.tier || choice.custom_sec != null) {
      next[id] = {
        ...(choice.tier ? { tier: choice.tier } : {}),
        ...(choice.custom_sec != null ? { custom_sec: choice.custom_sec } : {}),
      };
    } else {
      delete next[id];
    }
    state.presetLimits = next;
    syncPresetUI();
    putPresetLimits(next);
  }

  let putLimitsTimer = null;
  /** Debounce PUT /api/preset-limits — sửa nhanh nhiều ô chỉ gửi bản cuối. */
  function putPresetLimits(next) {
    if (putLimitsTimer) clearTimeout(putLimitsTimer);
    putLimitsTimer = setTimeout(async () => {
      putLimitsTimer = null;
      try {
        const res = await fetch("/api/preset-limits", {
          method: "PUT",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(next),
        });
        if (!res.ok) {
          const e = await res.json().catch(() => ({}));
          throw new Error(e.error || `HTTP ${res.status}`);
        }
      } catch (e) {
        toast(`Không lưu được giới hạn nền tảng: ${e.message}`, "err");
      }
    }, 350);
  }

  /** Nút "Đổi" ở Cơ bản: chuyển sang Nâng cao, mở bảng "Giới hạn nền tảng",
   *  cuộn tới dòng của nền tảng đó và tập trung ô đầu tiên. Không import
   *  auto_ui.js ở đây (tạo chu trình TDZ giữa các module) — gửi sự kiện DOM
   *  cho auto_ui.js bắt. */
  export function openLimits(id) {
    renderLimitsTable();
    document.dispatchEvent(new CustomEvent("rvm:open-limits", { detail: id }));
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
