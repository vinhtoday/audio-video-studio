// fonts.js — Thư viện mẫu chữ: vẽ grid chữ theo font, chọn font upload.

import { $, syncSegAria, toast } from "./ui.js";
import { state } from "./state.js";
import { selectedTargets } from "./presets.js";
import { refreshExportButton } from "./export.js";
import { segValue } from "./overlay.js";
  // ======================================================= thư viện mẫu chữ
  // Mỗi template = 1 tổ hợp style; "accent" (lớp màu lệch) lưu riêng trong
  // state.tplAccent vì UI không có control trực tiếp cho nó.
  const TEMPLATES = [
    { id: "classic", name: "Cổ điển", sample: "Chương trình radio",
      style: { size_px: 42, color: "#FFFFFF", border_w: 3, border_color: "#000000", position: "bottom",
               box_color: null, shadow_offset: null, letter_spacing: 0, uppercase: false, accent: null },
      css: { color: "#FFFFFF", stroke: "#000000" } },
    { id: "news", name: "Tin nóng", sample: "TIN NÓNG",
      style: { size_px: 54, color: "#FFFFFF", border_w: 0, border_color: "#000000", position: "top",
               box_color: "#DC2626", box_opacity: 90, box_padding: 22, shadow_offset: 4, shadow_color: "#000000",
               letter_spacing: 16, uppercase: true, accent: null },
      css: { color: "#FFFFFF", bg: "#DC2626" } },
    { id: "neon", name: "Neon", sample: "NEON CLUB",
      style: { size_px: 56, color: "#F0FDFF", border_w: 0, border_color: "#000000", position: "middle",
               box_color: null, shadow_offset: null, letter_spacing: 11, uppercase: true,
               accent: { color: "#06B6D4", dx: 3, dy: 0 } },
      css: { color: "#F0FDFF", accent: "#06B6D4" } },
    { id: "karaoke", name: "Karaoke", sample: "♪ Karaoke tonight ♪",
      style: { size_px: 48, color: "#FFE066", border_w: 4, border_color: "#7C2D12", position: "bottom",
               box_color: null, shadow_offset: 3, shadow_color: "#000000", letter_spacing: 5, uppercase: false, accent: null },
      css: { color: "#FFE066", stroke: "#7C2D12" } },
    { id: "podcast", name: "Podcast", sample: "Tập 12 · Chuyện nghề",
      style: { size_px: 40, color: "#FFFFFF", border_w: 0, border_color: "#000000", position: "bottom",
               box_color: "#111827", box_opacity: 85, box_padding: 20, shadow_offset: null,
               letter_spacing: 4, uppercase: false, accent: null },
      css: { color: "#FFFFFF", bg: "#111827" } },
    { id: "chat", name: "Chat radio", sample: "❓ Bạn nghe gì?",
      style: { size_px: 38, color: "#FFFFFF", border_w: 0, border_color: "#000000", position: "middle",
               box_color: "#7C3AED", box_opacity: 80, box_padding: 18, shadow_offset: null,
               letter_spacing: 0, uppercase: false, accent: null },
      css: { color: "#FFFFFF", bg: "#7C3AED" } },
    { id: "sport", name: "Thể thao", sample: "TRỰC TIẾP BÓNG ĐÁ",
      style: { size_px: 46, color: "#FFFFFF", border_w: 0, border_color: "#000000", position: "top",
               box_color: "#059669", box_opacity: 90, box_padding: 20, shadow_offset: 3, shadow_color: "#000000",
               letter_spacing: 9, uppercase: true, accent: null },
      css: { color: "#FFFFFF", bg: "#059669" } },
    { id: "retro", name: "Retro 3D", sample: "ĐÀI CHUYÊN ĐỀ",
      style: { size_px: 52, color: "#FDF4FF", border_w: 0, border_color: "#000000", position: "bottom",
               box_color: null, shadow_offset: null, letter_spacing: 10, uppercase: true,
               accent: { color: "#DB2777", dx: 4, dy: 4 } },
      css: { color: "#FDF4FF", accent: "#DB2777" } },
    { id: "quote", name: "Trích dẫn", sample: "“Cuộc sống là hành trình”",
      style: { size_px: 36, color: "#FDE68A", border_w: 2, border_color: "#78350F", position: "middle",
               box_color: null, shadow_offset: null, letter_spacing: 0, uppercase: false, accent: null },
      css: { color: "#FDE68A", stroke: "#78350F" } },
    { id: "minima", name: "Tối giản", sample: "radio · 24/7",
      style: { size_px: 30, color: "#FFFFFF", border_w: 0, border_color: "#000000", position: "bottom",
               box_color: "#000000", box_opacity: 55, box_padding: 14, shadow_offset: null,
               letter_spacing: 9, uppercase: true, accent: null },
      css: { color: "#FFFFFF", bg: "#000000" } },
    { id: "alert", name: "Cảnh báo", sample: "⚠ MƯA LỚN SẮP TỚI",
      style: { size_px: 48, color: "#FFFFFF", border_w: 3, border_color: "#92400E", position: "top",
               box_color: "#F59E0B", box_opacity: 95, box_padding: 22, shadow_offset: 4, shadow_color: "#000000",
               letter_spacing: 5, uppercase: true, accent: null },
      css: { color: "#FFFFFF", bg: "#F59E0B" } },
    { id: "night", name: "Đêm muộn", sample: "Nhạc đêm · chậm",
      style: { size_px: 44, color: "#C7D2FE", border_w: 0, border_color: "#000000", position: "bottom",
               box_color: "#1E1B4B", box_opacity: 80, box_padding: 18, shadow_offset: null,
               letter_spacing: 9, uppercase: false, accent: null },
      css: { color: "#C7D2FE", bg: "#1E1B4B" } },
  ];

  export const TEMPLATES_LIST = () => TEMPLATES.map((t) => ({ id: t.id, name: t.name }));

  /** Vẽ bộ sưu tập template kênh. */
  export function renderTplGallery() {
    const grid = $("tpl-grid");
    grid.innerHTML = "";
    for (const tpl of TEMPLATES) {
      const card = document.createElement("button");
      card.type = "button";
      card.className = "tpl-card" + (state.tplId === tpl.id ? " selected" : "");
      card.dataset.tpl = tpl.id;
      const sample = document.createElement("span");
      sample.className = "tpl-sample";
      sample.textContent = tpl.sample;
      if (tpl.css.bg) sample.style.background = tpl.css.bg;
      if (tpl.css.color) sample.style.color = tpl.css.color;
      if (tpl.css.stroke) { sample.style.webkitTextStroke = `1px ${tpl.css.stroke}`; }
      if (tpl.style.letter_spacing) sample.style.letterSpacing = `${Math.min(tpl.style.letter_spacing, 3)}px`;
      if (tpl.style.uppercase) sample.textContent = tpl.sample.toUpperCase();
      const name = document.createElement("span");
      name.className = "tpl-name";
      name.textContent = tpl.name;
      card.append(sample, name);
      card.addEventListener("click", () => applyTemplate(tpl.id));
      grid.appendChild(card);
    }
  }

  export function applyTemplate(id) {
    const tpl = TEMPLATES.find((t) => t.id === id);
    if (!tpl) return;
    const s = tpl.style;
    state.tplId = tpl.id;
    state.tplAccent = s.accent || null;
    // Áp vào các control.
    $("txt-enable").checked = true;
    $("txt-size").value = s.size_px;
    $("txt-color").value = s.color;
    $("txt-color-hex").value = s.color;
    $("txt-border").value = s.border_w;
    $("txt-border-color").value = s.border_color;
    $("txt-border-color-hex").value = s.border_color;
    $("txt-spacing").value = s.letter_spacing;
    $("txt-spacing-value").textContent = s.letter_spacing;
    $("txt-uppercase").checked = !!s.uppercase;
    // Box.
    $("txt-box-enable").checked = !!s.box_color;
    $("txt-box-pair").hidden = !s.box_color;
    if (s.box_color) {
      $("txt-box-color").value = s.box_color;
      $("txt-box-opacity").value = s.box_opacity ?? 80;
      $("txt-box-padding").value = s.box_padding ?? 16;
    }
    // Shadow.
    $("txt-shadow-enable").checked = s.shadow_offset != null;
    $("txt-shadow-pair").hidden = s.shadow_offset == null;
    if (s.shadow_offset != null) {
      $("txt-shadow-color").value = s.shadow_color || "#000000";
      $("txt-shadow-offset").value = s.shadow_offset;
    }
    // Vị trí.
    for (const b of $("txt-position").querySelectorAll(".seg-btn")) {
      b.classList.toggle("selected", b.dataset.pos === s.position);
    }
    syncSegAria($("txt-position"));
    renderTplGallery();
    refreshDependentUI();
    updateOverlayPreview();
    toast(`Đã áp mẫu “${tpl.name}”`, "ok");
  }

  function refreshDependentUI() {
    // Cập nhật label slider sau khi template đổi giá trị.
    $("txt-size-value").textContent = $("txt-size").value;
    $("txt-border-value").textContent = $("txt-border").value;
  }


  export function hexOrPicker(pickerId, hexId) {
    const v = $(hexId).value.trim();
    return /^#[0-9a-fA-F]{6}$/.test(v) ? v.toUpperCase() : $(pickerId).value.toUpperCase();
  }

  export function collectOverlayOptions() {
    const fontChoice = () => {
      const uploadName = state.fontPick || $("txt-font-upload").files[0]?.name; // C2: font từ template kênh cũng hợp lệ
      if (uploadName && state.fontUploads.has(uploadName)) {
        return { kind: "upload", id: uploadName };
      }
      const sys = $("txt-font").value;
      return sys ? { kind: "system", family: sys } : { kind: "default" };
    };
    const txt = {
      enabled: $("txt-enable").checked,
      content: $("txt-content").value,
      font: fontChoice(),
      size_px: Number($("txt-size").value),
      color: hexOrPicker("txt-color", "txt-color-hex"),
      border_w: Number($("txt-border").value),
      border_color: hexOrPicker("txt-border-color", "txt-border-color-hex"),
      position: segValue("txt-position")?.pos || "bottom",
      start_sec: $("txt-start").value === "" ? null : Number($("txt-start").value),
      end_sec: $("txt-end").value === "" ? null : Number($("txt-end").value),
      box_color: $("txt-box-enable").checked ? $("txt-box-color").value : null,
      box_opacity: Number($("txt-box-opacity").value),
      box_padding: Number($("txt-box-padding").value),
      shadow_offset: $("txt-shadow-enable").checked ? Number($("txt-shadow-offset").value) : null,
      shadow_color: $("txt-shadow-color").value,
      letter_spacing: Number($("txt-spacing").value),
      uppercase: $("txt-uppercase").checked,
      accent_layer: state.tplAccent || null,
    };
    const sub = {
      enabled: $("sub-enable").checked
        && (state.subSource === "auto" || !!state.subFile),
      auto: state.subSource === "auto",
      font_size: Number($("sub-size").value),
      color: hexOrPicker("sub-color", "sub-color-hex"),
      font: $("sub-font").value ? { kind: "system", family: $("sub-font").value } : { kind: "default" },
      // F3: engine ASR + karaoke cho phụ đề tự động.
      asr_engine: $("sub-asr-engine").value,
      asr_model: $("sub-asr-model").value,
      asr_lang: $("sub-asr-lang").value,
      karaoke: $("sub-karaoke").checked,
      karaoke_read_color: $("sub-karaoke-read").value,
      karaoke_unread_color: $("sub-karaoke-unread").value,
    };
    // Kiểu phụ đề: "classic" là mặc định của server → chỉ gửi khi chọn kiểu khác.
    if ($("auto-sub-style").value !== "classic") sub.style = $("auto-sub-style").value;
    const wm = {
      enabled: $("wm-enable").checked,
      kind: segValue("wm-kind")?.kind || "text",
      channel_name: $("wm-name").value.trim(),
      font: fontChoice(),
      size_px: Number($("wm-size").value),
      color: hexOrPicker("wm-color", "wm-color-hex"),
      border_w: Number($("wm-border").value),
      border_color: "#000000",
      shadow: $("wm-shadow").checked,
      opacity_pct: Number($("wm-opacity").value),
      margin_px: Number($("wm-margin").value),
      position: $("wm-position").value,
      logo_scale_pct: Number($("wm-logo-scale").value),
      moving: $("wm-moving").checked,
      move_every_sec: Number($("wm-move-every").value) || 5,
    };
    return { text: txt, subtitle: sub, watermark: wm };
  }

  function overlayActive() {
    const o = collectOverlayOptions();
    return (o.text.enabled && o.text.content.trim())
      || o.subtitle.enabled
      || (o.watermark.enabled && o.watermark.kind === "text" && o.watermark.channel_name)
      || (o.watermark.enabled && o.watermark.kind === "logo" && state.logoFile);
  }

  export function updateOverlayPreview() {
    const o = collectOverlayOptions();
    const wrap = $("frame-wrap");
    const title = $("ovl-title");
    const wm = $("ovl-wm");
    const logoPrev = $("wm-logo-prev");

    const t = selectedTargets().find((x) => x.preset && x.preset.width);
    const frame = t ? { w: t.preset.width, h: t.preset.height, safe: t.preset.safe_zone } : null;
    const vw = state.clips[0]?.videoWidth || 1080;
    const vh = state.clips[0]?.videoHeight || 1920;
    const fw = frame?.w || vw;
    const fh = frame?.h || vh;
    const scale = Math.min(fw, fh) / 1080;

    const textOn = o.text.enabled && o.text.content.trim();
    title.classList.toggle("show", !!textOn);
    if (textOn) {
      title.textContent = o.text.uppercase ? o.text.content.toUpperCase() : o.text.content;
      title.className = `ovl ovl-title pos-${o.text.position}` + " show";
      const rectT = wrap.getBoundingClientRect();
      const kT = rectT.width / fw;
      title.style.fontSize = `${Math.max(8, o.text.size_px * scale * kT)}px`;
      title.style.color = o.text.color;
      title.style.letterSpacing = o.text.letter_spacing ? `${o.text.letter_spacing * scale * kT}px` : "";
      // Viền.
      if (o.text.border_w > 0) {
        const b = Math.max(1, o.text.border_w * scale * kT);
        title.style.webkitTextStroke = `${b}px ${o.text.border_color}`;
      } else {
        title.style.webkitTextStroke = "";
      }
      // Bóng đổ: offset chính + bóng mảnh mặc định khi có viền.
      const sh = [];
      if (o.text.shadow_offset) {
        const d = Math.max(1, o.text.shadow_offset * scale * kT);
        sh.push(`${d}px ${d}px ${Math.max(2, d * 1.5)}px ${o.text.shadow_color || "#000000"}`);
      } else if (o.text.border_w > 0) {
        sh.push("0 0 2px rgba(0,0,0,0.8)");
      }
      // Lớp accent (lệch màu phía sau): text-shadow 2 lớp.
      if (o.text.accent_layer) {
        const ax = o.text.accent_layer.dx * scale * kT;
        const ay = o.text.accent_layer.dy * scale * kT;
        sh.push(`${ax}px ${ay}px 0 ${o.text.accent_layer.color}`);
      }
      title.style.textShadow = sh.join(", ") || "";
      // Nền chữ.
      if (o.text.box_color) {
        const pad = Math.max(2, o.text.box_padding * scale * kT);
        const alpha = (o.text.box_opacity ?? 80) / 100;
        const hex = o.text.box_color;
        const r = parseInt(hex.slice(1, 3), 16), g = parseInt(hex.slice(3, 5), 16), b = parseInt(hex.slice(5, 7), 16);
        title.style.background = `rgba(${r},${g},${b},${alpha})`;
        title.style.padding = `${pad * 0.6}px ${pad}px`;
        title.style.borderRadius = `${Math.max(3, pad * 0.3)}px`;
        title.style.webkitBoxDecorationBreak = "clone";
      } else {
        title.style.background = "";
        title.style.padding = "";
        title.style.borderRadius = "";
      }
    }

    const safe = frame?.safe || { top: 0, bottom: 0, left: 0, right: 0 };
    const pxAt = (s) => (o.watermark.margin_px + s) * scale;
    const edgeV = (s) => `${pxAt(s) / fh * 100}%`;
    const edgeH = (s) => `${pxAt(s) / fw * 100}%`;
    const isLogo = o.watermark.kind === "logo";
    const wmOn = o.watermark.enabled && ((isLogo && state.logoFile) || (!isLogo && o.watermark.channel_name));
    if (isLogo) {
      wm.classList.remove("show");
      logoPrev.classList.toggle("show", !!wmOn);
      if (wmOn) {
        logoPrev.querySelector("img").src = state.logoURL;
        logoPrev.className = `wm-logo-prev pos-${o.watermark.position}` + " show";
        logoPrev.style.width = `${o.watermark.logo_scale_pct}%`;
        logoPrev.style.setProperty("--wm-alpha", o.watermark.opacity_pct / 100);
      }
    } else {
      logoPrev.classList.remove("show");
      wm.classList.toggle("show", !!wmOn);
      if (wmOn) {
        wm.textContent = o.watermark.channel_name;
        wm.className = `ovl ovl-wm pos-${o.watermark.position}` + " show";
        const rect = wrap.getBoundingClientRect();
        const k = rect.width / fw;
        wm.style.fontSize = `${Math.max(8, o.watermark.size_px * scale * k)}px`;
        wm.style.color = o.watermark.color;
        wm.style.opacity = o.watermark.opacity_pct / 100;
        if (o.watermark.border_w > 0) {
          const b = Math.max(1, o.watermark.border_w * scale * k);
          wm.style.webkitTextStroke = `${b}px #000`;
        } else {
          wm.style.webkitTextStroke = "";
        }
        wm.style.textShadow = o.watermark.shadow ? "1px 2px 3px rgba(0,0,0,0.6)" : "";
      }
    }
    for (const el of [wm, logoPrev]) {
      el.style.setProperty("--wm-edge-top", edgeV(safe.top));
      el.style.setProperty("--wm-edge-bottom", edgeV(safe.bottom));
      el.style.setProperty("--wm-edge-left", edgeH(safe.left));
      el.style.setProperty("--wm-edge-right", edgeH(safe.right));
    }

    const noteEl = $("wm-safezone-note");
    if (noteEl) {
      noteEl.classList.toggle("show", !!wmOn && !!frame?.safe);
    }

    const fastChecked = $("opt-fast").checked;
    const warn = $("fast-warning");
    const willDisable = overlayActive() && fastChecked;
    if (warn) {
      warn.classList.toggle("show", fastChecked);
      if (fastChecked) {
        warn.textContent = willDisable
          ? "⚠️ Đang bật lớp chữ/phụ đề/watermark — chế độ nhanh sẽ TỰ TẮT khi xuất (filter cần re-encode)."
          : "⚠️ Chế độ nhanh giữ nguyên codec video nên điểm cắt có thể lệch theo keyframe. Nếu cần chính xác từng giây, hãy tắt chế độ này.";
      }
    }
    refreshExportButton();
  }
