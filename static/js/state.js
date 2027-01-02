// state.js — Trạng thái ứng dụng (state) + lưu/nạp/đặt lại cấu hình qua localStorage (M3).

import { $, pokeAuto, syncSegAria, toast } from "./ui.js";
import { syncSplitControls } from "./split.js";
import { refreshOptionUI } from "./mix.js";
import { segValue } from "./overlay.js";
import { sanitizeLocks } from "./auto.js";
  export const state = {
    clips: [],
    // F4: ghi công theo file audio (thứ tự) + BGM riêng; cảnh báo giấy phép.
    credits: [],
    creditBgm: null,
    captionPlatforms: [],
    audioFiles: [],
    audioDuration: 0,
    subSource: "auto",
    selectedPresets: new Set(),
    presets: [],
    // K2: lựa chọn giới hạn nền tảng (từ /api/preset-limits) + giới hạn đã
    // chốt trong dự án/template đang mở (thắng cài đặt người dùng).
    presetLimits: {},
    limitOverrides: {},
    fitMode: "cover",
    busy: false,
    jobId: null,
    jobIds: [],
    pollTimer: null,
    subFile: null,
    logoFile: null,
    tplId: null,
    tplAccent: null,
    logoURL: null,
    fontUploads: new Map(),
    // C2: font upload đang được chọn (từ ô upload hoặc từ template kênh), nhạc nền, template đang chọn.
    fontPick: null,
    bgmFile: null,
    ctplSlug: null,
    ctplName: null,
    fonts: [],
    // B2: chế độ khi audio dài hơn giới hạn preset ("cut" | "split"), vị trí
    // nhãn "Phần i/n", và điểm cắt kéo tay theo preset id (chỉ giữ khi độ
    // dài audio còn nguyên — đổi audio thì điểm tay không còn nghĩa gì).
    splitMode: "cut",
    labelPosition: "top",
    manualCuts: {},
    // K3: chiến lược chia phần + số phút mục tiêu (target_minutes).
    splitStrategy: "platform_max",
    splitTargetMinutes: null,
    // B4: ghi chú từ server (crossfade bị tắt/giảm vì chuỗi ngắn…) đã toast — mỗi ghi chú một lần.
    shownNotes: new Set(),
    // C3: encoder server dò được (GET /api/encoders) + job đang chạy là bản xem thử.
    encoders: [],
    jobIsPreview: false,
    // Giao diện hai chế độ: "basic" | "advanced"; quy tắc bị người dùng chỉnh tay (không tự ghi đè);
    // đã xuất thành công lần đầu (thu gọn giới thiệu); kho video đang mở hết ở Cơ bản.
    uiMode: "basic",
    autoLocks: new Set(),
    introDone: false,
    showAllLib: false,
    fastWanted: false,
  };

  // ======================================================= M3: nhớ cấu hình (localStorage)
  // Lưu MỌI tuỳ chọn không phải file: preset, chế độ khung, chữ overlay,
  // phụ đề, watermark, âm lượng/fade/xfade, visualizer, chất lượng, tên
  // sản phẩm + bỏ dấu. File upload (video/audio/srt/logo/font) KHÔNG lưu.
  /** sản phẩm + bỏ dấu. File upload (video/audio/srt/logo/font) KHÔNG lưu. */
  export const SETTINGS_KEY = "rvm-settings";
  const SETTINGS_VERSION = 2;
  // Điều khiển mặc định theo HTML — dùng cho "Đặt lại mặc định" (clone từ
  // DOM lúc mới tải để luôn đúng nguồn sự thật, kể cả khi HTML đổi sau này).
  let DEFAULT_CONTROL_SNAPSHOT = null;

  function settingsControlIds() {
    return [
      // Nguồn / khung / tên
      "opt-volume", "opt-fade", "opt-fast", "opt-quality", "opt-encoder", "opt-audio-intermediate", "opt-xfade", "opt-transition",
      // C4: chế độ ghép + bảng đặt tên theo file nguồn.
      "opt-merge-mode", "opt-merge-names",
      // B4: crossfade điểm nối khi lặp (giây, 0 = tắt)
      "opt-loop-crossfade",
      "opt-name", "opt-name-strip",
      // C2: mẫu đặt tên + nhạc nền / ducking / loudnorm
      "opt-name-pattern", "opt-bgm-volume", "opt-ducking", "opt-duck-threshold", "opt-duck-ratio",
      "opt-duck-attack", "opt-duck-release", "opt-loudnorm", "opt-loudnorm-i", "opt-loudnorm-precise",
      // B2: nhãn "Phần i/n" (chế độ chia/cắt và vị trí nhãn lưu ở __splitMode / __labelPosition)
      "opt-label-enable", "opt-label-size", "opt-label-color",
      // M2: video nền nối tiếp giữa các phần (bật mặc định).
      "opt-continuous-bg",
      // M3: thẻ tiêu đề từng phần (bảng tiêu đề/ảnh riêng theo phiên, không lưu).
      "opt-pt-enable", "opt-pt-seconds", "opt-pt-fade", "opt-pt-template",
      "opt-pt-bg", "opt-pt-color", "opt-pt-auto", "opt-pt-end", "opt-pt-end-seconds",
      "opt-pt-end-text", "opt-pt-thumb", "opt-pt-enable-basic", "opt-pt-template-basic",
      // K3: chiến lược chia + số phút mục tiêu.
      "split-strategy", "split-target-minutes",
      // Visualizer + thanh tiến độ (M4) + phạm vi thanh khi chia phần (M2)
      "opt-viz", "opt-viz-position", "opt-viz-height", "opt-viz-color", "opt-viz-opacity",
      "opt-progress", "opt-progress-color", "opt-progress-scope",
      // Chữ overlay
      "txt-enable", "txt-content", "txt-font", "txt-size", "txt-color", "txt-color-hex",
      "txt-border", "txt-border-color", "txt-border-color-hex", "txt-start", "txt-end",
      "txt-box-enable", "txt-box-color", "txt-box-opacity", "txt-box-padding",
      "txt-shadow-enable", "txt-shadow-color", "txt-shadow-offset",
      "txt-spacing", "txt-uppercase",
      // Phụ đề (F3: kèm engine/model/ngôn ngữ/karaoke ASR)
      "sub-enable", "sub-size", "sub-color", "sub-color-hex", "sub-font",
      "sub-asr-engine", "sub-asr-model", "sub-asr-lang",
      "sub-karaoke", "sub-karaoke-read", "sub-karaoke-unread",
      "auto-sub-style",
      // F4: đăng bài — ảnh bìa + caption
      "th-enable", "th-at", "th-title", "th-size", "th-color", "th-color-hex",
      "th-outline", "th-outline-hex",
      "cap-platform", "cap-title", "cap-desc", "cap-tags", "cap-common",
      // Watermark
      "wm-enable", "wm-name", "wm-size", "wm-color", "wm-color-hex", "wm-border",
      "wm-opacity", "wm-margin", "wm-position", "wm-logo-scale", "wm-moving", "wm-move-every", "wm-shadow",
      // Kích thước tuỳ chỉnh
      "custom-w", "custom-h",
    ];
  }

  function readControl(el) {
    if (el.type === "checkbox") return el.checked;
    return el.value;
  }
  function writeControl(el, v) {
    if (el.type === "checkbox") el.checked = !!v;
    else if (v !== undefined && v !== null && String(v) !== "") el.value = v;
  }

  function collectSettings() {
    const out = { version: SETTINGS_VERSION };
    for (const id of settingsControlIds()) {
      const el = $(id);
      if (el) out[id] = readControl(el);
    }
    out.__presets = [...state.selectedPresets];
    out.__fitMode = state.fitMode;
    out.__txtPosition = segValue("txt-position")?.pos || null;
    out.__wmKind = segValue("wm-kind")?.kind || null;
    out.__subSource = state.subSource;
    out.__splitMode = state.splitMode;
    out.__splitStrategy = state.splitStrategy;
    out.__splitTargetMinutes = state.splitTargetMinutes;
    out.__labelPosition = state.labelPosition;
    out.__uiMode = state.uiMode;
    out.__autoLocks = [...state.autoLocks];
    out.__introDone = !!state.introDone;
    return out;
  }

  function applySettings(s) {
    if (!s || typeof s !== "object") return;
    for (const id of settingsControlIds()) {
      if (!(id in s)) continue;
      const el = $(id);
      if (el) writeControl(el, s[id]);
    }
    if (Array.isArray(s.__presets)) {
      state.selectedPresets = new Set(s.__presets.filter((p) => typeof p === "string"));
    }
    if (typeof s.__fitMode === "string" && ["cover", "pad", "blur"].includes(s.__fitMode)) {
      state.fitMode = s.__fitMode;
      $("fit-row").querySelectorAll(".seg-btn").forEach((b) =>
        b.classList.toggle("selected", b.dataset.fit === s.__fitMode));
    }
    if (s.__txtPosition) {
      $("txt-position").querySelectorAll(".seg-btn").forEach((b) =>
        b.classList.toggle("selected", b.dataset.pos === s.__txtPosition));
      syncSegAria($("txt-position"));
    }
    if (s.__wmKind) {
      $("wm-kind").querySelectorAll(".seg-btn").forEach((b) =>
        b.classList.toggle("selected", b.dataset.kind === s.__wmKind));
      syncSegAria($("wm-kind"));
    }
    if (s.__subSource === "auto" || s.__subSource === "file") {
      state.subSource = s.__subSource;
      $("sub-source-row").querySelectorAll(".seg-btn").forEach((b) =>
        b.classList.toggle("selected", b.dataset.subsrc === s.__subSource));
      syncSegAria($("sub-source-row"));
      $("sub-file-field").style.display = state.subSource === "file" ? "" : "none";
      $("sub-auto-note").style.display = state.subSource === "auto" ? "" : "none";
    }
    // B2: chế độ cắt cụt / chia phần + vị trí nhãn (bản lưu cũ chưa có → giữ mặc định).
    if (s.__splitMode === "cut" || s.__splitMode === "split") state.splitMode = s.__splitMode;
    // K3: chiến lược chia + số phút mục tiêu (bản lưu cũ chưa có → mặc định).
    if (["platform_max", "recommended", "target_minutes", "none"].includes(s.__splitStrategy)) {
      state.splitStrategy = s.__splitStrategy;
    }
    if (Number.isFinite(s.__splitTargetMinutes) && s.__splitTargetMinutes >= 1 && s.__splitTargetMinutes <= 600) {
      state.splitTargetMinutes = Math.round(s.__splitTargetMinutes);
    } else {
      state.splitTargetMinutes = null;
    }
    if (["top", "middle", "bottom"].includes(s.__labelPosition)) state.labelPosition = s.__labelPosition;
    // Giao diện hai chế độ + khoá quy tắc tự động (bản lưu cũ chưa có → Cơ bản, không khoá).
    state.uiMode = s.__uiMode === "advanced" ? "advanced" : "basic";
    state.autoLocks = new Set(sanitizeLocks(s.__autoLocks));
    state.introDone = !!s.__introDone;
    document.documentElement.setAttribute("data-mode", state.uiMode);
    syncSplitControls();
  }

  let saveSettingsTimer = null;
  export function saveSettingsNow() {
    try {
      localStorage.setItem(SETTINGS_KEY, JSON.stringify(collectSettings()));
    } catch { /* localStorage đầy/bị chặn — bỏ qua, không phá luồng */ }
  }
  function scheduleSaveSettings() {
    if (saveSettingsTimer) clearTimeout(saveSettingsTimer);
    saveSettingsTimer = setTimeout(saveSettingsNow, 400);
  }

  /** Khôi phục cấu hình đã lưu trong localStorage vào control. */
  export function restoreSettings() {
    let raw = null;
    try {
      raw = localStorage.getItem(SETTINGS_KEY);
    } catch { return; /* bị chặn — dùng mặc định */ }
    if (!raw) return;
    try {
      const s = JSON.parse(raw);
      // Bản lưu phiên bản 1 (chưa có chế độ giao diện) vẫn được nhận — auto_rules.js tự nâng cấp.
      if (!s || (s.version !== 1 && s.version !== SETTINGS_VERSION)) return null;
      applySettings(s);
      return s;
    } catch { /* JSON hỏng — bỏ qua */ }
    return null;
  }

  /** Giá trị mặc định gốc của một ô (dùng khi nâng cấp / đặt lại kiểu chữ). */
  export function defaultControlValue(id) {
    return DEFAULT_CONTROL_SNAPSHOT ? DEFAULT_CONTROL_SNAPSHOT[id] : undefined;
  }

  // Chụp trạng thái mặc định từ DOM (trước khi restore) để nút reset dùng.
  /** Chụp giá trị mặc định của các control để dùng cho Đặt lại. */
  export function snapshotDefaults() {
    DEFAULT_CONTROL_SNAPSHOT = collectSettings();
  }

  function resetSettings() {
    if (!DEFAULT_CONTROL_SNAPSHOT) return;
    state.manualCuts = {}; // điểm kéo tay phụ thuộc audio — không thuộc cấu hình
    applySettings({ ...DEFAULT_CONTROL_SNAPSHOT, __uiMode: state.uiMode, __introDone: state.introDone });
    saveSettingsNow();
    refreshOptionUI(); // làm mới mọi phần phụ thuộc UI theo giá trị mới
    // Đồng bộ lại ô so gương Âm lượng nhạc nền (auto-bgm-volume) về giá trị
    // vừa đặt lại — tránh nó còn giá trị cũ chép ngược lần cập nhật sau.
    const bgmMirror = $("auto-bgm-volume");
    if (bgmMirror) bgmMirror.value = $("opt-bgm-volume").value;
    // Đặt lại xoá mọi khoá quy tắc (snapshot chưa có khoá) → chạy lại quy tắc để
    // ô về giá trị tự động và thẻ "Tóm tắt tự động" vẽ lại (sự kiện do mã phát
    // ra không khoá gì — xem onManual ở auto_rules.js).
    pokeAuto("reset");
    toast("Đã đặt lại mọi tuỳ chọn về mặc định.", "ok");
  }
  $("btn-reset-settings").addEventListener("click", () => {
    if (window.confirm("Đặt lại toàn bộ tuỳ chọn về mặc định?\n(File đã chọn — video, audio, phụ đề, logo, font — được giữ nguyên.)")) {
      resetSettings();
    }
  });

  // Mọi tương tác tuỳ chọn → lưu lại (debounce). input+change phủ mọi loại
  // control; file upload không nằm trong settingsControlIds nên không lưu.
  for (const id of settingsControlIds()) {
    const el = $(id);
    if (!el) continue;
    el.addEventListener("input", scheduleSaveSettings);
    el.addEventListener("change", scheduleSaveSettings);
  }
  // Trạng thái không phải control cũng cần lưu: preset / khung / vị trí.
  document.addEventListener("click", (e) => {
    const t = e.target;
    if (t instanceof Element && t.closest(".preset-chip, .fit-row .seg-btn, #txt-position .seg-btn, #wm-kind .seg-btn, #sub-source-row .seg-btn, #split-mode .seg-btn, #label-position .seg-btn")) {
      scheduleSaveSettings();
    }
  });
  window.addEventListener("beforeunload", saveSettingsNow);
