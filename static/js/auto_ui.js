// auto_ui.js — phần giao diện của hai chế độ: công tắc Cơ bản / Nâng cao, thẻ
// "Tóm tắt tự động" (mỗi dòng có nút Đổi / Tự động), mở-đóng nhóm, thu gọn phần
// giới thiệu sau lần xuất thành công đầu tiên, kho video 5 mục mới nhất.
import { $, toast, pokeAuto, updateStats } from "./ui.js";
import { state, saveSettingsNow } from "./state.js";
import { LIB_PREVIEW_COUNT } from "./auto.js";
import { autoPlan, unlockRules } from "./auto_rules.js";
import { syncMirrors } from "./auto_controls.js";

  // Dòng tóm tắt nào thuộc quy tắc khoá nào (nút "Tự động" bỏ khoá các quy tắc đó).
  const LINE_LOCKS = {
    fit: ["fit"], split: ["split"], loudnorm: ["loudnorm"], ducking: ["ducking"],
    fade: ["fade"], xfade: ["xfade"], loop: ["loop"], quality: ["quality", "encoder"],
  };

  export function setHtmlMode(mode) {
    document.documentElement.setAttribute("data-mode", mode);
  }

  function activateTab(id) {
    const btn = document.querySelector(`#ovl-tabs .tab-btn[data-tab="${id}"]`);
    if (btn) btn.click(); // bấm bằng DOM: nút highlight (seg-thumb) không chắn
    return !!btn;
  }

  // Cơ bản: menu Cấu hình và nhóm "Tiêu đề, mô tả, hashtag" thu gọn mặc định; Nâng cao: mở hết.
  function applyOpenState() {
    const adv = state.uiMode === "advanced";
    $("card-ctpl").open = adv;
    $("pg-caption").open = adv;
    if (adv) document.querySelectorAll("details.adv-group").forEach((d) => { d.open = true; });
    $("auto-more-list").hidden = true;
    $("auto-more").setAttribute("aria-expanded", "false");
  }

  export function setUiMode(mode) {
    const next = mode === "advanced" ? "advanced" : "basic";
    if (state.uiMode === next) return;
    state.uiMode = next;
    setHtmlMode(next);
    applyOpenState();
    if (next === "basic" && $("tab-mix").classList.contains("show")) activateTab("text");
    $("auto-mode").querySelectorAll(".mode-btn").forEach((b) => b.setAttribute("aria-checked", String(b.dataset.mode === next)));
    window.dispatchEvent(new CustomEvent("rvm:mode", { detail: { mode: next } }));
    pokeAuto("mode");
    toast(next === "basic"
      ? "Chế độ Cơ bản: app tự quyết định phần còn lại — xem và đổi ở thẻ “Tóm tắt tự động”."
      : "Chế độ Nâng cao: hiện mọi ô điều khiển, gom theo nhóm.", "info", 3200);
  }

  // Kho video: Cơ bản chỉ hiện 5 mục mới nhất + "Xem tất cả"; Nâng cao hiện hết.
  export function applyLibraryTier() {
    const items = $("lib-list").querySelectorAll(".lib-item");
    const hide = state.uiMode === "basic" && !state.showAllLib;
    items.forEach((it, i) => { it.hidden = hide && i >= LIB_PREVIEW_COUNT; });
    const basic = state.uiMode === "basic";
    const more = $("auto-lib-all");
    more.hidden = !(basic && items.length > LIB_PREVIEW_COUNT);
    const open = basic && state.showAllLib;
    more.textContent = open ? `Thu gọn — chỉ ${LIB_PREVIEW_COUNT} mục mới nhất` : `Xem tất cả (${items.length})`;
    more.setAttribute("aria-expanded", String(open));
  }

  // `summary` là các dòng do autoPlan() dựng (cùng lúc với options gửi server);
  // `locks` là các quy tắc đang bị khoá (để hiện nút "Tự động").
  function renderSummary(summary, locks) {
    const ul = $("auto-summary-list");
    const L = summary || [];
    locks = locks || [];
    ul.innerHTML = "";
    if (!L.length) {
      ul.innerHTML = '<li class="as-empty">Chưa có gì để tóm tắt — tải video, audio và chọn nền tảng.</li>';
      return;
    }
    for (const l of L) {
      const li = document.createElement("li");
      const text = document.createElement("span");
      text.className = /mất \d+% audio/.test(l.text) ? "as-text as-warn" : "as-text";
      text.textContent = l.text;
      li.appendChild(text);
      if (l.note) {
        const note = document.createElement("span");
        note.className = "as-note";
        note.textContent = `— ${l.note}`;
        li.appendChild(note);
      }
      const own = LINE_LOCKS[l.id] || [];
      if (own.some((k) => locks.includes(k))) {
        const unlock = document.createElement("button");
        unlock.type = "button";
        unlock.className = "as-btn";
        unlock.dataset.unlock = own.join(" ");
        unlock.textContent = "Tự động";
        unlock.title = "Bỏ khoá — để app tự quyết định lại việc này";
        li.appendChild(unlock);
      }
      const go = document.createElement("button");
      go.type = "button";
      go.className = "as-btn";
      go.textContent = "Đổi";
      go.title = "Mở ô điều khiển này (chế độ Nâng cao)";
      li.appendChild(go);
      li.dataset.line = JSON.stringify(l);
      ul.appendChild(li);
    }
  }

  // Nút "Đổi": sang Nâng cao, mở đúng tab + nhóm, cuộn tới ô và nháy.
  function gotoLine(l) {
    setUiMode("advanced");
    if (l.tab) activateTab(l.tab);
    let el = null;
    if (l.control) el = document.querySelector(l.control);
    const group = l.group ? $(l.group) : null;
    if (group) group.open = true;
    const target = el || group;
    if (!target) return;
    for (let p = target.parentElement; p; p = p.parentElement) {
      if (p.tagName === "DETAILS") p.open = true;
    }
    target.scrollIntoView({ behavior: "smooth", block: "center" });
    const focusEl = target.matches("input, select, textarea, button") ? target : target.querySelector("input, select, textarea, button, .seg-btn");
    if (focusEl) focusEl.focus({ preventScroll: true });
    target.classList.remove("auto-flash");
    void target.offsetWidth;
    target.classList.add("auto-flash");
  }

  /** Được auto_rules gọi mỗi khi đầu vào / quy tắc đổi: đồng bộ giao diện hai chế độ.
   *  `plan` = kết quả autoPlan() (context + summary + options dựng cùng nhau). */
  export function onAutoEvent(plan) {
    const p = plan || autoPlan();
    setHtmlMode(state.uiMode);
    $("auto-mode").querySelectorAll(".mode-btn").forEach((b) => b.setAttribute("aria-checked", String(b.dataset.mode === state.uiMode)));
    // Cơ bản: ô "Kiểu watermark" chỉ cần khi có cả tên và logo.
    $("wm-kind-field").hidden = state.uiMode === "basic" && !($("wm-name").value.trim() && state.logoFile);
    $("auto-sub-auto").hidden = !(state.subFile && state.subSource === "file");
    const local = $("sub-asr-engine").value === "local";
    $("sub-enable-label").textContent = local
      ? "Tự tạo phụ đề — nhận diện giọng nói trên máy bạn"
      : "Tự tạo phụ đề — engine trực tuyến (gửi audio ra ngoài)";
    syncMirrors();
    renderSummary(p.summary, p.context.locks);
    applyLibraryTier();
    updateStats(); // cũng cập nhật hero + nút "Xem lại hướng dẫn"
  }

  export function initAutoUi() {
    $("auto-mode").querySelectorAll(".mode-btn").forEach((b) => b.addEventListener("click", () => setUiMode(b.dataset.mode)));
    $("auto-summary-list").addEventListener("click", (e) => {
      const b = e.target.closest("button");
      if (!b) return;
      if (b.dataset.unlock) {
        unlockRules(b.dataset.unlock.split(" "));
        return;
      }
      try {
        gotoLine(JSON.parse(b.closest("li").dataset.line || "{}"));
      } catch { /* dòng không đọc được — bỏ qua */ }
    });
    $("auto-intro-toggle").addEventListener("click", () => {
      state.introDone = false; // người dùng muốn xem lại → hiện đủ, lần xuất sau thu gọn tiếp
      saveSettingsNow();
      updateStats();
      $("hero").scrollIntoView({ behavior: "smooth" });
    });
    $("auto-lib-all").addEventListener("click", () => {
      state.showAllLib = !state.showAllLib;
      applyLibraryTier();
    });
    applyOpenState();
    onAutoEvent(autoPlan());
  }


// K3: nút "Đổi" ở dòng Giới hạn (Cơ bản) gửi sự kiện — chuyển sang Nâng cao,
// mở bảng "Giới hạn nền tảng", cuộn tới đúng nền tảng và tập trung ô đầu.
document.addEventListener("rvm:open-limits", (e) => {
  setUiMode("advanced");
  const g = document.getElementById("pg-limits");
  if (g) g.open = true;
  const row = document.querySelector(`.limit-row[data-id="${e.detail}"]`);
  const target = row || g;
  if (target) {
    target.scrollIntoView({ behavior: "smooth", block: "center" });
    const el = target.querySelector("select:not([disabled]), input, button");
    if (el) el.focus({ preventScroll: true });
  }
});
