// ui.js — Tiện ích DOM ($, format…), toast, error box, stats, hero, hộp xem video, theme sáng/tối.

import { bindAuthDownload, mediaUrl } from "./api.js";
import { state } from "./state.js";
import { discardPreviewJob } from "./preview.js";
import { clock } from "./auto.js";
  export function $(id) { return document.getElementById(id); }
  // ======================================================= tiện ích
  // 0.8: dùng hệ 1000 (KB/MB/GB thập phân) — cùng đơn vị với backend
  // (storage/project tính 1 GB = 1 000 000 000 byte). Dưới 10 đơn vị hiện 2
  // chữ số thập phân cho chính xác, từ 10 trở lên hiện 1 chữ số cho gọn.
  /** Đổi byte thành chuỗi KB/MB/GB thập phân (1 KB = 1000 B). */
  export function formatBytes(bytes) {
    if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
    const units = ["B", "KB", "MB", "GB"];
    let i = 0;
    while (bytes >= 1000 && i < units.length - 1) { bytes /= 1000; i++; }
    // Số tròn (5 GB, 1 KB) không cần chữ số thập phân; số lẻ thì giữ 1–2.
    const digits = i === 0 || Number.isInteger(bytes) ? 0 : (bytes < 10 ? 2 : 1);
    return `${bytes.toFixed(digits)} ${units[i]}`;
  }
  /** Đổi giây thành chuỗi thời lượng "m:ss" (dưới 1 giờ) / "h:mm:ss" (từ 1 giờ)
   *  — hàm duy nhất cho thẻ file, thanh điểm cắt, cảnh báo, thống kê, hàng đợi.
   *  Làm tròn TỔNG giây TRƯỚC khi tách (auto.js clock) nên không bao giờ ra
   *  "0:60"/"60:00": 59.5 → "1:00", 179.99 → "3:00", 3599.6 → "1:00:00". */
  export function formatDuration(sec) {
    return clock(sec);
  }
  /** Đồng bộ aria-checked cho nhóm nút chọn (seg-row) — gọi sau mỗi lần đổi
   * lựa chọn; trình đọc màn hình cần trạng thái radio này mới báo được. */
  export function syncSegAria(row) {
    if (!row) return;
    row.querySelectorAll(".seg-btn").forEach((b) =>
      b.setAttribute("aria-checked", String(b.classList.contains("selected"))));
  }
  /** Gắn role radiogroup/radio cho các nhóm chọn dạng seg-row (một lần lúc nạp). */
  (function initSegAria() {
    for (const id of ["fit-row", "sub-source-row", "txt-position", "wm-kind", "th-pos-row"]) {
      const row = document.getElementById(id);
      if (!row) continue;
      row.setAttribute("role", "radiogroup");
      row.querySelectorAll(".seg-btn").forEach((b) => {
        b.setAttribute("role", "radio");
        b.setAttribute("aria-checked", String(b.classList.contains("selected")));
      });
    }
  })();
  /** Thoát ký tự đặc biệt để chèn HTML an toàn. */
  export function escapeHtml(s) {
    return s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
  }

  // ======================================================= icon
  /** Icon SVG nội tuyến từ sprite `#i-*` trong index.html (thay emoji — nét theo
   *  màu chữ, cùng cỡ 1em). Chỉ dùng cho innerHTML; textContent vẫn là chữ. */
  export function icon(name, cls = "ico") {
    return `<svg class="${cls}" aria-hidden="true"><use href="#i-${name}"/></svg>`;
  }

  // ======================================================= toast
  const TOAST_ICON = { ok: icon("check"), err: icon("alert"), info: icon("info") };
  /** Hiện thông báo ngắn (ok/err/info), có nút hành động tuỳ chọn. */
  export function toast(msg, type = "info", ms = 3400, actions = null) {
    const root = $("toast-root");
    const el = document.createElement("div");
    el.className = `toast ${type}`;
    // M7: toast có thể kèm nút hành động (vd. "Xem" / "Tải" khi xuất xong).
    let actionsHtml = "";
    if (actions && actions.length) {
      actionsHtml = `<span class="t-actions">${actions
        .map((a, i) => `<button type="button" class="t-btn" data-ti="${i}">${escapeHtml(a.label)}</button>`)
        .join("")}</span>`;
    }
    el.innerHTML = `<span class="t-icon">${TOAST_ICON[type] || TOAST_ICON.info}</span><span class="t-msg">${escapeHtml(msg)}</span>${actionsHtml}`;
    if (actions && actions.length) {
      el.querySelectorAll(".t-btn").forEach((btn) => {
        btn.addEventListener("click", () => {
          const a = actions[Number(btn.dataset.ti)];
          if (a && typeof a.onClick === "function") a.onClick();
          el.remove();
        });
      });
    }
    root.appendChild(el);
    // Có nút thì giữ lâu hơn để kịp bấm.
    const life = actions && actions.length ? Math.max(ms, 9000) : ms;
    setTimeout(() => {
      el.classList.add("out");
      setTimeout(() => el.remove(), 260);
    }, life);
  }

  // ======================================================= error box
  export function showError(msg) {
    const box = $("error-box");
    box.textContent = msg;
    box.classList.add("show");
    box.style.display = "block";
    toast(msg, "err", 5200);
  }
  export function hideError() {
    const box = $("error-box");
    box.classList.remove("show");
    box.style.display = "none";
  }

  export async function fetchRetry(url, tries = 4) {
    let lastErr;
    for (let i = 0; i < tries; i++) {
      try {
        const res = await fetch(url);
        if (!res.ok) throw new Error(`HTTP ${res.status}`);
        return await res.json();
      } catch (e) {
        lastErr = e;
        await new Promise((r) => setTimeout(r, 400 * (i + 1)));
      }
    }
    throw lastErr;
  }

  // ======================================================= stats (var — được bọc ở cuối file để thêm hero+mobilebar)
  /** Cập nhật thanh số liệu (clip, thời lượng, audio, preset). */
  export var updateStats = function updateStats() {
    $("stat-clips").textContent = state.clips.length;
    const total = state.clips.reduce((s, c) => s + (c.duration || 0), 0);
    $("stat-duration").textContent = formatDuration(total);
    $("stat-audio").textContent = state.audioFiles.length
      ? `${formatDuration(state.audioDuration)}${state.audioFiles.length > 1 ? ` (${state.audioFiles.length})` : ""}${state.audioFiles.some((a) => a.trim) ? " · sau trim" : ""}`
      : "0:00";
    $("stat-presets").textContent = state.selectedPresets.size;
  };

  // ======================================================= auto: bắc cầu cho quy tắc tự động
  // Mô-đun cũ không import trực tiếp auto_rules.js (tránh vòng import): gọi
  // pokeAuto khi đầu vào đổi; auto_rules.js nghe sự kiện rồi chạy lại quy tắc.
  export function pokeAuto(kind) {
    document.dispatchEvent(new CustomEvent("rvm:auto", { detail: { kind: kind || "change" } }));
  }
  // autoPlan() của auto_rules.js là MỘT nguồn dựng cả thẻ "Tóm tắt tự động" lẫn
  // options gửi server. export.js / preview.js nạp TRƯỚC auto_rules.js nên không
  // import ngược được (vòng import): auto_rules.js ghi hàm vào đây, các nơi dựng
  // request (xuất, xem thử, lưu template / dự án) lấy qua autoPlanNow().
  let autoPlanFn = null;
  export function registerAutoPlan(fn) {
    autoPlanFn = fn;
  }
  export function autoPlanNow() {
    if (!autoPlanFn) throw new Error("autoPlan chưa sẵn sàng — auto_rules.js chưa nạp xong");
    return autoPlanFn();
  }

  // ======================================================= H1: hero tự co khi đã có việc làm
  function updateHero() {
    const hero = $("hero");
    if (!hero) return;
    // Cơ bản: giới thiệu 3 bước chỉ thu gọn sau lần xuất thành công đầu tiên; Nâng cao: như cũ.
    const compact = state.clips.length > 0 && !(state.uiMode === "basic" && !state.introDone);
    hero.classList.toggle("compact", compact);
    const reIntro = $("auto-intro-toggle");
    if (reIntro) reIntro.hidden = !(state.uiMode === "basic" && state.introDone);
  }

  // Hook vào hàm cập nhật sẵn có mà không sửa logic: bọc updateStats.
  const _updateStats = updateStats;
  updateStats = function () { _updateStats(); updateHero(); };

  // ======================================================= video modal
  // M7: hộp xem video — đóng bằng Esc / nền / nút X; trả focus về nút đã mở.
  let videoModalOpener = null;
  let videoModalSeq = 0;
  /** Mở hộp xem video với URL stream/download. */
  export function openVideoModal(title, streamUrl, downloadUrl) {
    videoModalOpener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const seq = ++videoModalSeq;
    // C3: mỗi lần mở là một video khác — xoá nhãn/ghi chú của bản xem thử trước.
    $("video-modal-title").textContent = title;
    $("video-modal-badge").hidden = true;
    $("video-modal-note").hidden = true;
    $("video-modal-dl").style.display = "";
    const player = $("video-modal-player");
    player.removeAttribute("src");
    mediaUrl(streamUrl)
      .then((u) => {
        // Hộp đã đóng/mở video khác trong lúc chờ tải → bỏ qua kết quả cũ.
        if (seq !== videoModalSeq) return;
        player.src = u;
        player.load();
        player.play().catch(() => { /* autoplay bị chặn — người dùng bấm play */ });
      })
      .catch((e) => toast(`Không tải được video: ${e.message}`, "err"));
    const dl = $("video-modal-dl");
    bindAuthDownload(dl, downloadUrl);
    $("video-modal").hidden = false;
    $("video-modal-close").focus();
  }
  // Focus trap cho hộp xem (role=dialog aria-modal): Tab không được đi ra
  // nền phía sau — người dùng bàn phím / trình đọc màn hình không lạc mất.
  document.addEventListener("keydown", (e) => {
    if (e.key !== "Tab" || $("video-modal").hidden) return;
    const box = document.querySelector("#video-modal .modal-box");
    if (!box) return;
    const focusables = [...box.querySelectorAll("button, a[href], video, input, select, textarea")]
      .filter((el) => !el.hidden && el.offsetParent !== null);
    if (!focusables.length) return;
    const first = focusables[0], last = focusables[focusables.length - 1];
    if (e.shiftKey && document.activeElement === first) {
      e.preventDefault(); last.focus();
    } else if (!e.shiftKey && document.activeElement === last) {
      e.preventDefault(); first.focus();
    } else if (!box.contains(document.activeElement)) {
      e.preventDefault(); first.focus();
    }
  });
  export function closeVideoModal() {
    const player = $("video-modal-player");
    player.pause();
    player.removeAttribute("src");
    player.load();
    // Blob URL của video vừa xem có thể vài trăm MB — thu hồi. Báo qua sự kiện
    // vì api.js (nơi định nghĩa) import từ ui.js: import ngược tạo chu trình
    // từng gây lỗi TDZ làm trang trắng.
    window.dispatchEvent(new CustomEvent("rvm:media-close"));
    $("video-modal").hidden = true;
    discardPreviewJob(); // C3: đóng hộp xem bản xem thử → xoá file tạm ngay
    // Trả focus về phần tử đã mở hộp (nút Xem / item kho) — không mất chỗ.
    // Phần tử đã bị gỡ khỏi DOM (vd. danh sách kho nạp lại) → về nút Xuất.
    if (videoModalOpener && document.contains(videoModalOpener)) {
      videoModalOpener.focus();
    } else {
      const fallback = $("btn-export");
      if (fallback) fallback.focus();
    }
    videoModalOpener = null;
  }
  // C3: hộp xem bản xem thử — nhãn "Bản xem thử", không có nút tải (file tạm).
  /** C3: hộp xem bản xem thử — nhãn "Bản xem thử", không có nút tải (file tạm). */
  export function openPreviewModal(title, streamUrl) {
    openVideoModal(title, streamUrl, "#");
    $("video-modal-badge").hidden = false;
    $("video-modal-note").textContent = "Bản xem thử 10 giây ở độ phân giải thấp — file tạm tự xoá sau 10 phút, không lưu vào kho video.";
    $("video-modal-note").hidden = false;
    $("video-modal-dl").style.display = "none";
  }

  // C3: dòng "Encoder video: …" trong log job (dưới danh sách preset).
  /** C3: dòng "Encoder video: …" trong log job (dưới danh sách preset). */
  export function showJobEncoder(enc) {
    const el = $("job-encoder");
    if (!enc) {
      el.classList.remove("show");
      return;
    }
    const known = state.encoders.find((e) => e.id === enc);
    el.textContent = `Encoder video: ${known ? known.label : enc}${state.jobIsPreview ? " · bản xem thử (mức chất lượng nhanh)" : ""}`;
    el.classList.add("show");
  }

  // ======================================================= H6: theme sáng/tối
  (function initTheme() {
    const btn = $("btn-theme");
    const saved = localStorage.getItem("rvm-theme");
    const preferLight = window.matchMedia && window.matchMedia("(prefers-color-scheme: light)").matches;
    const apply = (t) => {
      document.documentElement.dataset.theme = t;
      btn.innerHTML = icon(t === "light" ? "sun" : "moon");
      localStorage.setItem("rvm-theme", t);
    };
    apply(saved || (preferLight ? "light" : "dark"));
    btn.addEventListener("click", () => {
      apply(document.documentElement.dataset.theme === "light" ? "dark" : "light");
    });
  })();
