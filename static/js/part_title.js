// part_title.js — M3: thẻ tiêu đề từng phần (giao diện).
//
// Cơ bản: khối #pt-basic chỉ hiện khi chia ≥ 2 phần (công tắc + mẫu + ảnh
// dùng chung). Nâng cao: nhóm #pt-advanced với đủ tuỳ chọn + BẢNG TỪNG PHẦN
// (tiêu đề sửa được, ảnh riêng từng phần — chọn file hoặc kéo thả vào hàng).
// Lớp CSS #pt-preview-layer hiện thẻ của phần đang chọn trên khung xem
// trước (ảnh nền + chữ + vị trí) — chỉ xem nhanh, bản thật do server dựng.

import { $, formatDuration, pokeAuto, toast } from "./ui.js";
import { state } from "./state.js";
import { partBoundaries } from "./split.js";

// Trạng thái phiên (không lưu localStorage — phụ thuộc audio đang chọn):
// state.ptTitles {index → tiêu đề}, state.ptImages {index → {file, name, url}},
// state.ptSharedImage {file, name}, state.ptSelected (hàng đang chọn).
function ensureState() {
  state.ptTitles ||= {};
  state.ptImages ||= {};
  state.ptSharedImage ||= null;
  state.ptSelected ||= 0;
}

/** Preset đang chia (có ≥ 2 phần) — dùng cho bảng + Cơ bản. */
function splitTarget() {
  const ids = [...state.selectedPresets].filter((x) => x !== "audio_only");
  for (const id of ids) {
    if (partBoundaries(id).length >= 2) return id;
  }
  return null;
}

function ptOn() {
  return ($("opt-pt-enable")?.checked) || false;
}

function enabled() {
  return ptOn() && !!splitTarget();
}

function seconds() {
  return Number($("opt-pt-seconds")?.value || 3);
}

/** Đồng bộ hai công tắc Cơ bản/Nâng cao + hiện/ẩn theo số phần. */
function syncToggle() {
  const on = ptOn();
  if ($("opt-pt-enable-basic")) $("opt-pt-enable-basic").checked = on;
  const parts = splitTarget() ? partBoundaries(splitTarget()).length : 0;
  const show = parts >= 2;
  for (const id of ["pt-basic", "pt-advanced"]) {
    const el = $(id);
    if (el) el.hidden = !show;
  }
  if ($("pt-basic")) $("pt-basic").hidden = !show || state.uiMode === "advanced";
  const opts = $("pt-opts");
  if (opts) opts.hidden = !on;
  const bopts = $("pt-basic-opts");
  if (bopts) bopts.hidden = !on;
  if ($("pt-basic-note")) {
    $("pt-basic-note").textContent =
      `Thẻ hiện ${seconds()} giây đầu mỗi phần. Tuỳ chọn đầy đủ (ảnh riêng, thẻ kết, vị trí…) ở chế độ Nâng cao.`;
  }
  $("pt-color-field").hidden = $("opt-pt-bg")?.value !== "color";
  $("pt-image-field").hidden = $("opt-pt-bg")?.value === "color";
  $("pt-end-opts").hidden = !$("opt-pt-end")?.checked;
  buildTable();
  paintPreviewLayer();
  pokeAuto();
}

