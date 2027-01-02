// templates.js — Template kênh (C2): bộ sưu tập, áp, lưu, xoá.

import { $, autoPlanNow, fetchRetry, toast } from "./ui.js";
import { saveSettingsNow, state } from "./state.js";
import { syncSplitControls } from "./split.js";
import { refreshOptionUI } from "./mix.js";
import { renderCaptionPreview, renderCreditRows, setLogoFile } from "./post.js";
import { updateOverlayPreview } from "./fonts.js";
import { applyOptions as applyPartTitleOptions } from "./part_title.js";
  // ======================================================= C2: Template kênh
  // Template = TOÀN BỘ tuỳ chọn không phải file (presets, khung, chữ, phụ đề,
  // watermark, visualizer, tiến độ, âm lượng/fade, nhạc nền, chất lượng, mẫu
  // đặt tên) + logo/font upload. Lưu ở server: templates/<slug>/template.json.
  // Slug phải khớp quy tắc của server (templates::sanitize_slug). Chữ D gạch
  // Đ/đ (U+0110/U+0111) KHÔNG tách được bằng NFD nên phải đổi tay ngay sau khi
  // bỏ dấu — nếu không nó thành "-" và "Kênh Radio Đêm" ra "kenh-radio-em".
  function sanitizeSlugCtpl(name) {
    const s = name.normalize("NFD").replace(/[\u0300-\u036f]/g, "")
      .replace(/Đ/g, "D").replace(/đ/g, "d").toLowerCase()
      .replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 64).replace(/-+$/g, "");
    return s || "template";
  }
  function ctplExists(slug) {
    return [...$("ctpl-select").options].some((o) => o.value === slug);
  }
  export function downloadBlob(blob, filename) {
    const a = document.createElement("a");
    a.href = URL.createObjectURL(blob);
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(a.href), 1500);
  }

  export async function loadChannelTemplates(selectSlug) {
    const sel = $("ctpl-select");
    const cur = selectSlug || state.ctplSlug || sel.value;
    try {
      const d = await fetchRetry("/api/templates");
      const list = d.templates || [];
      sel.innerHTML = '<option value="">— Chọn template kênh để áp dụng —</option>';
      for (const t of list) {
        const o = document.createElement("option");
        o.value = t.slug;
        o.textContent = `${t.name} (${t.slug})${t.has_logo ? " · logo" : ""}${t.has_font ? " · font" : ""}`;
        sel.appendChild(o);
      }
      const found = list.find((t) => t.slug === cur);
      sel.value = found ? found.slug : "";
      state.ctplSlug = found ? found.slug : null;
      state.ctplName = found ? found.name : null;
      // Dữ liệu sai trong thư mục template → server bỏ qua và báo ở đây.
      for (const w of d.warnings || []) toast(w, "err", 7000);
    } catch {
      toast("Không tải được danh sách template kênh.", "err");
    }
  }

  function segSelect(rowId, attr, value) {
    const row = $(rowId);
    if (!row || value == null) return;
    row.querySelectorAll(".seg-btn").forEach((b) => b.classList.toggle("selected", b.dataset[attr] === String(value)));
  }
  function setRange(id, v) {
    const el = $(id);
    if (el && v != null && Number.isFinite(Number(v))) el.value = String(v);
  }
  function setHex(pickerId, hexId, v) {
    if (typeof v !== "string" || !/^#[0-9a-fA-F]{6}$/.test(v)) return;
    $(pickerId).value = v.toUpperCase();
    if (hexId && $(hexId)) $(hexId).value = v.toUpperCase();
  }

  // Font chia sẻ giữa chữ overlay và watermark: upload (id) hoặc font hệ thống.
  function applyFontChoice(fc) {
    state.fontPick = null;
    $("txt-font-badge").hidden = true;
    $("txt-font").value = "";
    if (!fc) return;
    if (fc.kind === "upload" && typeof fc.id === "string" && fc.id) {
      state.fontPick = fc.id;
      const badge = $("txt-font-badge");
      badge.hidden = false;
      badge.textContent = `✓ ${fc.id} (font của template)`;
    } else if (fc.kind === "system" && typeof fc.family === "string") {
      $("txt-font").value = fc.family;
    }
  }

  // Điền lại TOÀN BỘ tuỳ chọn (JobOptions của server) vào các ô điều khiển —
  // không đụng file video/audio/srt/nhạc nền/điểm cắt tay đã chọn.
  export function applyOptionsToControls(o) {
    o = o && typeof o === "object" ? o : {};
    const audio = o.audio && typeof o.audio === "object" ? o.audio : {};
    // 0.8: các tuỳ chọn ngoài audio (encoder, chế độ ghép, tên sản phẩm).
    if (typeof o.encoder === "string" && $("opt-encoder")) $("opt-encoder").value = o.encoder;
    if (["flac", "wav", "aac"].includes(o.audio_intermediate) && $("opt-audio-intermediate")) $("opt-audio-intermediate").value = o.audio_intermediate;
    if (typeof o.merge_mode === "string") $("opt-merge-mode").value = o.merge_mode;
    if (typeof o.merge_names === "string") $("opt-merge-names").value = o.merge_names;
    if (typeof o.output_name === "string") $("opt-name").value = o.output_name;
    setRange("opt-volume", audio.volume ?? o.volume);
    setRange("opt-fade", audio.fade_out ?? o.fade_out);
    $("opt-fast").checked = !!(audio.fast_mode ?? o.fast_mode);
    const quality = audio.quality || o.quality;
    if (["balanced", "high", "fast"].includes(quality)) $("opt-quality").value = quality;
    if (["cover", "pad", "blur"].includes(o.fit_mode)) state.fitMode = o.fit_mode;
    segSelect("fit-row", "fit", state.fitMode);
    // K5: thẻ tiêu đề từng phần (bật, mẫu, nền, thẻ kết, tiêu đề riêng).
    applyPartTitleOptions(o.part_title);
    setRange("opt-xfade", o.xfade_duration);
    if (["fade", "smoothleft", "circleopen", "dissolve"].includes(o.xfade_transition)) $("opt-transition").value = o.xfade_transition;
    setRange("opt-loop-crossfade", o.loop_crossfade_sec);
    // Preset: chỉ nhận id đang có trong danh sách; preset "custom" mang W×H riêng.
    const known = new Set(state.presets.map((p) => p.id));
    const ids = [];
    for (const p of Array.isArray(o.presets) ? o.presets : []) {
      if (!p || typeof p.id !== "string") continue;
      if (known.size && !known.has(p.id)) continue;
      if (!ids.includes(p.id)) ids.push(p.id);
      if (p.id === "custom") {
        setRange("custom-w", p.custom_width);
        setRange("custom-h", p.custom_height);
      }
    }
    if (ids.length) state.selectedPresets = new Set(ids);
    // K2: dự án/template có thể chốt sẵn giới hạn cho từng preset — áp như
    // lựa chọn có hiệu lực cho đúng preset đó (người dùng chỉnh lại ở bảng
    // "Giới hạn nền tảng" sẽ thắng). Thiếu trường = dùng cài đặt của người dùng.
    state.limitOverrides = {};
    for (const p of Array.isArray(o.presets) ? o.presets : []) {
      if (p && typeof p.id === "string" && Number.isFinite(p.max_duration_sec)) {
        state.limitOverrides[p.id] = Math.max(0, Math.min(86400, Math.round(p.max_duration_sec)));
      }
    }
    $("opt-name-strip").checked = !!o.output_name_strip;
    $("opt-name-pattern").value = typeof o.output_pattern === "string" ? o.output_pattern : "";
    const m = o.mix && typeof o.mix === "object" ? o.mix : {};
    setRange("opt-bgm-volume", m.bgm_volume ?? 15);
    $("opt-ducking").checked = !!m.ducking;
    setRange("opt-duck-threshold", m.duck_threshold_db ?? -26);
    setRange("opt-duck-ratio", m.duck_ratio ?? 6);
    setRange("opt-duck-attack", m.duck_attack_ms ?? 20);
    setRange("opt-duck-release", m.duck_release_ms ?? 400);
    $("opt-loudnorm").checked = !!m.loudnorm;
    setRange("opt-loudnorm-i", m.loudnorm_i ?? -14);
    $("opt-loudnorm-precise").checked = !!m.loudnorm_precise;
    // Chữ overlay
    const t = o.text && typeof o.text === "object" ? o.text : {};
    $("txt-enable").checked = !!t.enabled;
    $("txt-content").value = typeof t.content === "string" ? t.content : "";
    const w = o.watermark && typeof o.watermark === "object" ? o.watermark : {};
    applyFontChoice(t.font && t.font.kind !== "default" ? t.font : w.font);
    setRange("txt-size", t.size_px);
    setHex("txt-color", "txt-color-hex", t.color);
    setRange("txt-border", t.border_w);
    setHex("txt-border-color", "txt-border-color-hex", t.border_color);
    segSelect("txt-position", "pos", t.position || "bottom");
    $("txt-start").value = t.start_sec != null ? t.start_sec : "";
    $("txt-end").value = t.end_sec != null ? t.end_sec : "";
    $("txt-box-enable").checked = !!t.box_color;
    $("txt-box-pair").hidden = !t.box_color;
    if (typeof t.box_color === "string") $("txt-box-color").value = t.box_color;
    setRange("txt-box-opacity", t.box_opacity);
    setRange("txt-box-padding", t.box_padding);
    $("txt-shadow-enable").checked = t.shadow_offset != null;
    $("txt-shadow-pair").hidden = t.shadow_offset == null;
    setRange("txt-shadow-offset", t.shadow_offset);
    if (typeof t.shadow_color === "string") $("txt-shadow-color").value = t.shadow_color;
    setRange("txt-spacing", t.letter_spacing);
    $("txt-uppercase").checked = !!t.uppercase;
    state.tplAccent = t.accent_layer || null;
    // Phụ đề
    const sub = o.subtitle && typeof o.subtitle === "object" ? o.subtitle : {};
    state.subSource = sub.auto === false ? "file" : "auto";
    segSelect("sub-source-row", "subsrc", state.subSource);
    $("sub-file-field").style.display = state.subSource === "file" ? "" : "none";
    $("sub-auto-note").style.display = state.subSource === "auto" ? "" : "none";
    $("sub-enable").checked = !!sub.enabled;
    if (sub.asr_engine === "online") $("sub-asr-engine").value = "online";
    if (typeof sub.asr_model === "string") $("sub-asr-model").value = sub.asr_model;
    if (typeof sub.asr_lang === "string") $("sub-asr-lang").value = sub.asr_lang;
    $("sub-karaoke").checked = !!sub.karaoke;
    // F4: đăng bài — ảnh bìa + caption + ghi công.
    const th = o.thumbnail && typeof o.thumbnail === "object" ? o.thumbnail : {};
    $("th-enable").checked = !!th.enabled;
    $("th-at").value = th.at_sec ?? "";
    $("th-title").value = th.title || "";
    setRange("th-size", th.font_size);
    setHex("th-color", "th-color-hex", th.color);
    setHex("th-outline", "th-outline-hex", th.outline_color);
    if (th.position) segSelect("th-pos-row", "pos", th.position);
    const cp = o.caption && typeof o.caption === "object" ? o.caption : {};
    if (typeof cp.platform === "string") $("cap-platform").value = cp.platform;
    $("cap-title").value = cp.title || "";
    $("cap-desc").value = cp.description || "";
    $("cap-tags").value = cp.hashtags || "";
    $("cap-common").value = cp.common_hashtags || "";
    state.credits = Array.isArray(o.credits)
      ? o.credits.filter((c) => c && typeof c.audio_index === "number").map((c) => ({ ...c }))
      : [];
    state.creditBgm = (Array.isArray(o.credits) && o.credits.find((c) => c && c.bgm)) || null;
    renderCreditRows();
    renderCaptionPreview();
    if (typeof sub.karaoke_read_color === "string") $("sub-karaoke-read").value = sub.karaoke_read_color;
    if (typeof sub.karaoke_unread_color === "string") $("sub-karaoke-unread").value = sub.karaoke_unread_color;
    setRange("sub-size", sub.font_size);
    setHex("sub-color", "sub-color-hex", sub.color);
    if (sub.font && sub.font.kind === "system" && typeof sub.font.family === "string") $("sub-font").value = sub.font.family;
    // Watermark
    $("wm-enable").checked = !!w.enabled;
    const kind = w.kind === "logo" ? "logo" : "text";
    segSelect("wm-kind", "kind", kind);
    $("wm-name-row").style.display = kind === "logo" ? "none" : "";
    $("wm-logo-row").style.display = kind === "logo" ? "" : "none";
    $("wm-size-row").style.display = kind === "logo" ? "none" : "";
    $("wm-logo-scale-row").style.display = kind === "logo" ? "" : "none";
    $("wm-name").value = typeof w.channel_name === "string" ? w.channel_name : "";
    setRange("wm-size", w.size_px);
    setHex("wm-color", "wm-color-hex", w.color);
    setRange("wm-border", w.border_w);
    $("wm-shadow").checked = !!w.shadow;
    setRange("wm-opacity", w.opacity_pct);
    setRange("wm-margin", w.margin_px);
    if (typeof w.position === "string") $("wm-position").value = w.position;
    setRange("wm-logo-scale", w.logo_scale_pct);
    $("wm-moving").checked = !!w.moving;
    setRange("wm-move-every", w.move_every_sec);
    // Visualizer + thanh tiến độ
    const v = o.visuals && typeof o.visuals === "object" ? o.visuals : {};
    if (typeof v.visualizer === "string") $("opt-viz").value = v.visualizer;
    if (typeof v.visualizer_position === "string") $("opt-viz-position").value = v.visualizer_position;
    setRange("opt-viz-height", v.visualizer_height_pct);
    if (typeof v.visualizer_color === "string") $("opt-viz-color").value = v.visualizer_color;
    setRange("opt-viz-opacity", v.visualizer_opacity_pct);
    $("opt-progress").checked = !!v.progress_bar;
    if (typeof v.progress_color === "string") $("opt-progress-color").value = v.progress_color;
    // Chia phần + nhãn
    const sp = o.split && typeof o.split === "object" ? o.split : {};
    if (sp.mode === "cut" || sp.mode === "split") state.splitMode = sp.mode;
    // K3: chiến lược chia + số phút mục tiêu cũng là một phần của dự án /
    // template — không khôi phục thì bản lưu target_minutes/none mở ra sẽ
    // chạy theo state cũ trong localStorage.
    if (["platform_max", "recommended", "target_minutes", "none"].includes(sp.strategy)) {
      state.splitStrategy = sp.strategy;
    }
    state.splitTargetMinutes = Number.isFinite(sp.target_minutes)
      ? Math.min(600, Math.max(1, Math.round(sp.target_minutes)))
      : null;
    if (["top", "middle", "bottom"].includes(sp.label_position)) state.labelPosition = sp.label_position;
    segSelect("split-mode", "split", state.splitMode);
    segSelect("label-position", "lpos", state.labelPosition);
    $("opt-label-enable").checked = !!sp.label_enabled;
    setRange("opt-label-size", sp.label_size_px);
    if (typeof sp.label_color === "string") $("opt-label-color").value = sp.label_color;
    syncSplitControls();
    pokeAuto("applied");
  }

  import { pokeAuto } from "./ui.js";
  import { captionFromTemplate } from "./auto.js";
  function autoFill(name) { // tự điền watermark / tiêu đề + hashtag từ Template kênh khi ô còn trống
    if (!name) return;
    const c = captionFromTemplate(name);
    if (!$("wm-name").value.trim()) $("wm-name").value = name;
    if (c && !$("cap-title").value.trim()) $("cap-title").value = c.title;
    if (c && !$("cap-common").value.trim()) $("cap-common").value = c.tags;
  }
  async function applyChannelTemplate(slug) {
    const enc = encodeURIComponent(slug);
    try {
      const res = await fetch(`/api/templates/${enc}`);
      const d = await res.json();
      if (!res.ok) throw new Error(d.error || `HTTP ${res.status}`);
      applyOptionsToControls(d.options);
      refreshOptionUI();
      saveSettingsNow();
      state.ctplSlug = d.slug;
      state.ctplName = d.name;
      $("ctpl-select").value = d.slug;
      if (d.has_logo) {
        const r = await fetch(`/api/templates/${enc}/logo`);
        if (r.ok) {
          const b = await r.blob();
          setLogoFile(new File([b], "logo.png", { type: b.type || "image/png" }), `logo.png (logo của template "${d.name}")`);
        }
      }
      if (d.has_font && d.font_name) {
        const r = await fetch(`/api/templates/${enc}/font`);
        if (r.ok) {
          const b = await r.blob();
          const f = new File([b], d.font_name, { type: "application/octet-stream" });
          state.fontUploads.set(d.font_name, f);
          state.fontPick = d.font_name;
          const badge = $("txt-font-badge");
          badge.hidden = false;
          badge.textContent = `✓ ${d.font_name} (font của template "${d.name}")`;
          updateOverlayPreview();
        }
      }
      if (d.options && d.options.watermark && d.options.watermark.enabled && d.options.watermark.kind === "logo" && !d.has_logo) {
        toast("Template dùng watermark logo nhưng không kèm file logo — hãy chọn file logo ở tab Watermark.", "info", 6000);
      }
      autoFill(d.name);
      pokeAuto("applied");
      toast(`Đã áp dụng template "${d.name}".`, "ok");
    } catch (e) {
      toast(`Không áp dụng được template: ${e.message}`, "err");
    }
  }

  // Options gửi lên server khi lưu template: như khi xuất (autoPlanNow() — cùng
  // nguồn với thẻ "Tóm tắt tự động") nhưng bỏ "Tên sản phẩm", trim theo file và
  // điểm cắt tay (phụ thuộc file đã chọn).
  function buildTemplateOptions() {
    const o = autoPlanNow().options;
    delete o.output_name;
    delete o.audio_trim;
    if (o.split) delete o.split.cuts;
    return o;
  }
  function templateFormData(slug, name, options) {
    const form = new FormData();
    form.append("template", JSON.stringify({ version: 1, name, slug, options }));
    if (state.logoFile) form.append("logo", state.logoFile, state.logoFile.name);
    const font = state.fontPick && state.fontUploads.get(state.fontPick);
    if (font) form.append("font", font, state.fontPick);
    return form;
  }
  async function putChannelTemplate(slug, name, options) {
    const res = await fetch(`/api/templates/${encodeURIComponent(slug)}`, { method: "PUT", body: templateFormData(slug, name, options) });
    const d = await res.json().catch(() => ({}));
    if (!res.ok) throw new Error(d.error || `HTTP ${res.status}`);
    state.ctplSlug = d.slug;
    state.ctplName = d.name;
    await loadChannelTemplates(d.slug);
    return d;
  }

  $("ctpl-select").addEventListener("change", (e) => {
    const slug = e.target.value;
    if (!slug) { state.ctplSlug = null; state.ctplName = null; return; }
    applyChannelTemplate(slug);
  });
  $("btn-ctpl-save").addEventListener("click", async () => {
    const name = (window.prompt("Tên template kênh (mới):") || "").trim();
    if (!name) return;
    const slug = sanitizeSlugCtpl(name);
    if (ctplExists(slug) && !window.confirm(`Template "${slug}" đã có — ghi đè?`)) return;
    try {
      const d = await putChannelTemplate(slug, name, buildTemplateOptions());
      toast(`Đã lưu template mới "${d.name}".`, "ok");
    } catch (e) {
      toast(`Không lưu được template: ${e.message}`, "err", 6000);
    }
  });
  $("btn-ctpl-update").addEventListener("click", async () => {
    if (!state.ctplSlug) { toast("Chọn một template trong danh sách trước khi bấm Cập nhật.", "err"); return; }
    if (!window.confirm(`Cập nhật template "${state.ctplName || state.ctplSlug}" theo tuỳ chọn hiện tại?`)) return;
    try {
      const d = await putChannelTemplate(state.ctplSlug, state.ctplName || state.ctplSlug, buildTemplateOptions());
      toast(`Đã cập nhật template "${d.name}".`, "ok");
    } catch (e) {
      toast(`Không cập nhật được template: ${e.message}`, "err", 6000);
    }
  });
  $("btn-ctpl-delete").addEventListener("click", async () => {
    if (!state.ctplSlug) { toast("Chọn một template trong danh sách trước khi xoá.", "err"); return; }
    if (!window.confirm(`Xoá template "${state.ctplName || state.ctplSlug}"?`)) return;
    try {
      const res = await fetch(`/api/templates/${encodeURIComponent(state.ctplSlug)}`, { method: "DELETE" });
      const d = await res.json().catch(() => ({}));
      if (!res.ok) throw new Error(d.error || `HTTP ${res.status}`);
      state.ctplSlug = null;
      state.ctplName = null;
      await loadChannelTemplates();
      toast(`Đã xoá template "${d.slug}".`, "ok");
    } catch (e) {
      toast(`Không xoá được template: ${e.message}`, "err");
    }
  });
  $("btn-ctpl-export").addEventListener("click", async () => {
    if (!state.ctplSlug) { toast("Chọn một template trong danh sách trước khi xuất JSON.", "err"); return; }
    try {
      const res = await fetch(`/api/templates/${encodeURIComponent(state.ctplSlug)}`);
      const d = await res.json();
      if (!res.ok) throw new Error(d.error || `HTTP ${res.status}`);
      // Dạng đúng để "Nhập JSON" lại: version + name + slug + options (không kèm file logo/font).
      const out = { version: d.version, name: d.name, slug: d.slug, options: d.options };
      downloadBlob(new Blob([JSON.stringify(out, null, 2)], { type: "application/json" }), `${d.slug}.json`);
      toast(`Đã xuất ${d.slug}.json (logo/font không nằm trong JSON — áp dụng trong app mới có đủ file).`, "info", 6000);
    } catch (e) {
      toast(`Không xuất được JSON: ${e.message}`, "err");
    }
  });
  $("btn-ctpl-import").addEventListener("click", () => $("file-ctpl-import").click());
  $("file-ctpl-import").addEventListener("change", async (e) => {
    const file = e.target.files[0];
    e.target.value = "";
    if (!file) return;
    let payload;
    try {
      payload = JSON.parse(await file.text());
    } catch (err) {
      toast(`File JSON không đọc được: ${err.message}`, "err", 6000);
      return;
    }
    if (!payload || typeof payload.options !== "object" || payload.options === null) {
      toast("JSON không hợp lệ: thiếu trường \"options\".", "err", 6000);
      return;
    }
    const name = typeof payload.name === "string" && payload.name.trim() ? payload.name.trim() : file.name.replace(/\.json$/i, "");
    const slug = sanitizeSlugCtpl(typeof payload.slug === "string" && payload.slug ? payload.slug : name);
    if (ctplExists(slug) && !window.confirm(`Template "${slug}" đã có — ghi đè bằng file JSON?`)) return;
    try {
      const d = await putChannelTemplate(slug, name, payload.options);
      toast(`Đã nhập template "${d.name}".`, "ok");
      await applyChannelTemplate(d.slug);
    } catch (err) {
      toast(`Không nhập được template: ${err.message}`, "err", 7000);
    }
  });
