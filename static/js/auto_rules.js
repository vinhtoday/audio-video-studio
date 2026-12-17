// auto_rules.js — QUY TẮC TỰ ĐỘNG: đọc đầu vào (file đã tải, nền tảng đã chọn,
// lớp phủ) rồi ghi giá trị quyết định vào CÁC Ô GỐC. Người dùng chỉnh tay quy tắc
// nào thì quy tắc đó bị "khoá" (state.autoLocks) cho tới khi bấm "Tự động" ở thẻ
// tóm tắt. Chỉ sự kiện THẬT của người dùng mới khoá — nạp trang, áp cấu hình,
// áp template/dự án không bao giờ tự khoá (xem onManual).
// Hàm quyết định thuần nằm ở auto.js (test bằng node); file này chỉ nối vào DOM.
// autoPlan() ở cuối file là MỘT nguồn của thẻ "Tóm tắt tự động" và của options
// gửi server: thẻ tóm tắt và request thật luôn dựng cùng lúc, từ cùng các ô.
import { $, registerAutoPlan, syncSegAria } from "./ui.js";
import { state, saveSettingsNow, defaultControlValue } from "./state.js";
import { selectedTargets, scheduleNamePreview } from "./presets.js";
import {
  syncSplitControls, updateDurationWarnings, scheduleSplitPreview, splitPlan, strategyPlanLimit,
} from "./split.js";
import { updatePreviewFrame } from "./preview.js";
import { paintSlider } from "./overlay.js";
import { updateLoopNote } from "./clips.js";
import { collectOverlayOptions } from "./fonts.js";
import { onAutoEvent } from "./auto_ui.js";
import { buildOptions } from "./export.js";
import {
  captionFromTemplate, decideFit, fitTarget, decideSplit, strictestMax, decideDucking, overlayActive,
  FADE_SEC, XFADE_SEC, LOOP_XFADE_SEC, TRANSITION_DEFAULT, LOUDNORM_TARGET, QUALITY_DEFAULT,
  ENCODER_DEFAULT, summaryLines,
} from "./auto.js";

  // Ô gốc thuộc quy tắc nào: đụng tay vào ô này (sự kiện thật của người dùng) → khoá quy tắc.
  const LOCK_BY_CONTROL = {
    "opt-loudnorm": "loudnorm", "opt-loudnorm-i": "loudnorm", "opt-loudnorm-precise": "loudnorm",
    "opt-ducking": "ducking", "opt-fade": "fade", "opt-xfade": "xfade", "opt-transition": "transition",
    "opt-loop-crossfade": "loop", "opt-quality": "quality", "opt-encoder": "encoder",
    "opt-viz-color": "vizcolor", "opt-progress-color": "vizcolor",
  };
  const num = (id) => Number($(id).value) || 0;

  export const isLocked = (id) => state.autoLocks.has(id);
  export function setLock(id, on) {
    if (on) state.autoLocks.add(id);
    else state.autoLocks.delete(id);
  }

  let touched = false;
  // Ghi vào ô gốc. Sự kiện phát ra không nổi bọt (bubbles = false) nên listener ở
  // document không thấy → không tự khoá; listener gắn ngay ô (nhãn slider, lưu) vẫn chạy.
  function put(id, v) {
    const el = $(id);
    if (!el) return;
    if (el.type === "checkbox") {
      if (el.checked === !!v) return;
      el.checked = !!v;
    } else {
      if (el.value === String(v)) return;
      el.value = v;
    }
    touched = true;
    el.dispatchEvent(new Event("input"));
    el.dispatchEvent(new Event("change"));
    if (el.type === "range") paintSlider(el);
  }

  function targets() {
    return selectedTargets().map(({ id, preset: p, tier }) => {
      const max = Number(p && p.max_duration_sec) || 0;
      // K3: chiến lược recommended / target_minutes hạ giới hạn lập kế hoạch
      // (cùng công thức server); "none" → không chia nên không hỏi kế hoạch.
      const planMax = state.splitMode === "split" && state.splitStrategy !== "none"
        ? strategyPlanLimit({ preset: p }) : max;
      // Số phần theo kế hoạch của server (/api/split-preview, xem splitPlan);
      // chưa có phản hồi thì partsEstimated = true và tóm tắt ghi "ước lượng".
      const plan = state.audioDuration > 0 && state.splitMode === "split" && planMax > 0
        ? splitPlan(id, state.audioDuration, planMax) : null;
      const base = (p && (p.name || p.label)) || id;
      return {
        id, label: tier ? `${base} (${tier})` : base, max, planMax,
        w: Number(p && p.width) || 0,
        h: Number(p && p.height) || 0,
        parts: plan ? plan.count : 0,
        partsEstimated: !!(plan && plan.estimated),
      };
    });
  }

  /** Gom đầu vào thuần cho quy tắc và cho thẻ "Tóm tắt tự động". */
  export function currentContext() {
    const o = collectOverlayOptions();
    const clip = state.clips.find((c) => c.videoWidth > 0 && c.videoHeight > 0);
    const tplName = state.ctplName || "";
    const cap = captionFromTemplate(tplName);
    return {
      audio: state.audioDuration,
      video: {
        w: clip ? clip.videoWidth : 0, h: clip ? clip.videoHeight : 0,
        // Cùng công thức với server/clips.js: chuỗi đã ghép bị rút ngắn
        // bởi xfade giữa các clip (tổng clip − xfade × (số clip − 1)).
        sec: (() => {
          const total = state.clips.reduce((s, c) => s + (c.duration || 0), 0);
          const xf = state.clips.length >= 2 ? Number($("opt-xfade").value) || 0 : 0;
          return Math.max(0, total - xf * (state.clips.length - 1));
        })(),
      },
      clips: state.clips.length,
      targets: targets(),
      fitMode: state.fitMode,
      splitMode: state.splitMode,
      splitStrategy: state.splitStrategy,
      continuousBg: !!($("opt-continuous-bg") && $("opt-continuous-bg").checked),
      ptEnabled: !!($("opt-pt-enable") && $("opt-pt-enable").checked),
      ptSeconds: Number($("opt-pt-seconds")?.value || 3),
      loudnormOn: $("opt-loudnorm").checked, loudnormI: num("opt-loudnorm-i"),
      ducking: $("opt-ducking").checked, bgm: !!state.bgmFile,
      fade: num("opt-fade"), xfade: num("opt-xfade"), transition: $("opt-transition").value,
      loopX: num("opt-loop-crossfade"),
      fastWanted: $("opt-fast").checked || !!state.fastWanted,
      quality: $("opt-quality").value, encoder: $("opt-encoder").value,
      overlays: {
        text: o.text.enabled && !!o.text.content.trim(),
        sub: o.subtitle.enabled,
        wm: (o.watermark.enabled && o.watermark.kind === "text" && !!o.watermark.channel_name)
          || (o.watermark.enabled && o.watermark.kind === "logo" && !!state.logoFile),
      },
      sub: { on: $("sub-enable").checked, source: state.subSource, engine: $("sub-asr-engine").value },
      tpl: {
        name: tplName,
        wm: tplName && $("wm-name").value.trim() === tplName ? tplName : "",
        caption: cap && $("cap-title").value === cap.title ? tplName : "",
      },
      locks: [...state.autoLocks],
    };
  }

  /** Chạy mọi quy tắc; trả về ngữ cảnh để vẽ thẻ tóm tắt. Quy tắc bị khoá thì bỏ qua. */
  export function applyAutoRules() {
    touched = false;
    const c = currentContext();
    // Khung: nguồn lệch > 10% so với đích → nền mờ, không thì che lấp.
    if (!isLocked("fit")) {
      const t = fitTarget(c.targets);
      if (c.video.w > 0 && t) {
        const fit = decideFit(c.video.w, c.video.h, t.w, t.h);
        if (state.fitMode !== fit) {
          state.fitMode = fit;
          $("fit-row").querySelectorAll(".seg-btn").forEach((b) => b.classList.toggle("selected", b.dataset.fit === fit));
          syncSegAria($("fit-row"));
          updatePreviewFrame();
        }
      }
    }
    // Chia phần khi audio vượt giới hạn chặt nhất của các nền tảng đã chọn.
    if (!isLocked("split")) {
      const mode = decideSplit(c.audio, strictestMax(c.targets));
      if (c.audio > 0 && state.splitMode !== mode) {
        state.splitMode = mode;
        syncSplitControls();
        updateDurationWarnings();
        if (mode === "split") scheduleSplitPreview(0);
        scheduleNamePreview();
      }
    }
    if (!isLocked("loudnorm")) {
      put("opt-loudnorm", true);
      put("opt-loudnorm-i", LOUDNORM_TARGET);
      put("opt-loudnorm-precise", false);
    }
    if (!isLocked("ducking")) put("opt-ducking", decideDucking(c.bgm));
    if (!isLocked("fade")) put("opt-fade", FADE_SEC);
    if (!isLocked("xfade")) put("opt-xfade", XFADE_SEC);
    if (!isLocked("transition")) put("opt-transition", TRANSITION_DEFAULT);
    if (!isLocked("loop")) put("opt-loop-crossfade", LOOP_XFADE_SEC);
    if (!isLocked("quality")) put("opt-quality", QUALITY_DEFAULT);
    if (!isLocked("encoder")) put("opt-encoder", ENCODER_DEFAULT);
    // Chế độ nhanh: có chữ / phụ đề / watermark thì tắt; hết lớp phủ thì trả lại lựa chọn trước.
    if (overlayActive(c.overlays)) {
      if ($("opt-fast").checked) {
        state.fastWanted = true;
        put("opt-fast", false);
      }
    } else if (state.fastWanted && !$("opt-fast").checked) {
      put("opt-fast", true);
      state.fastWanted = false;
    }
    // Cơ bản: ô bật chữ / bật watermark bị ẩn → có nội dung là bật; kiểu watermark theo file có sẵn.
    if (state.uiMode === "basic") {
      if ($("txt-content").value.trim()) put("txt-enable", true);
      const hasName = !!$("wm-name").value.trim(), hasLogo = !!state.logoFile;
      if (hasName || hasLogo) put("wm-enable", true);
      const kind = document.querySelector("#wm-kind .seg-btn.selected")?.dataset.kind;
      if (!(hasName && hasLogo)) {
        const want = hasLogo && !hasName ? "logo" : hasName ? "text" : null;
        if (want && kind !== want) document.querySelector(`#wm-kind [data-kind="${want}"]`).click();
      }
    }
    // Ô "Bộ mã hoá" chỉ hiện khi máy có GPU (giá trị vẫn giữ "auto" khi ẩn).
    const encField = $("opt-encoder").closest(".field");
    if (encField && state.encoders.length) encField.hidden = !state.encoders.some((e) => e.gpu);
    if (touched) {
      updateLoopNote();
      saveSettingsNow();
    }
    return c;
  }

  /**
   * MỘT nguồn của chế độ tự động: đọc cùng lúc các ô gốc và trả về
   * `{ context, summary, options }`. Thẻ "Tóm tắt tự động" vẽ `summary`; mọi
   * request gửi server (xuất, xem thử, lưu template / dự án) dùng `options` —
   * nên điều tóm tắt ghi và giá trị request gửi không thể lệch nhau.
   */
  export function autoPlan() {
    const context = currentContext();
    return { context, summary: summaryLines(context), options: buildOptions() };
  }
  registerAutoPlan(autoPlan);

  // Nâng cấp từ phiên bản 1: giá trị khác với mặc định gốc xem như người dùng đã chọn → khoá;
  // giá trị còn bằng mặc định cũ (ví dụ fade 0, loudnorm tắt) chuyển sang quy tắc tự động.
  function migrateV1() {
    const d = defaultControlValue, same = (id) => Number($(id).value || 0) === Number(d(id) || 0);
    if (state.fitMode !== "cover") setLock("fit", true);
    if (state.splitMode !== "cut") setLock("split", true);
    if (!same("opt-loudnorm-i") || $("opt-loudnorm-precise").checked) setLock("loudnorm", true);
    for (const [id, lock] of [["opt-fade", "fade"], ["opt-xfade", "xfade"], ["opt-loop-crossfade", "loop"]]) {
      if (!same(id)) setLock(lock, true);
    }
    if ($("opt-transition").value !== d("opt-transition")) setLock("transition", true);
    if ($("opt-quality").value !== d("opt-quality")) setLock("quality", true);
    if ($("opt-encoder").value !== d("opt-encoder")) setLock("encoder", true);
    if ($("opt-viz-color").value !== d("opt-viz-color") || $("opt-progress-color").value !== d("opt-progress-color")) setLock("vizcolor", true);
  }

  /** Sau khi nạp template / dự án: giá trị khác với giá trị tự động coi là lựa
   * chọn của người TẠO (không phải mặc định máy này) → khoá để MỌI lần chạy
   * quy tắc về sau (pokeAuto khi upload / đổi preset / xuất) giữ nguyên giá
   * trị đó; giá trị trùng mặc định thì để quy tắc tự quyết. Cơ chế 0.9.0 —
   * mất nó thì template đặt loudnorm −16 bị quy tắc viết lại −14 ngay lần
   * pokeAuto kế tiếp (job xuất ra lệch LUFS so với template). */
  export function reconcileLocks() {
    const c = currentContext();
    const t = fitTarget(c.targets);
    if (c.video.w > 0 && t && state.fitMode !== decideFit(c.video.w, c.video.h, t.w, t.h)) setLock("fit", true);
    if (c.audio > 0 && state.splitMode !== decideSplit(c.audio, strictestMax(c.targets))) setLock("split", true);
    if (!c.loudnormOn || c.loudnormI !== LOUDNORM_TARGET || $("opt-loudnorm-precise").checked) setLock("loudnorm", true);
    if (c.ducking !== decideDucking(c.bgm)) setLock("ducking", true);
    if (c.fade !== FADE_SEC) setLock("fade", true);
    if (c.xfade !== XFADE_SEC) setLock("xfade", true);
    if (c.transition !== TRANSITION_DEFAULT) setLock("transition", true);
    if (c.loopX !== LOOP_XFADE_SEC) setLock("loop", true);
    if (c.quality !== QUALITY_DEFAULT) setLock("quality", true);
    if (c.encoder !== ENCODER_DEFAULT) setLock("encoder", true);
  }

  // Sự kiện do người dùng thao tác (click / input / change) → khoá quy tắc
  // tương ứng rồi chạy lại các quy tắc còn lại. Sự kiện do MÃ phát không cần
  // né: put() / refreshOptionUI phát sự kiện KHÔNG nổi bọt nên listener này
  // (gắn ở document) không bao giờ thấy — chỉ sự kiện nổi bọt của người dùng
  // (kể cả công nghệ hỗ trợ / tool tự động hoá) mới tới đây.
  function onManual(e) {
    const t = e.target;
    if (t instanceof Element) {
      const seg = t.closest("#fit-row .seg-btn, #split-mode .seg-btn");
      if (seg) setLock(seg.closest("#fit-row") ? "fit" : "split", true);
      if (LOCK_BY_CONTROL[t.id]) setLock(LOCK_BY_CONTROL[t.id], true);
    }
    schedule(new Set(["change"]));
  }

  let timer = null, kinds = new Set();
  function schedule(k) {
    for (const x of k) kinds.add(x);
    if (timer) clearTimeout(timer);
    timer = setTimeout(runRules, 120);
  }
  function runRules() {
    const k = kinds;
    kinds = new Set();
    timer = null;
    if (k.has("exported")) {
      state.introDone = true; // đã xuất thành công 1 lần → thu gọn giới thiệu 3 bước
      saveSettingsNow();
    }
    // "applied" (template / dự án): giá trị khác tự động là lựa chọn của người
    // TẠO → khoá TRƯỚC khi chạy quy tắc (reconcileLocks) để mọi lần chạy sau
    // giữ nguyên; "reset" thì không — đặt lại là trả về mặc định, quy tắc tự
    // quyết lại từ đầu.
    if (k.has("applied")) reconcileLocks();
    applyAutoRules();
    onAutoEvent(autoPlan(), k);
  }

  /** Bỏ khoá các quy tắc của một dòng tóm tắt rồi chạy lại. */
  export function unlockRules(ids) {
    for (const id of ids || []) setLock(id, false);
    applyAutoRules();
    saveSettingsNow();
    onAutoEvent(autoPlan(), new Set());
  }

  /** Gọi một lần sau khi khôi phục cài đặt: nâng cấp bản lưu cũ, gắn listener, chạy quy tắc. */
  export function initAuto(saved) {
    if (saved && saved.version === 1) migrateV1();
    document.addEventListener("input", onManual);
    document.addEventListener("change", onManual);
    document.addEventListener("click", onManual);
    document.addEventListener("rvm:auto", (e) => schedule(new Set([(e.detail && e.detail.kind) || "change"])));
    saveSettingsNow(); // ghi lại theo phiên bản 2 (kể cả khi mới nâng cấp)
    applyAutoRules();
    onAutoEvent(autoPlan(), new Set(["init"]));
  }