/** Dựng/làm mới bảng từng phần (chỉ khi ≥ 2 phần). */
export function buildTable() {
  ensureState();
  const wrap = $("pt-table");
  if (!wrap) return;
  const id = splitTarget();
  const bounds = id ? partBoundaries(id) : [];
  if (!id || bounds.length < 2) {
    wrap.innerHTML = "";
    wrap.hidden = true;
    return;
  }
  wrap.hidden = false;
  const sig = `${id}#${bounds.map((b) => b.start.toFixed(2)).join(",")}`;
  if (wrap.dataset.sig === sig) return;
  wrap.dataset.sig = sig;
  wrap.innerHTML = "";
  bounds.forEach((b, i) => {
    const n = i + 1;
    const row = document.createElement("div");
    row.className = "pt-row";
    row.dataset.index = n;
    const idx = document.createElement("span");
    idx.className = "pt-idx";
    idx.textContent = String(n);
    const range = document.createElement("span");
    range.className = "pt-range";
    range.textContent = `${formatDuration(b.start)} → ${formatDuration(b.end)}`;
    const input = document.createElement("input");
    input.type = "text";
    input.className = "pt-title";
    input.placeholder = "Tiêu đề (bỏ trống = theo mẫu)";
    input.value = state.ptTitles[n] || "";
    input.dataset.index = n;
    input.setAttribute("aria-label", `Tiêu đề của phần ${n}`);
    input.addEventListener("input", () => {
      state.ptTitles[n] = input.value;
      paintPreviewLayer();
      pokeAuto();
    });
    const imgBtn = document.createElement("button");
    imgBtn.type = "button";
    imgBtn.className = "btn btn-ghost pt-img-btn";
    imgBtn.setAttribute("aria-label", `Chọn ảnh riêng cho phần ${n}`);
    const drop = document.createElement("span");
    drop.className = "pt-drop";
    drop.textContent = "Ảnh riêng";
    drop.title = "Chọn hoặc kéo thả ảnh (PNG/JPG/WEBP ≤ 10 MB) vào đây";
    drop.setAttribute("data-index", n);
    drop.addEventListener("click", () => pickImage(n));
    ["dragover", "dragenter"].forEach((ev) =>
      drop.addEventListener(ev, (e) => { e.preventDefault(); drop.classList.add("over"); }));
    ["dragleave", "drop"].forEach((ev) =>
      drop.addEventListener(ev, (e) => { e.preventDefault(); drop.classList.remove("over"); }));
    drop.addEventListener("drop", (e) => {
      const f = e.dataTransfer?.files?.[0];
      if (f) acceptImage(n, f);
    });
    // Chọn hàng → xem trước thẻ của phần đó trên khung preview.
    row.addEventListener("click", (e) => {
      // Bấm vào vùng chọn ảnh giữ nguyên hành vi riêng; bấm ô tiêu đề vẫn
      // chọn hàng (để xem trước) mà không cản việc focus gõ chữ.
      if (e.target.closest(".pt-img-btn, .pt-drop")) return;
      state.ptSelected = n;
      wrap.querySelectorAll(".pt-row").forEach((r) => r.classList.toggle("selected", r === row));
      paintPreviewLayer();
    });
    row.append(idx, range, input, drop);
    wrap.appendChild(row);
    syncRowImage(n);
  });
  if (state.ptSelected > bounds.length) state.ptSelected = 0;
  wrap.querySelectorAll(".pt-row").forEach((r) =>
    r.classList.toggle("selected", Number(r.dataset.index) === state.ptSelected));
}

// Một input file DÙNG CHUNG (bền) cho mọi hàng — bấm "Ảnh riêng" của hàng
// nào thì ghi số phần rồi mở; chọn xong gắn đúng hàng đó.
let pickTarget = 0;

function ensurePicker() {
  if ($("file-pt-pick")) return $("file-pt-pick");
  const input = document.createElement("input");
  input.type = "file";
  input.id = "file-pt-pick";
  input.accept = "image/png,image/jpeg,image/webp";
  input.hidden = true;
  input.addEventListener("change", () => {
    if (input.files?.[0] && pickTarget) acceptImage(pickTarget, input.files[0]);
    input.value = "";
    pickTarget = 0;
  });
  document.body.appendChild(input);
  return input;
}

function pickImage(n) {
  pickTarget = n;
  ensurePicker().click();
}

function acceptImage(n, file) {
  ensureState();
  if (!/^image\/(png|jpe?g|webp)$/.test(file.type || "")) {
    toast("Ảnh thẻ chỉ nhận PNG/JPG/WEBP.", "error");
    return;
  }
  if (file.size > 10 * 1024 * 1024) {
    toast("Ảnh thẻ vượt 10 MB.", "error");
    return;
  }
  const url = URL.createObjectURL(file);
  if (state.ptImages[n]?.url) URL.revokeObjectURL(state.ptImages[n].url);
  state.ptImages[n] = { file, name: file.name, url };
  syncRowImage(n);
  paintPreviewLayer();
  pokeAuto();
}

