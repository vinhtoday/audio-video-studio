// post.js — Đăng bài (F4): ảnh bìa, caption/hashtag, ghi công nguồn audio.

import { $, escapeHtml, formatBytes, syncSegAria, toast } from "./ui.js";
import { state } from "./state.js";
import { bindSegRow, segValue } from "./overlay.js";
import { hexOrPicker, updateOverlayPreview } from "./fonts.js";
  // ======================================================= F4: Đăng bài
  export async function loadCaptionPlatforms() {
    try {
      const res = await fetch("/api/capabilities");
      const d = await res.json();
      state.captionPlatforms = d.caption_platforms || [];
      const sel = $("cap-platform");
      const cur = sel.value || "tiktok";
      sel.innerHTML = state.captionPlatforms
        .map((p) => `<option value="${escapeHtml(p.id)}">${escapeHtml(p.label)}</option>`)
        .join("");
      if (state.captionPlatforms.some((p) => p.id === cur)) sel.value = cur;
    } catch (e) { /* giữ mặc định */ }
    renderCaptionPreview();
  }

  export function collectThumbnailOptions() {
    const raw = $("th-at").value.trim();
    const at = parseFloat(raw);
    return {
      enabled: $("th-enable").checked,
      at_sec: raw === "" || !isFinite(at) || at < 0 ? null : at,
      title: $("th-title").value,
      font_size: Number($("th-size").value) || 52,
      color: hexOrPicker("th-color", "th-color-hex"),
      outline_color: hexOrPicker("th-outline", "th-outline-hex"),
      position: segValue("th-pos-row")?.pos || "middle",
    };
  }

  export function collectCaptionOptions() {
    const has = (v) => v.trim().length > 0;
    return {
      // Server cũng tự bật khi có nội dung — đối chiếu trực tiếp.
      enabled: has($("cap-title").value) || has($("cap-desc").value)
        || has($("cap-tags").value) || has($("cap-common").value),
      platform: $("cap-platform").value || "tiktok",
      title: $("cap-title").value,
      description: $("cap-desc").value,
      hashtags: $("cap-tags").value,
      common_hashtags: $("cap-common").value,
    };
  }

  /** Gom danh sách ghi công đã nhập (theo file audio + BGM). */
  export function collectCredits() {
    const out = [];
    state.credits.forEach((c) => {
      if (c && (c.title || c.author || c.license || c.url || c.attribution_text)) {
        out.push({ ...c });
      }
    });
    if (state.creditBgm && (state.creditBgm.title || state.creditBgm.author || state.creditBgm.license || state.creditBgm.url || state.creditBgm.attribution_text)) {
      out.push({ ...state.creditBgm });
    }
    return out;
  }

  // --- Xem trước theo từng nền tảng (đếm ký tự + báo cắt + copy) ---
  function previewVars() {
    const today = new Date();
    const ngay = `${today.getFullYear()}-${String(today.getMonth() + 1).padStart(2, "0")}-${String(today.getDate()).padStart(2, "0")}`;
    const first = [...state.selectedPresets][0] || "preset";
    return { ten: $("opt-name").value.trim(), kenh: $("wm-name").value.trim(), ngay, preset: first, phan: "", tong_phan: "" };
  }
  function subVars(text, v) {
    return String(text || "")
      .replaceAll("{ten}", v.ten).replaceAll("{kenh}", v.kenh)
      .replaceAll("{ngay}", v.ngay).replaceAll("{preset}", v.preset)
      .replaceAll("{phan}", v.phan).replaceAll("{tong_phan}", v.tong_phan);
  }
  function normalizeTagsClient(input) {
    const out = [];
    for (const token of String(input || "").split(/[\s,]+/)) {
      const t = token.replace(/^[#\s]+/, "");
      const clean = [...t].filter((c) => /[\p{L}\p{N}_]/u.test(c)).join("");
      if (!clean) continue;
      const tag = `#${clean}`;
      if (!out.some((h) => h.toLowerCase() === tag.toLowerCase())) out.push(tag);
    }
    return out;
  }
  function trimCaptionChars(text, max) {
    const t = String(text || "").trim();
    const n = [...t].length;
    if (!max || n <= max) return { text: t, cut: false };
    let cut = [...t].slice(0, max).join("");
    const at = cut.lastIndexOf(" ");
    if (at > max / 2) cut = cut.slice(0, at);
    return { text: cut.trimEnd() + "…", cut: true };
  }
  /** Vẽ xem trước caption theo từng nền tảng kèm đếm ký tự. */
  export function renderCaptionPreview() {
    const box = $("cap-preview");
    if (!box) return;
    const cap = collectCaptionOptions();
    const v = previewVars();
    const tags = normalizeTagsClient(`${cap.hashtags} ${cap.common_hashtags}`);
    if (!state.captionPlatforms.length) {
      box.innerHTML = `<div style="color:var(--dim);font-size:.78rem;">Đang tải danh sách nền tảng…</div>`;
      return;
    }
    box.innerHTML = state.captionPlatforms.map((p) => {
      const t = trimCaptionChars(subVars(cap.title, v), p.title_max);
      const d = trimCaptionChars(subVars(cap.description, v), p.desc_max);
      const cut = p.hashtags_max ? tags.slice(0, p.hashtags_max) : tags;
      const warns = [];
      if (t.cut) warns.push("tiêu đề bị cắt");
      if (d.cut) warns.push("mô tả bị cắt");
      if (cut.length < tags.length) warns.push(`chỉ giữ ${p.hashtags_max} hashtag đầu`);
      const warnHtml = warns.length ? `<span style="color:#f59e0b;"> — ${warns.join(", ")}</span>` : "";
      const id = `cap-copy-${p.id}`;
      return `<div style="border:1px solid var(--border);border-radius:8px;padding:8px 10px;margin-bottom:6px;">
        <div style="display:flex;justify-content:space-between;align-items:center;gap:8px;flex-wrap:wrap;">
          <b style="font-size:.8rem;">${escapeHtml(p.label)}${warnHtml}</b>
          <button type="button" class="btn" data-capcopy="${p.id}" style="font-size:.72rem;padding:3px 10px;">Copy</button>
        </div>
        <div style="font-size:.74rem;color:var(--dim);margin:4px 0 2px;">Tiêu đề <span data-count="t">${[...t.text].length}</span>/${p.title_max} · Mô tả <span data-count="d">${[...d.text].length}</span>/${p.desc_max} · Hashtag ${cut.length}/${p.hashtags_max}</div>
        <div style="font-size:.78rem;white-space:pre-wrap;" data-captext="${p.id}">${escapeHtml(t.text)}\n\n${escapeHtml(d.text)}\n\n${escapeHtml(cut.join(" "))}</div>
        <div style="font-size:.72rem;color:var(--dim);margin-top:4px;">${escapeHtml(p.note || "")}</div>
      </div>`;
    }).join("");
    box.querySelectorAll("[data-capcopy]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const el = box.querySelector(`[data-captext="${btn.dataset.capcopy}"]`);
        navigator.clipboard.writeText(el ? el.innerText : "").then(
          () => toast(`Đã copy caption ${btn.dataset.capcopy}.`, "ok"),
          () => toast("Không copy được — trình duyệt chặn clipboard.", "err"),
        );
      });
    });
  }

  // --- Hàng ghi công theo file audio + BGM ---
  /** Vẽ hàng ghi công theo từng file audio + nhạc nền. */
  export function renderCreditRows() {
    const list = $("credits-list");
    if (!list) return;
    list.innerHTML = "";
    const mkRow = (label, hint, get, set) => {
      const row = document.createElement("div");
      row.style.cssText = "border:1px solid var(--border);border-radius:8px;padding:8px 10px;margin-bottom:6px;";
      const head = document.createElement("div");
      head.style.cssText = "font-size:.78rem;font-weight:650;margin-bottom:4px;";
      head.textContent = label + (hint ? ` — ${hint}` : "");
      row.appendChild(head);
      const grid = document.createElement("div");
      grid.style.cssText = "display:flex;gap:6px;flex-wrap:wrap;";
      const mk = (ph, key, w) => {
        const inp = document.createElement("input");
        inp.type = "text";
        inp.placeholder = ph;
        inp.setAttribute("aria-label", `${label} — ${ph}`);
        inp.value = (get() || {})[key] || "";
        inp.style.cssText = `font-size:.76rem;padding:4px 8px;border:1px solid var(--border);border-radius:6px;background:transparent;color:inherit;${w ? `flex:1 1 ${w};` : ""}min-width:90px;`;
        inp.addEventListener("input", () => {
          set({ ...(get() || {}), [key]: inp.value });
          renderCreditsWarnings();
        });
        grid.appendChild(inp);
        return inp;
      };
      mk("Tên bài", "title", "30%");
      mk("Tác giả", "author", "25%");
      mk("Giấy phép (CC0, CC-BY 4.0…)", "license", "20%");
      mk("URL nguồn", "url", "25%");
      const attr = document.createElement("input");
      attr.type = "text";
      attr.placeholder = "Đoạn ghi công bắt buộc (CC-BY cần — vd: Bởi X, CC-BY 4.0)";
      attr.setAttribute("aria-label", `${label} — đoạn ghi công bắt buộc`);
      attr.value = (get() || {}).attribution_text || "";
      attr.style.cssText = "font-size:.76rem;padding:4px 8px;border:1px solid var(--border);border-radius:6px;background:transparent;color:inherit;width:100%;margin-top:6px;box-sizing:border-box;";
      attr.addEventListener("input", () => {
        set({ ...(get() || {}), attribution_text: attr.value });
        renderCreditsWarnings();
      });
      row.appendChild(grid);
      row.appendChild(attr);
      list.appendChild(row);
    };
    state.audioFiles.forEach((a, i) => {
      while (state.credits.length <= i) state.credits.push(null);
      mkRow(
        `Audio ${i + 1}`,
        a.file ? a.file.name : "",
        () => state.credits[i],
        (v) => (state.credits[i] = v),
      );
    });
    state.credits.length = state.audioFiles.length;
    if (state.bgmFile) {
      mkRow("Nhạc nền", state.bgmFile.name, () => state.creditBgm, (v) => (state.creditBgm = v));
    }
    renderCreditsWarnings();
  }

  function renderCreditsWarnings() {
    const el = $("credits-warn");
    if (!el) return;
    const warns = [];
    for (const c of collectCredits()) {
      const lic = (c.license || "").trim().toLowerCase();
      if (!lic.includes("by")) continue;
      const name = c.title || (c.bgm ? "nhạc nền" : "nguồn không tên");
      if (!(c.attribution_text || "").trim()) {
        warns.push(`"${name}" (${c.license}) cần ghi công nhưng chưa nhập đoạn ghi công.`);
      }
      if (lic.includes("nc")) {
        warns.push(`"${name}" dùng giấy phép ${c.license} — không cho dùng thương mại.`);
      }
    }
    el.innerHTML = warns.map((w) => `⚠ ${escapeHtml(w)}`).join("<br>");
  }

  // Cảnh báo giấy phép trước khi xuất (KHÔNG chặn).
  /** Cảnh báo giấy phép (CC-BY thiếu attribution, NC) trước khi xuất — KHÔNG chặn. */
  export function warnCreditsBeforeExport() {
    renderCreditsWarnings();
    const el = $("credits-warn");
    if (el && el.textContent.trim()) {
      toast(`Giấy phép ghi công: ${el.textContent.trim()}`, "info", 9000);
    }
  }

  ["cap-title", "cap-desc", "cap-tags", "cap-common"].forEach((id) => {
    $(id).addEventListener("input", renderCaptionPreview);
  });
  $("cap-platform").addEventListener("change", renderCaptionPreview);
  ["th-size"].forEach((id) => {
    $(id).addEventListener("input", () => {
      $("th-size-value").textContent = $(id).value;
    });
  });
  $("th-pos-row").addEventListener("click", (e) => {
    const btn = e.target.closest("[data-pos]");
    if (!btn) return;
    $("th-pos-row").querySelectorAll(".seg-btn").forEach((b) => b.classList.toggle("selected", b === btn));
    syncSegAria($("th-pos-row"));
    renderCaptionPreview();
  });

  // C2: dùng chung cho ô upload và logo tải về từ template kênh (label tuỳ chọn).
  /** C2: dùng chung cho ô upload và logo tải về từ template kênh (label tuỳ chọn). */
  import { pokeAuto } from "./ui.js";

  export function setLogoFile(f, label) {
    if (state.logoURL) URL.revokeObjectURL(state.logoURL);
    state.logoFile = f;
    state.logoURL = f ? URL.createObjectURL(f) : null;
    const badge = $("wm-logo-badge");
    badge.hidden = !f;
    badge.textContent = f ? `✓ ${label || `${f.name} (${formatBytes(f.size)})`}` : "";
    updateOverlayPreview();
    pokeAuto("logo");
  }
  $("wm-logo-file").addEventListener("change", (e) => setLogoFile(e.target.files[0] || null));
  $("txt-font-upload").addEventListener("change", (e) => {
    const f = e.target.files[0] || null;
    const badge = $("txt-font-badge");
    state.fontPick = f ? f.name : null; // C2: font upload đang chọn
    if (f) {
      state.fontUploads.set(f.name, f);
      badge.hidden = false;
      badge.textContent = `✓ ${f.name} (${formatBytes(f.size)})`;
    } else {
      badge.hidden = true;
    }
    updateOverlayPreview();
  });

  bindSegRow("wm-kind", () => {
    const isLogo = segValue("wm-kind").kind === "logo";
    $("wm-name-row").style.display = isLogo ? "none" : "";
    $("wm-logo-row").style.display = isLogo ? "" : "none";
    $("wm-size-row").style.display = isLogo ? "none" : "";
    $("wm-logo-scale-row").style.display = isLogo ? "" : "none";
  });
  bindSegRow("txt-position", () => {});
