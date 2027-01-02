// ux.js — lớp UX bổ sung (uiverse.io/lucianlabs): chỉ dùng DOM/id/class sẵn có.
// Hiệu ứng tự tắt khi người dùng chọn prefers-reduced-motion; không đụng luồng xuất.
(function () {
  "use strict";
  // ======================================================= Lớp UX bổ sung (tham khảo uiverse.io / lucianlabs UX/UI)
  // Chỉ dùng DOM + id/class sẵn có của script chính; mọi hiệu ứng tắt khi người dùng chọn
  // prefers-reduced-motion. Lỗi ở đây không được làm hỏng luồng xuất chính.
  const $ = (s, r) => (r || document).querySelector(s);
  const $$ = (s, r) => Array.from((r || document).querySelectorAll(s));
  const reduced = window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  const finePointer = window.matchMedia && window.matchMedia("(pointer: fine)").matches;
  const raf2 = (fn) => requestAnimationFrame(() => requestAnimationFrame(fn));

  // 1) Điều khiển phân đoạn: con trỏ trượt theo nút đang chọn (seg-row / fit-row / tab-row).
  //    Không có JS thì style .selected cũ vẫn dùng được.
  function initSeg(row) {
    if (!row || row.dataset.segReady) return;
    row.dataset.segReady = "1";
    const thumb = document.createElement("span");
    thumb.className = "seg-thumb";
    thumb.setAttribute("aria-hidden", "true");
    row.prepend(thumb);
    row.classList.add("has-thumb");
    const sync = () => {
      const btn = row.querySelector(".seg-btn.selected, .tab-btn.selected");
      if (!btn) { thumb.style.opacity = "0"; return; }
      thumb.style.opacity = "1";
      thumb.style.left = btn.offsetLeft + "px";
      thumb.style.top = btn.offsetTop + "px";
      thumb.style.width = btn.offsetWidth + "px";
      thumb.style.height = btn.offsetHeight + "px";
    };
    sync();
    if ("ResizeObserver" in window) new ResizeObserver(sync).observe(row);
    new MutationObserver(sync).observe(row, { attributes: true, subtree: true, attributeFilter: ["class"] });
    row.addEventListener("click", () => raf2(sync));
    row.addEventListener("rvm:sync", sync);
    window.addEventListener("load", sync);
  }
  const segRows = $$(".seg-row, .fit-row, .tab-row");
  segRows.forEach(initSeg);
  if (document.fonts && document.fonts.ready) {
    document.fonts.ready.then(() => segRows.forEach((r) => r.dispatchEvent(new Event("rvm:sync"))));
  }

  // 2) Ripple lan từ chỗ bấm (nút to, chip, tab).
  if (!reduced) {
    document.addEventListener("pointerdown", (e) => {
      const t = e.target.closest(".btn, .preset-chip, .seg-btn, .tab-btn, .hero-step, .sp-reset, .t-btn");
      if (!t || t.disabled) return;
      const r = t.getBoundingClientRect();
      const d = Math.max(r.width, r.height) * 2;
      const s = document.createElement("span");
      s.className = "ripple";
      s.style.width = s.style.height = d + "px";
      s.style.left = (e.clientX - r.left - d / 2) + "px";
      s.style.top = (e.clientY - r.top - d / 2) + "px";
      t.appendChild(s);
      setTimeout(() => s.remove(), 700);
    });
  }

  // 3) Card hiện dần khi cuộn tới (fallback: hiện hết sau 3s).
  const cards = $$(".card");
  if (!reduced && "IntersectionObserver" in window) {
    document.documentElement.classList.add("reveal");
    const io = new IntersectionObserver((entries) => {
      entries.forEach((en) => {
        if (en.isIntersecting) { en.target.classList.add("in"); io.unobserve(en.target); }
      });
    }, { threshold: 0.06, rootMargin: "0px 0px -40px 0px" });
    cards.forEach((c) => io.observe(c));
    setTimeout(() => cards.forEach((c) => c.classList.add("in")), 3000);
  } else {
    cards.forEach((c) => c.classList.add("in"));
  }

  // 4) Theo dõi 3 bước ở hero: xong → dấu tick, bước đang làm → viền sáng.
  const steps = $$(".hero-step");
  function syncSteps() {
    if (!steps.length) return;
    const hasSrc = $$(".clip-card").length > 0 && $$(".audio-card").length > 0;
    const hasPreset = !!$(".preset-chip.selected");
    const label = ($("#progress-label") || {}).textContent || "";
    const wrap = $("#progress-wrap");
    const done3 = !!(wrap && wrap.classList.contains("show")) && /Hoàn tất|Xong/.test(label);
    steps[0].classList.toggle("done", hasSrc);
    steps[1].classList.toggle("done", hasPreset);
    steps[2].classList.toggle("done", done3);
    const cur = !hasSrc ? 0 : !hasPreset ? 1 : 2;
    steps.forEach((s, i) => s.classList.toggle("current", i === cur));
  }
  ["#clips-list", "#audio-list", "#preset-grid", "#progress-label"].forEach((sel) => {
    const el = $(sel);
    if (el) new MutationObserver(() => requestAnimationFrame(syncSteps)).observe(el, { attributes: true, childList: true, subtree: true, characterData: true, attributeFilter: ["class"] });
  });
  window.addEventListener("load", syncSteps);
  syncSteps();

  // 5) Nút "Lên đầu trang" (rocket).
  const toTop = document.createElement("button");
  toTop.type = "button";
  toTop.id = "to-top";
  toTop.className = "to-top";
  toTop.setAttribute("aria-label", "Lên đầu trang");
  toTop.innerHTML = '<span><svg class="ico" aria-hidden="true"><use href="#i-arrow-up"/></svg></span>';  // icon từ sprite trong index.html
  document.body.appendChild(toTop);
  const onScroll = () => toTop.classList.toggle("show", window.scrollY > 480);
  window.addEventListener("scroll", onScroll, { passive: true });
  onScroll();
  toTop.addEventListener("click", () => window.scrollTo({ top: 0, behavior: reduced ? "auto" : "smooth" }));

  // 6) Tooltip CSS cho nút icon: chép title → data-tip (title giữ nguyên cho trình đọc màn hình).
  function decorate(root) {
    $$(".icon-btn[title], .theme-btn[title], .out-view-btn[title], .lib-head-btn[title]", root).forEach((b) => {
      if (!b.dataset.tip) b.dataset.tip = b.title;
    });
  }
  decorate(document);
  new MutationObserver((ms) => ms.forEach((m) => m.addedNodes.forEach((n) => { if (n.nodeType === 1) decorate(n); })))
    .observe(document.body, { childList: true, subtree: true });

  // 7) Phím tắt Ctrl/Cmd + Enter = Xuất video; gợi ý phím ngay trên nút (chỉ trên chuột).
  const exportBtn = $("#btn-export");
  if (exportBtn && finePointer) {
    const k = document.createElement("span");
    k.className = "kbd";
    k.setAttribute("aria-hidden", "true");
    k.textContent = "Ctrl↵";
    exportBtn.appendChild(k);
  }
  document.addEventListener("keydown", (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key === "Enter" && exportBtn && !exportBtn.disabled) {
      e.preventDefault();
      exportBtn.click();
    }
  });

  // 8) Nút Xuất: đang chạy → "thở"; xong → xanh + pháo giấy; lỗi/huỷ → trở lại bình thường.
  const cancelBtn = $("#btn-cancel");
  const progressLabel = $("#progress-label");
  let armed = false;
  function burstConfetti(anchor) {
    if (reduced || !anchor) return;
    const r = anchor.getBoundingClientRect();
    const cx = r.left + r.width / 2;
    const cy = r.top + r.height / 2;
    const colors = ["#6366f1", "#818cf8", "#2dd4bf", "#34d399", "#fbbf24", "#f472b6"];
    for (let i = 0; i < 36; i++) {
      const p = document.createElement("i");
      p.className = "confetti";
      const ang = ((-90 + (Math.random() - 0.5) * 140) * Math.PI) / 180;
      const v = 90 + Math.random() * 160;
      p.style.setProperty("--dx", Math.cos(ang) * v + "px");
      p.style.setProperty("--dy", Math.sin(ang) * v + 60 + "px");
      p.style.setProperty("--rot", Math.random() * 720 - 360 + "deg");
      p.style.setProperty("--c", colors[i % colors.length]);
      p.style.left = cx + "px";
      p.style.top = cy + "px";
      document.body.appendChild(p);
      setTimeout(() => p.remove(), 1000);
    }
  }
  function syncExportState() {
    if (!exportBtn) return;
    const running = !!cancelBtn && cancelBtn.style.display === "inline-flex";
    const label = progressLabel ? progressLabel.textContent : "";
    if (running) { armed = true; exportBtn.dataset.state = "loading"; return; }
    if (!armed) return;
    armed = false;
    exportBtn.dataset.state = /Thất bại|Đã huỷ/.test(label) ? "" : "done";
    if (/Hoàn tất/.test(label)) burstConfetti($(".progress-bar") || exportBtn);
  }
  if (cancelBtn) new MutationObserver(syncExportState).observe(cancelBtn, { attributes: true, attributeFilter: ["style"] });
  if (progressLabel) new MutationObserver(syncExportState).observe(progressLabel, { childList: true, characterData: true, subtree: true });

  // 9) Bộ đếm ký tự cho "Tên sản phẩm" (tối đa 120).
  const nameInput = $("#opt-name");
  if (nameInput) {
    const counter = document.createElement("span");
    counter.className = "char-count";
    counter.setAttribute("aria-live", "polite");
    nameInput.insertAdjacentElement("afterend", counter);
    const upd = () => {
      const n = nameInput.value.length;
      const max = Number(nameInput.maxLength) || 0;
      counter.textContent = n ? `${n}/${max}` : "";
      counter.classList.toggle("near", max > 0 && n >= max * 0.85);
    };
    nameInput.addEventListener("input", upd);
    upd();
  }

  // 10) Mini player: nghe thử audio ngay trong thẻ (một bài mỗi lúc).
  //     Bắt File qua URL.createObjectURL mà script chính gọi khi thêm audio (theo tên file).
  const audioFiles = new Map();
  const origCreate = URL.createObjectURL;
  URL.createObjectURL = function (blob) {
    const url = origCreate.call(URL, blob);
    if (blob instanceof File && /\.(mp3|wav|m4a|aac|ogg|oga|opus|flac|wma|aiff?)$/i.test(blob.name)) audioFiles.set(blob.name, blob);
    return url;
  };
  const player = new Audio();
  player.preload = "metadata";
  let playingCard = null;
  const fmt = (s) => {
    if (!Number.isFinite(s) || s < 0) return "0:00";
    const m = Math.floor(s / 60);
    return `${m}:${String(Math.floor(s - m * 60)).padStart(2, "0")}`;
  };
  function resetCard(card) {
    if (!card) return;
    const b = $(".mini-play", card);
    if (b) { b.textContent = "▶"; b.setAttribute("aria-label", "Nghe thử"); }
    const f = $(".mini-prog i", card);
    if (f) f.style.width = "0%";
    const t = $(".mini-time", card);
    if (t) t.textContent = "";
    card.classList.remove("playing");
  }
  player.addEventListener("timeupdate", () => {
    if (!playingCard) return;
    const f = $(".mini-prog i", playingCard);
    const t = $(".mini-time", playingCard);
    if (f && Number.isFinite(player.duration)) f.style.width = `${(player.currentTime / player.duration) * 100}%`;
    if (t) t.textContent = `${fmt(player.currentTime)} / ${fmt(player.duration)}`;
  });
  player.addEventListener("ended", () => { resetCard(playingCard); playingCard = null; });
  player.addEventListener("error", () => { resetCard(playingCard); playingCard = null; });
  function enhanceAudioCard(card) {
    if (!card || card.classList.contains("enhanced")) return;
    const nameEl = $(".c-name", card);
    const info = nameEl ? nameEl.parentElement : null;
    if (!nameEl || !info) return;
    card.classList.add("enhanced");
    const play = document.createElement("button");
    play.type = "button";
    play.className = "mini-play";
    play.textContent = "▶";
    play.setAttribute("aria-label", "Nghe thử");
    play.title = "Nghe thử";
    const prog = document.createElement("div");
    prog.className = "mini-prog";
    prog.setAttribute("aria-hidden", "true");
    prog.innerHTML = "<i></i>";
    const time = document.createElement("span");
    time.className = "mini-time";
    card.prepend(play);
    info.appendChild(prog);
    const meta = $(".c-meta", card);
    if (meta) meta.appendChild(time);
    play.addEventListener("click", (e) => {
      e.stopPropagation();
      const file = audioFiles.get(nameEl.textContent);
      if (!file) return;
      if (playingCard === card && !player.paused) { player.pause(); card.classList.remove("playing"); play.textContent = "▶"; return; }
      if (playingCard && playingCard !== card) resetCard(playingCard);
      // B4: mini player phát → dừng "Nghe thử đoạn" của hộp trim (một nguồn nghe mỗi lúc).
      document.dispatchEvent(new CustomEvent("rvm-mini-playing"));
      playingCard = card;
      // Thu hồi blob URL cũ (không giữ tham chiếu File/FileReader trong Map
      // mãi — nghe thử 50 lần không được phép tích 50 URL blob).
      if (player._rvmUrl) URL.revokeObjectURL(player._rvmUrl);
      player._rvmUrl = origCreate.call(URL, file);
      player.src = player._rvmUrl;
      player.play().then(() => { play.textContent = "⏸"; card.classList.add("playing"); }).catch(() => {});
    });
  }
  $$(".audio-card").forEach(enhanceAudioCard);
  const audioList = $("#audio-list");
  if (audioList) new MutationObserver(() => $$(".audio-card").forEach(enhanceAudioCard)).observe(audioList, { childList: true });
  // Bỏ file audio khỏi app → xoá khỏi Map của mini player (không giữ File).
  window.addEventListener("rvm:audio-removed", (e) => {
    if (e.detail && e.detail.name) audioFiles.delete(e.detail.name);
  });
  // B4: hộp trim bắt đầu "Nghe thử đoạn" → dừng mini player (+ thu hồi blob).
  document.addEventListener("rvm-trim-preview", () => {
    player.pause();
    if (player._rvmUrl) { URL.revokeObjectURL(player._rvmUrl); player._rvmUrl = null; }
    resetCard(playingCard); playingCard = null;
  });

  // 11) K1 — cột phải (Xem trước + Xuất) dính theo cuộn từ 1200px.
  //  a) Nút nằm trong <summary> của thẻ gập (Làm mới, Huỷ tất cả) chỉ chạy nút,
  //     không mở/đóng thẻ.
  document.addEventListener("click", (e) => {
    const t = e.target instanceof Element ? e.target : null;
    if (t && t.closest("summary") && t.closest("button, a, input, select, textarea, label")) e.preventDefault();
  });
  //  b) Khung xem trước co theo chiều cao cửa sổ sao cho nút Xuất luôn nằm
  //     trong khung nhìn khi có thể (nội dung cao hơn thì cột phải cuộn riêng
  //     bên trong). Lỗi ở đây không được làm hỏng luồng xuất chính.
  //     .side-in là lớp cuộn/dính (K1); fallback .side cho DOM cũ.
  const side = $(".side-in") || $(".side");
  const frameEl = $("#frame-wrap");
  const exportCard = $("#card-export");
  const previewCard = $("#card-preview");
  let sideFrame = { w: -1, h: -1, top: -1 };
  function fitSide() {
    try {
      if (!side || !frameEl || !exportCard || !previewCard) return;
      const root = document.documentElement.style;
      if (!window.matchMedia("(min-width: 1200px)").matches) {
        if (sideFrame.w < 0) return;
        sideFrame = { w: -1, h: -1, top: -1 };
        root.removeProperty("--side-frame-w");
        root.removeProperty("--side-frame-h");
        return;
      }
      const top = (($(".topbar") || {}).offsetHeight || 60) + 14;
      const parts = getComputedStyle(frameEl).getPropertyValue("--frame-ar").split("/");
      const ratio = parts.length === 2 && Number(parts[1]) > 0 ? Number(parts[0]) / Number(parts[1]) : 9 / 16;
      const cs = getComputedStyle(previewCard);
      const pad = (parseFloat(cs.paddingTop) || 0) + (parseFloat(cs.paddingBottom) || 0);
      const gap = parseFloat(cs.rowGap) || 0;
      const head = previewCard.querySelector(".sec-head");
      const note = previewCard.querySelector(".safezone-note");
      const pv = $("#pv-frame");
      // Phần cố định của thẻ Xem trước: đệm, tiêu đề, ghi chú, nhóm khung (Nâng cao).
      const fixed = pad + gap + (head ? head.offsetHeight + (parseFloat(getComputedStyle(head).marginBottom) || 0) : 0)
        + (note ? note.offsetHeight + gap : 0)
        + (pv && pv.getBoundingClientRect().height > 0 ? pv.offsetHeight + gap : 0);
      // Chỗ còn lại = chiều cao cửa sổ - đỉnh dính - khoảng cách 2 thẻ - thẻ Xuất.
      const avail = window.innerHeight - top - 18;
      const between = parseFloat(getComputedStyle(side).rowGap) || 20;
      const room = avail - between - exportCard.offsetHeight - fixed;
      const fx = $("#auto-fx-field");
      const stats = previewCard.querySelector(".stats-strip");
      const shown = (el) => !!el && el.getBoundingClientRect().height > 0;
      const inner = previewCard.clientWidth - pad - 16; // nội dung trừ khoảng cách 2 cột
      const maxW = Math.max(72, Math.min(inner - 170, inner * 0.52)); // chừa chỗ cho ô + số liệu
      // Bề rộng khung đổi → cột bên cạnh rộng / hẹp → ô hiệu ứng + dải số liệu có thể
      // giấu thêm dòng, mà chiều cao khung lại lấy từ phần đó. Đo từ khung HẸP nhất
      // rồi nới dần tới khi ổn định (khung chỉ rộng thêm, tối đa 4 vòng) để kết quả
      // không phụ thuộc kích thước đang có trên màn hình.
      const cap = (n) => Math.min(Math.max(room, Math.min(n, 0.42 * window.innerHeight)), 0.6 * window.innerHeight);
      let w = 72;
      for (let i = 0; i < 4; i++) {
        root.setProperty("--side-frame-w", `${w}px`);
        // Phần nằm CẠNH khung (ô hiệu ứng + dải số liệu): khung cao tới mức này
        // không làm thẻ Xem trước cao thêm.
        const beside = (shown(fx) ? fx.offsetHeight : 0)
          + (shown(stats) ? (shown(fx) ? gap : 0) + stats.offsetHeight : 0);
        const next = Math.round(Math.min(cap(beside) * ratio, maxW));
        if (next <= w) break;
        w = next;
      }
      const h = Math.round(w / ratio);
      if (w === sideFrame.w && h === sideFrame.h && top === sideFrame.top) return;
      sideFrame = { w, h, top };
      root.setProperty("--sticky-top", `${top}px`);
      root.setProperty("--side-frame-w", `${w}px`);
      root.setProperty("--side-frame-h", `${h}px`);
    } catch { /* bố cục 2 cột chỉ là trình bày thêm — lỗi thì bỏ qua */ }
  }
  const fitLater = () => requestAnimationFrame(fitSide);
  window.addEventListener("resize", fitLater, { passive: true });
  if (window.ResizeObserver) {
    for (const el of [exportCard, previewCard]) {
      if (el) new ResizeObserver(fitLater).observe(el);
    }
  }
  if (frameEl) new MutationObserver(fitLater).observe(frameEl, { attributes: true, attributeFilter: ["style"] });
  const pvFrame = $("#pv-frame");
  if (pvFrame) pvFrame.addEventListener("toggle", fitLater);
  //  c) Job bắt đầu chạy / báo lỗi: khối tiến độ nằm dưới nút Xuất — cột phải
  //     có tràn thì cuộn xuống cuối để khối đó hiện ra (không tràn thì bỏ qua).
  const sideToEnd = () => {
    if (side && side.scrollHeight > side.clientHeight + 1) side.scrollTop = side.scrollHeight;
  };
  const progress = $("#progress-wrap");
  if (progress) new MutationObserver(sideToEnd).observe(progress, { attributes: true, attributeFilter: ["class", "style"] });
  const errorBox = $("#error-box");
  if (errorBox) new MutationObserver(sideToEnd).observe(errorBox, { childList: true, characterData: true });
  fitSide();
})();