function syncRowImage(n) {
  const drop = document.querySelector(`.pt-drop[data-index="${n}"]`);
  if (!drop) return;
  const has = !!state.ptImages[n];
  drop.classList.toggle("has", has);
  drop.textContent = has ? state.ptImages[n].name : "Ảnh riêng";
}

/** Ảnh thẻ dùng chung (Nâng cao + Cơ bản dùng chung một file). */
export function setSharedImageFile(file) {
  ensureState();
  if (!/^image\/(png|jpe?g|webp)$/.test(file.type || "")) {
    toast("Ảnh thẻ chỉ nhận PNG/JPG/WEBP.", "error");
    return;
  }
  if (file.size > 10 * 1024 * 1024) {
    toast("Ảnh thẻ vượt 10 MB.", "error");
    return;
  }
  if (state.ptSharedImage?.url) URL.revokeObjectURL(state.ptSharedImage.url);
  state.ptSharedImage = { file, name: file.name, url: URL.createObjectURL(file) };
  const nameEl = $("pt-image-name");
  if (nameEl) {
    nameEl.hidden = false;
    nameEl.textContent = `Đã chọn: ${file.name}`;
  }
  paintPreviewLayer();
  pokeAuto();
}

/** Ảnh thẻ riêng của phần `n` (1-based) — dùng khi mở lại dự án trên web. */
export function setPartImageFile(n, file) {
  ensureState();
  if (state.ptImages[n]?.url) URL.revokeObjectURL(state.ptImages[n].url);
  state.ptImages[n] = { file, name: file.name, url: URL.createObjectURL(file) };
  syncRowImage(n);
  paintPreviewLayer();
}

/** Bỏ mọi ảnh thẻ + tiêu đề riêng (khi mở dự án khác): nhả URL tạm. */
export function clearImages() {
  ensureState();
  for (const v of Object.values(state.ptImages)) URL.revokeObjectURL(v?.url || "");
  if (state.ptSharedImage?.url) URL.revokeObjectURL(state.ptSharedImage.url);
  state.ptImages = {};
  state.ptSharedImage = null;
  state.ptTitles = {};
  const nameEl = $("pt-image-name");
  if (nameEl) {
    nameEl.hidden = true;
    nameEl.textContent = "";
  }
  paintPreviewLayer();
}

/** K5: áp `options.part_title` của dự án/template vào ô điều khiển (mở lại
 *  dự án: trước đây ảnh thẻ và mọi tuỳ chọn thẻ không được điền lại). */
export function applyOptions(pt) {
  pt = pt && typeof pt === "object" ? pt : {};
  const on = !!pt.enabled;
  if ($("opt-pt-enable")) $("opt-pt-enable").checked = on;
  if ($("opt-pt-enable-basic")) $("opt-pt-enable-basic").checked = on;
  if (Number.isFinite(Number(pt.seconds))) $("opt-pt-seconds").value = String(pt.seconds);
  if (Number.isFinite(Number(pt.fade))) $("opt-pt-fade").value = String(pt.fade);
  if ($("pt-seconds-value")) $("pt-seconds-value").textContent = `${seconds()} giây`;
  if ($("pt-fade-value")) $("pt-fade-value").textContent = `${Number($("opt-pt-fade").value).toFixed(1)} giây`;
  const pos = ["top", "middle", "bottom"].includes(pt.position) ? pt.position : "middle";
  $("pt-position")?.querySelectorAll(".seg-btn").forEach((b) => {
    b.classList.toggle("selected", b.dataset.ptpos === pos);
    b.setAttribute("aria-checked", String(b.dataset.ptpos === pos));
  });
  if (typeof pt.text_template === "string" && pt.text_template.trim()) {
    if ($("opt-pt-template")) $("opt-pt-template").value = pt.text_template;
    if ($("opt-pt-template-basic")) $("opt-pt-template-basic").value = pt.text_template;
  }
  const bg = pt.bg && typeof pt.bg === "object" ? pt.bg : {};
  if (["image", "blur_frame", "color"].includes(bg.kind) && $("opt-pt-bg")) $("opt-pt-bg").value = bg.kind;
  if (typeof bg.color === "string" && $("opt-pt-color")) $("opt-pt-color").value = bg.color;
  const end = pt.end_card && typeof pt.end_card === "object" ? pt.end_card : {};
  if ($("opt-pt-end")) $("opt-pt-end").checked = !!end.enabled;
  if (Number.isFinite(Number(end.seconds)) && $("opt-pt-end-seconds")) $("opt-pt-end-seconds").value = String(end.seconds);
  if (typeof end.text === "string" && $("opt-pt-end-text")) $("opt-pt-end-text").value = end.text;
  if (["off", "first_cue"].includes(pt.auto_titles) && $("opt-pt-auto")) $("opt-pt-auto").value = pt.auto_titles;
  state.ptTitles = {};
  for (const p of Array.isArray(pt.per_part) ? pt.per_part : []) {
    if (p && Number.isFinite(p.index) && typeof p.title === "string") state.ptTitles[p.index] = p.title;
  }
  syncToggle();
  buildTable();
  paintPreviewLayer();
}

