// queue.js — Hàng đợi (C4): polling tiến độ, vẽ thẻ job, nút xem/tải/huỷ.

import { bindAuthDownload } from "./api.js";
import { $, formatDuration, openVideoModal, pokeAuto, toast } from "./ui.js";
import { state } from "./state.js";
import { poll } from "./progress.js";
import { loadLibrary } from "./library.js";
import { etaSeconds, etaClock } from "./auto.js";
  const STATUS_TEXT = {
    queued: "Chờ…", running: "Đang chạy…", done: "Xong ✓",
    error: "Lỗi", cancelled: "Đã huỷ",
  };

  // Đơn vị đếm job con: "file" khi có phần chia (B2), không thì "preset".
  /** Đơn vị đếm job con: "file" khi có phần chia (B2), không thì "preset". */
  export function childUnit(children) {
    return (children || []).some((c) => c.part) ? "file" : "preset";
  }

  /** Vẽ thẻ job con (output từng preset) trong thẻ job cha.
   * `force` = vẽ NGAY cả khi focus đang nằm trong danh sách (dùng cho lần
   * cập nhật CUỐI — done/error/cancelled — nếu không, focus guard sẽ nuốt
   * mất nút Xem/Tải vì polling đã dừng, không còn vòng sau). */
  export function renderChildren(children, force) {
    const list = $("child-list");
    // Đang focus một nút trong danh sách (bàn phím) → không dựng lại DOM,
    // tránh mất focus mỗi 700 ms; vòng sau (sau khi rời focus) sẽ cập nhật.
    if (!force && list.contains(document.activeElement)) return;
    list.innerHTML = "";
    for (const c of children) {
      // B2: khoá job con — `<preset>.phanN` khi chia phần, không thì preset_id.
      const key = c.key || c.preset_id;
      const row = document.createElement("div");
      row.className = "child-row" + (c.status === "done" ? " done" : "") + (c.status === "error" ? " error" : "");

      const label = document.createElement("div");
      label.className = "c-label";
      label.textContent = c.label;
      if (c.part) {
        // Khoảng audio của phần này trên audio gốc: "0:00–8:20".
        const range = document.createElement("span");
        range.className = "c-range";
        range.textContent = ` · ${formatDuration(c.part.start)}–${formatDuration(c.part.end)}`;
        label.appendChild(range);
      }
      row.appendChild(label);

      const bar = document.createElement("div");
      bar.className = "c-bar";
      const fill = document.createElement("div");
      fill.className = "c-fill";
      fill.style.width = `${Math.round(c.progress || 0)}%`;
      bar.appendChild(fill);
      row.appendChild(bar);

      const status = document.createElement("div");
      status.className = "c-status";
      status.textContent = STATUS_TEXT[c.status] || c.status;
      row.appendChild(status);

      if (c.status === "done" && c.filename) {
        // C4: job con có thể thuộc job anh em (chế độ ghép) — URL theo job của nó.
        const jid = c.jobId || state.jobId;
        const view = document.createElement("button");
        view.type = "button";
        view.className = "out-view-btn";
        view.textContent = "▶ Xem";
        view.title = "Xem video ngay trong app";
        view.addEventListener("click", () => {
          openVideoModal(
            `Xem trước — ${c.label}`,
            `/api/jobs/${jid}/stream/${encodeURIComponent(key)}`,
            `/api/jobs/${jid}/download/${encodeURIComponent(key)}`,
          );
        });
        row.appendChild(view);
        const dl = document.createElement("a");
        dl.className = "c-dl";
        bindAuthDownload(dl, `/api/jobs/${jid}/download/${encodeURIComponent(key)}`);
        dl.textContent = "Tải ↓";
        row.appendChild(dl);
      } else {
        const spacer = document.createElement("div");
        row.appendChild(spacer);
      }
      if (c.error) {
        const err = document.createElement("div");
        err.className = "c-err";
        err.textContent = c.error;
        row.appendChild(err);
      }
      list.appendChild(row);
    }
  }

  // ======================================================= C4: hàng đợi
  let queueTimer = null;
  let queueBusy = false;
  const QUEUE_STATUS = {
    queued: "Chờ", running: "Đang chạy", done: "Xong ✓", error: "Lỗi", cancelled: "Đã huỷ",
  };
  /** Bắt đầu/nạp lại vòng polling hàng đợi. */
  export async function pollQueue() {
    if (queueBusy) return;
    queueBusy = true;
    try {
      let d;
      try {
        const res = await fetch("/api/queue");
        if (!res.ok) return;
        d = await res.json();
      } catch { return; }
      renderQueue(d);
      const active = (d.jobs || []).some((j) => j.status === "queued" || j.status === "running");
      if (active && !queueTimer) queueTimer = window.setInterval(pollQueue, 1500);
      if (!active && queueTimer) {
        window.clearInterval(queueTimer);
        queueTimer = null;
      }
    } finally {
      queueBusy = false;
    }
  }
  // K3: thời điểm UI thấy job lần đầu + tiến độ cao nhất đã thấy — để tính
  // ETA theo tốc độ thực tế và đảm bảo tiến độ hiển thị KHÔNG BAO GIỜ lùi.
  const jobFirstSeen = new Map();
  const jobMaxProgress = new Map();
  // Job đã thấy ở trạng thái done — dùng phát hiện "job vừa xong" để nạp lại
  // kho video và thu gọn giới thiệu (job Tiếp tục/Thử lại xong ngoài luồng xuất).
  const seenDoneJobs = new Set();

  function renderQueue(d) {
    const list = $("queue-list");
    if (!list) return;
    // Dọn bộ đếm ETA TRƯỚC guard focus — không thì khi focus nằm trong thẻ,
    // job đã biến mất vẫn ở lại trong Map mãi mãi.
    const ids = new Set((d.jobs || []).map((j) => j.id));
    for (const k of [...jobFirstSeen.keys()]) {
      if (!ids.has(k)) {
        jobFirstSeen.delete(k);
        jobMaxProgress.delete(k);
      }
    }
    const newlyDone = (d.jobs || []).filter((j) => j.status === "done" && !seenDoneJobs.has(j.id));
    for (const j of d.jobs || []) {
      if (j.status === "done") seenDoneJobs.add(j.id);
      else seenDoneJobs.delete(j.id);
    }
    // Giữ focus cho người dùng bàn phím (nút Huỷ / Tiếp tục / Tải).
    if (list.contains(document.activeElement)) {
      if (newlyDone.length) scheduleQueueRefreshOnBlur();
      return;
    }
    const jobs = (d.jobs || []).slice(0, 12);
    const running = (d.jobs || []).filter((j) => j.status === "running").length;
    const queued = (d.jobs || []).filter((j) => j.status === "queued").length;
    $("queue-hint").textContent =
      `Tối đa ${d.max_jobs} job chạy cùng lúc — đang chạy ${running}, đang chờ ${queued}.`;
    // K1: thẻ gập → số job hiện ngay ở tiêu đề (cùng nguồn với pill).
    const count = $("queue-count");
    if (count) count.textContent = running + queued > 0
      ? `${running + queued} job đang chạy`
      : ((d.jobs || []).length ? `${(d.jobs || []).length} job` : "");
    $("queue-cancel-all").style.display = running + queued > 0 ? "inline-flex" : "none";
    // Pill "N job đang chạy" trên header: CÙNG nguồn dữ liệu và CÙNG lần cập
    // nhật với thẻ hàng đợi — tính từ chính phản hồi GET /api/queue này (không
    // tự đếm riêng). N = job đang chạy + đang chờ; có job chờ thì ghi thêm.
    const pillText = $("pill-queue-text");
    if (pillText) {
      pillText.textContent = `${running + queued} job đang chạy` + (queued ? ` · ${queued} chờ` : "");
      $("pill-queue").classList.toggle("on", running + queued > 0);
    }
    list.innerHTML = "";
    if (!jobs.length) {
      list.innerHTML = '<div class="queue-empty">Chưa có job nào — job mới sẽ xếp hàng ở đây.</div>';
      return;
    }
    for (const j of jobs) {
      const row = document.createElement("div");
      row.className = "q-row " + j.status;
      const chip = document.createElement("span");
      chip.className = "q-chip " + j.status;
      chip.textContent = QUEUE_STATUS[j.status] || j.status;
      if (j.status === "queued" && j.queue_pos) chip.textContent += ` ${j.queue_pos}`;
      row.appendChild(chip);
      const label = document.createElement("span");
      label.className = "q-label";
      label.textContent = j.label || (j.preview ? "Bản xem thử" : "Job");
      row.appendChild(label);
      const bar = document.createElement("span");
      bar.className = "q-bar";
      const fill = document.createElement("i");
      fill.style.width = `${Math.round(j.progress || 0)}%`;
      bar.appendChild(fill);
      row.appendChild(bar);
      // K3: tiến độ hiển thị không lùi (giữ mức cao nhất đã thấy) + ETA
      // theo tốc độ thực tế kể từ lúc job bắt đầu chạy trên máy này.
      const seen = jobFirstSeen.get(j.id) || Date.now();
      jobFirstSeen.set(j.id, seen);
      const prog = Math.max(jobMaxProgress.get(j.id) || 0, j.progress || 0);
      jobMaxProgress.set(j.id, prog);
      const pct = document.createElement("span");
      pct.className = "q-pct";
      let pctText = `${Math.round(prog)}%`;
      if (j.status === "running") {
        const eta = etaSeconds((Date.now() - seen) / 1000, prog / 100);
        if (eta != null) pctText += ` · còn ~${etaClock(eta)}`;
      }
      pct.textContent = pctText;
      row.appendChild(pct);
      if (j.status === "queued" || j.status === "running") {
        row.appendChild(queueBtn("✖ Huỷ", `/api/jobs/${j.id}/cancel`, "POST", false));
      } else if (j.status === "error") {
        if ((j.children || []).some((c) => c.part)) {
          row.appendChild(queueBtn("▶ Tiếp tục các phần chưa xong", `/api/jobs/${j.id}/resume`, "POST", true, j.id));
        }
        row.appendChild(queueBtn("↻ Thử lại", `/api/jobs/${j.id}/retry`, "POST", true));
        row.appendChild(queueBtn("Xoá", `/api/jobs/${j.id}`, "DELETE", false));
      } else {
        if (j.status === "cancelled" && (j.children || []).some((c) => c.part)) {
          row.appendChild(queueBtn("▶ Tiếp tục các phần chưa xong", `/api/jobs/${j.id}/resume`, "POST", true, j.id));
        }
        if (j.status === "done") {
          // K3: job Tiếp tục/Thử lại xong ngoài luồng xuất cũng phải có nút
          // Xem/Tải ngay trong thẻ Hàng đợi (children đã mang key + filename).
          const firstDone = (j.children || []).find((c) => c.filename);
          if (firstDone) {
            const key = firstDone.key || firstDone.preset_id;
            const view = document.createElement("button");
            view.type = "button";
            view.className = "q-btn";
            view.textContent = "▶ Xem";
            view.addEventListener("click", () => {
              openVideoModal(
                `Xem — ${firstDone.label || j.label || "Output"}`,
                `/api/jobs/${j.id}/stream/${encodeURIComponent(key)}`,
                `/api/jobs/${j.id}/download/${encodeURIComponent(key)}`,
              );
            });
            row.appendChild(view);
          }
          const dlUrl = j.has_zip ? `/api/jobs/${j.id}/download`
            : (firstDone ? `/api/jobs/${j.id}/download/${encodeURIComponent(firstDone.key || firstDone.preset_id)}` : null);
          if (dlUrl) {
            const dl = document.createElement("a");
            dl.className = "q-btn";
            bindAuthDownload(dl, dlUrl);
            dl.textContent = "Tải ↓";
            row.appendChild(dl);
          }
        }
        row.appendChild(queueBtn("Xoá", `/api/jobs/${j.id}`, "DELETE", false));
      }
      list.appendChild(row);
    }
    // Job vừa chuyển sang done (Tiếp tục/Thử lại ở thẻ Hàng đợi) → nạp lại
    // kho video + pokeAuto("exported") như khi xuất bình thường.
    if (newlyDone.length) {
      loadLibrary();
      pokeAuto("exported");
    }
  }
  // Khi focus guard đã bỏ qua lần vẽ cuối: rời focus khỏi thẻ → vẽ lại NGAY.
  let queueBlurTimer = null;
  function scheduleQueueRefreshOnBlur() {
    if (queueBlurTimer) return;
    queueBlurTimer = setTimeout(() => {
      queueBlurTimer = null;
      pollQueue();
    }, 120);
  }
  $("queue-list").addEventListener("focusout", () => scheduleQueueRefreshOnBlur());
  function queueBtn(text, url, method, isRetry, jobId) {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "q-btn";
    b.textContent = text;
    b.addEventListener("click", async () => {
      b.disabled = true;
      try {
        const res = await fetch(url, { method });
        if (!res.ok) {
          const d = await res.json().catch(() => null);
          toast((d && d.error) || "Không làm được.", "err");
          b.disabled = false;
          return;
        }
        if (isRetry) {
          toast("Đã xếp lại job vào hàng đợi.", "info");
          // K3: job Tiếp tục/Thử lại cũng cần theo dõi tiến độ + nút tải như
          // job xuất: progress.js nghe sự kiện này và bật polling nếu đang rảnh.
          if (jobId) window.dispatchEvent(new CustomEvent("rvm:track-job", { detail: { id: jobId } }));
        }
      } catch {
        b.disabled = false;
        return;
      }
      pollQueue();
    });
    return b;
  }
  $("queue-cancel-all").addEventListener("click", async () => {
    if (!window.confirm("Huỷ MỌI job đang chờ + đang chạy?")) return;
    try {
      const res = await fetch("/api/queue/cancel-all", { method: "POST" });
      const d = await res.json();
      toast(`Đã huỷ ${d.cancelled || 0} job.`, "info");
    } catch { /* bỏ qua */ }
    pollQueue();
  });

  export function finishPolling() {
    if (state.pollTimer) {
      window.clearInterval(state.pollTimer);
      state.pollTimer = null;
    }
    $("btn-cancel").style.display = "none";
  }

  $("btn-cancel").addEventListener("click", async () => {
    if (!state.jobIds.length) return;
    try {
      // C4: huỷ MỌI job của lần xuất (chế độ ghép có nhiều job anh em).
      await Promise.all(state.jobIds.map((id) => fetch(`/api/jobs/${id}/cancel`, { method: "POST" })));
    } catch {
      // Bỏ qua: poll sẽ tự phát hiện trạng thái.
    } finally {
      pollQueue(); // pill header + thẻ hàng đợi cập nhật ngay khi bấm Huỷ
    }
  });

