// auto_controls.js — các ô riêng của chế độ Cơ bản (tiền tố auto-): ô soa gương
// của ô gốc hoặc ô chọn gọn thay cho nhóm ô chi tiết. Giá trị luôn ghi vào Ô GỐC.
import { $, pokeAuto } from "./ui.js";
import { state, saveSettingsNow, defaultControlValue } from "./state.js";
import { COMMON_PRESETS, soundFxApply, soundFxId, SOUND_FX_CUSTOM } from "./auto.js";
import { TEMPLATES_LIST, applyTemplate, updateOverlayPreview } from "./fonts.js";
import { syncVizControls, paintSlider } from "./overlay.js";

  const STYLE_CONTROLS = [
    "txt-font", "txt-size", "txt-color", "txt-color-hex", "txt-border", "txt-border-color", "txt-border-color-hex",
    "txt-box-enable", "txt-box-color", "txt-box-opacity", "txt-box-padding", "txt-shadow-enable", "txt-shadow-color",
    "txt-shadow-offset", "txt-spacing", "txt-uppercase",
  ];

  // "Kiểu mặc định": trả các ô kiểu chữ về mặc định gốc (xoá chọn mẫu trong thư viện).
  function resetTextStyle() {
    for (const id of STYLE_CONTROLS) {
      const el = $(id), v = defaultControlValue(id);
      if (!el || v === undefined) continue;
      if (el.type === "checkbox") el.checked = !!v;
      else el.value = v;
    }
    state.tplId = null;
    state.tplAccent = null;
    $("txt-box-pair").hidden = true;
    $("txt-shadow-pair").hidden = true;
    $("txt-size-value").textContent = $("txt-size").value;
    $("txt-border-value").textContent = $("txt-border").value;
    $("txt-spacing-value").textContent = $("txt-spacing").value;
    const picked = document.querySelector("#tpl-grid .tpl-card.selected");
    if (picked) picked.classList.remove("selected");
    updateOverlayPreview();
    pokeAuto("style");
  }

  // Màu hiệu ứng lấy từ màu nhấn của Template kênh (khi người dùng chưa tự chọn màu).
  function paintAccent() {
    if (!state.tplAccent || state.autoLocks.has("vizcolor")) return;
    if ($("opt-viz-color").value !== state.tplAccent) $("opt-viz-color").value = state.tplAccent;
    if ($("opt-progress-color").value !== state.tplAccent) $("opt-progress-color").value = state.tplAccent;
  }

  // Cơ bản: 4 thẻ hay dùng + các thẻ đang chọn; thẻ còn lại nằm sau "Thêm nền tảng".
  function layoutPresets() {
    const main = $("preset-grid"), more = $("auto-more-list");
    const chips = [...document.querySelectorAll("#preset-grid .preset-chip, #auto-more-list .preset-chip")];
    if (state.uiMode === "advanced") {
      for (const c of chips) main.appendChild(c);
      more.hidden = true;
      return;
    }
    const key = (id) => {
      const i = COMMON_PRESETS.indexOf(id);
      return i < 0 ? COMMON_PRESETS.length : i;
    };
    const inMain = chips.filter((c) => COMMON_PRESETS.includes(c.dataset.id) || state.selectedPresets.has(c.dataset.id));
    inMain.sort((a, b) => key(a.dataset.id) - key(b.dataset.id));
    const rest = chips.filter((c) => !inMain.includes(c));
    for (const c of inMain) main.appendChild(c);
    for (const c of rest) more.appendChild(c);
    $("auto-more-wrap").hidden = !rest.length;
    if (!rest.length) more.hidden = true;
  }

  /** Đưa ô auto-* về đúng giá trị của ô gốc (gọi mỗi khi đầu vào đổi). */
  export function syncMirrors() {
    $("auto-bgm-field").hidden = !state.bgmFile;
    const bgm = $("auto-bgm-volume"), vol = $("opt-bgm-volume").value;
    if (bgm.value !== vol) bgm.value = vol;
    paintSlider(bgm);
    $("auto-bgm-value").textContent = `${vol}%`;
    const fx = $("auto-sound-fx");
    const id = soundFxId($("opt-viz").value, $("opt-progress").checked);
    const custom = id === SOUND_FX_CUSTOM;
    let opt = fx.querySelector('option[value="custom"]');
    if (custom && !opt) {
      opt = new Option("Chi tiết từ Nâng cao", "custom");
      fx.appendChild(opt);
    }
    if (!custom && opt) opt.remove();
    fx.value = custom ? SOUND_FX_CUSTOM : id;
    fx.title = custom
      ? `Đang dùng hiệu ứng đặt chi tiết ở Nâng cao: ${$("opt-viz").selectedOptions[0]?.textContent || ""}${$("opt-progress").checked ? " + thanh tiến độ" : ""}`
      : "Sóng / thanh chạy theo nhạc";
    if (custom) opt.textContent = `Chi tiết từ Nâng cao: ${$("opt-viz").selectedOptions[0]?.textContent || ""}${$("opt-progress").checked ? " + thanh tiến độ" : ""}`;
    const style = $("auto-txt-style");
    if (style.value !== (state.tplId || "")) style.value = state.tplId || "";
    layoutPresets();
  }

  export function initAutoControls() {
    // Kiểu chữ: 12 mẫu của thư viện, gọn trong 1 ô chọn.
    const style = $("auto-txt-style");
    style.innerHTML = '<option value="">— Kiểu mặc định —</option>'
      + TEMPLATES_LIST().map((t) => `<option value="${t.id}">${t.name}</option>`).join("");
    style.addEventListener("change", () => {
      if (style.value) applyTemplate(style.value);
      else resetTextStyle();
    });
    // Hiệu ứng âm thanh: 1 ô chọn thay 7 ô chi tiết.
    const fx = $("auto-sound-fx");
    fx.addEventListener("change", () => {
      const a = soundFxApply(fx.value);
      if (!a) return;
      $("opt-viz").value = a.visualizer;
      $("opt-progress").checked = a.progress;
      syncVizControls();
      paintAccent();
      pokeAuto("fx");
    });
    // Âm lượng nhạc nền: ô soi gương của opt-bgm-volume. Chỉ phản ứng thao tác
    // người dùng — refreshOptionUI() phát sự kiện input tổng hợp lên mọi slider,
    // không được coi là người dùng kéo ô so gương rồi chép giá trị cũ ngược lại.
    $("auto-bgm-volume").addEventListener("input", (e) => {
      if (!e.isTrusted) return;
      $("opt-bgm-volume").value = $("auto-bgm-volume").value;
      $("opt-bgm-volume").dispatchEvent(new Event("input"));
      $("opt-bgm-volume").dispatchEvent(new Event("change"));
    });
    $("auto-sub-style").addEventListener("change", saveSettingsNow);
    $("auto-more").addEventListener("click", () => {
      const list = $("auto-more-list");
      list.hidden = !list.hidden;
      $("auto-more").setAttribute("aria-expanded", String(!list.hidden));
    });
    $("auto-sub-auto").addEventListener("click", () => {
      const b = document.querySelector('#sub-source-row [data-subsrc="auto"]');
      if (b) b.click();
    });
    syncMirrors();
  }