/** Lớp CSS xem trước thẻ của phần đang chọn trên khung preview. */
export function paintPreviewLayer() {
  const layer = $("pt-preview-layer");
  if (!layer) return;
  const n = state.ptSelected || 0;
  const show = enabled() && n > 0 && splitTarget() && partBoundaries(splitTarget()).length >= n;
  layer.hidden = !show;
  if (!show) return;
  const tpl = ($("opt-pt-template")?.value || "{ten} — Phần {phan}/{tong_phan}").trim();
  const ten = ($("opt-name")?.value || "").trim() || "Tên sản phẩm";
  const total = partBoundaries(splitTarget()).length;
  const title = (state.ptTitles[n] || tpl)
    .replaceAll("{ten}", ten)
    .replaceAll("{phan}", String(n))
    .replaceAll("{tong_phan}", String(total))
    .replaceAll("{tieu_de_phan}", state.ptTitles[n] || "");
  layer.querySelector(".ptpv-text").textContent = title;
  layer.querySelector(".ptpv-text").dataset.pos = $("pt-position")?.querySelector(".selected")?.dataset.ptpos || "middle";
  const bg = layer.querySelector(".ptpv-bg");
  const kind = $("opt-pt-bg")?.value || "image";
  if (kind === "color") {
    bg.style.background = $("opt-pt-color")?.value || "#101418";
    bg.style.backgroundImage = "";
    bg.style.backdropFilter = "";
  } else if (kind === "blur_frame") {
    bg.style.background = "rgba(16,20,24,0.55)";
    bg.style.backgroundImage = "";
    bg.style.backdropFilter = "blur(6px)";
  } else {
    const img = (n >= 2 && state.ptImages[n]?.url) || state.ptSharedImage?.url;
    bg.style.backdropFilter = "";
    if (img) {
      bg.style.background = "";
      bg.style.backgroundImage = `url(${img})`;
      bg.style.backgroundSize = "cover";
      bg.style.backgroundPosition = "center";
    } else {
      bg.style.background = "#101418";
      bg.style.backgroundImage = "";
    }
  }
}

/** Payload options.part_title + thumbnail.per_part cho request xuất/xem thử. */
export function payload() {
  const id = splitTarget();
  const parts = id ? partBoundaries(id).length : 0;
  if (!ptOn() || parts < 2) return null;
  const pos = $("pt-position")?.querySelector(".selected")?.dataset.ptpos || "middle";
  const per_part = [];
  for (let n = 1; n <= parts; n++) {
    const title = (state.ptTitles[n] || "").trim();
    const img = state.ptImages[n];
    if (title || img) {
      per_part.push({ index: n, ...(title ? { title } : {}), ...(img ? { image_ref: `part_image_${n}` } : {}) });
    }
  }
  const endOn = $("opt-pt-end")?.checked;
  return {
    enabled: true,
    seconds: seconds(),
    fade: Number($("opt-pt-fade")?.value || 0.4),
    position: pos,
    text_template: ($("opt-pt-template")?.value || "{ten} — Phần {phan}/{tong_phan}").trim(),
    bg: { kind: $("opt-pt-bg")?.value || "image", color: $("opt-pt-color")?.value || "#101418" },
    end_card: {
      enabled: !!endOn,
      seconds: Number($("opt-pt-end-seconds")?.value || 3),
      text: ($("opt-pt-end-text")?.value || "Xem tiếp Phần {phan_sau}").trim(),
    },
    auto_titles: $("opt-pt-auto")?.value || "off",
    ...(per_part.length ? { per_part } : {}),
  };
}

/** Danh sách ảnh đính kèm request: dùng chung + riêng từng phần. */
export function imageFiles() {
  const files = [];
  if (state.ptSharedImage?.file) files.push(["part_title_image", state.ptSharedImage.name, state.ptSharedImage.file]);
  for (const [n, v] of Object.entries(state.ptImages)) {
    if (v?.file) files.push([`part_image_${n}`, v.name, v.file]);
  }
  return files;
}

function bind() {
  const mirror = (basicId, advId, fn) => {
    $(basicId)?.addEventListener("input", () => { if ($(advId) && $(advId).value !== $(basicId).value) $(advId).value = $(basicId).value; fn?.(); });
    $(advId)?.addEventListener("input", () => { if ($(basicId) && $(basicId).value !== $(advId).value) $(basicId).value = $(advId).value; fn?.(); });
  };
  $("opt-pt-enable")?.addEventListener("change", syncToggle);
  $("opt-pt-enable-basic")?.addEventListener("change", () => {
    $("opt-pt-enable").checked = $("opt-pt-enable-basic").checked;
    syncToggle();
  });
  mirror("opt-pt-template-basic", "opt-pt-template", () => { paintPreviewLayer(); pokeAuto(); });
  $("opt-pt-seconds")?.addEventListener("input", () => {
    $("pt-seconds-value").textContent = `${seconds()} giây`;
    syncToggle();
  });
  $("opt-pt-fade")?.addEventListener("input", () => {
    $("pt-fade-value").textContent = `${Number($("opt-pt-fade").value).toFixed(1)} giây`;
  });
  $("opt-pt-bg")?.addEventListener("change", syncToggle);
  $("opt-pt-color")?.addEventListener("input", paintPreviewLayer);
  $("opt-pt-end")?.addEventListener("change", syncToggle);
  $("opt-pt-end-seconds")?.addEventListener("input", () => {
    $("pt-end-seconds-value").textContent = `${Number($("opt-pt-end-seconds").value)} giây`;
  });
  $("opt-pt-auto")?.addEventListener("change", pokeAuto);
  $("opt-pt-thumb")?.addEventListener("change", pokeAuto);
  $("pt-position")?.addEventListener("click", (e) => {
    const btn = e.target.closest("[data-ptpos]");
    if (!btn) return;
    $("pt-position").querySelectorAll(".seg-btn").forEach((b) => b.classList.toggle("selected", b === btn));
    $("pt-position").querySelectorAll(".seg-btn").forEach((b) => b.setAttribute("aria-checked", String(b === btn)));
    paintPreviewLayer();
    pokeAuto();
  });
  // Ảnh dùng chung (Nâng cao + Cơ bản dùng chung một file).
  $("file-pt-image")?.addEventListener("change", (e) => {
    if (e.target.files?.[0]) setSharedImageFile(e.target.files[0]);
  });
  $("file-pt-image-basic")?.addEventListener("change", (e) => {
    if (e.target.files?.[0]) setSharedImageFile(e.target.files[0]);
  });
  // Làm mới khi kế hoạch chia đổi / đổi preset / đổi chế độ.
  document.addEventListener("rvm:split-plan", syncToggle);
  // Đổi chế độ Cơ bản ↔ Nâng cao: hiện/ẩn khối Cơ bản theo đúng chế độ
  // (data-mode trên <html> đổi qua setHtmlMode, không phát sự kiện riêng).
  new MutationObserver(() => syncToggle()).observe(document.documentElement, {
    attributeFilter: ["data-mode"],
  });
  document.addEventListener("change", (e) => {
    if (e.target?.id === "opt-preview-preset") syncToggle();
  });
}

export function initPartTitle() {
  ensureState();
  bind();
  syncToggle();
}
