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
  let queueRerun = false;
  const QUEUE_STATUS = {
    queued: "Chờ", running: "Đang chạy", done: "Xong ✓", error: "Lỗi", cancelled: "Đã huỷ",
  };
  /** Bắt đầu/nạp lại vòng polling hàng đợi. */
  export async function pollQueue() {
    // Đang có vòng poll bay thì NHỚ chạy lại một lần khi vòng đó xong. Trước
    // đây gọi lúc đang bay bị bỏ luôn → ngay sau khi bấm Huỷ / Tiếp tục, thẻ
    // job phải đợi nhịp 1,5s kế tiếp (hoặc vẽ lại bằng dữ liệu CŨ của vòng đang
    // bay) mới đổi trạng thái. Chạy lại đúng 1 lần cho mỗi lần gọi bị trùng.
    if (queueBusy) { queueRerun = true; return; }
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
      if (queueRerun) { queueRerun = false; pollQueue(); }
    }
  }
  // K3: thời điểm UI thấy job lần đầu + tiến độ cao nhất đã thấy — để tính
  // ETA theo tốc độ thực tế và đảm bảo tiến độ hiển thị KHÔNG BAO GIỜ lùi.
  const jobFirstSeen = new Map();
  const jobMaxProgress = new Map();
  // Job đã thấy ở trạng thái done — dùng phát hiện "job vừa xong" để nạp lại
  // kho video và thu gọn giới thiệu (job Tiếp tục/Thử lại xong ngoài luồng xuất).
  const seenDoneJobs = new Set();
  // 0.10: job đang thấy ở trạng thái sống (queued/running) — để nhận ra khoảnh
  // khắc nó VỪA dừng vì huỷ/lỗi (phát hiện chuyển trạng thái, không phải trạng
  // thái tĩnh — trang mở ra khi job đã huỷ sẵn thì không toast lại).
  const seenLiveJobs = new Set();
  // Job đã mở rộng thẻ + toast "Đã huỷ/lỗi — N/M phần xong" cho đợt dừng này;
  // job chạy lại (Tiếp tục/Thử lại) → xoá để đợt dừng sau được báo lại.
  const announcedResumeJobs = new Set();

  // "▶ Tiếp tục các phần chưa xong" chỉ có nghĩa khi job bị HUỶ / LỖI có phần
  // đã XONG (≥ 1): những phần còn lại mới là "chưa xong". Chưa có phần nào
  // xong → không có gì để tiếp tục → không hiện nút (job lỗi vẫn còn "↻ Thử
  // lại", job huỷ còn "Xoá"); job không chia phần (không có part) → không hiện.
  export function canResumeParts(j) {
    return !!j && (j.status === "cancelled" || j.status === "error")
      && (j.children || []).some((c) => c && c.part && c.status === "done");
  }

  /** Bấm "Tiếp tục các phần chưa xong" (nút trên thẻ job HOẶC nút trong
   * toast "Đã huỷ — N/M phần xong"): POST /resume → theo dõi tiến độ job
   * như một lần xuất (rvm:track-job) + vẽ lại thẻ. Trả về true khi đã xếp
   * lại vào hàng đợi. */
  export async function resumeJob(id) {
    try {
      const res = await fetch(`/api/jobs/${id}/resume`, { method: "POST" });
      if (!res.ok) {
        const d = await res.json().catch(() => null);
        toast((d && d.error) || "Không làm được.", "err");
        return false;
      }
      toast("Đã xếp lại job vào hàng đợi.", "info");
      // K3: theo dõi tiến độ như job xuất — progress.js nghe sự kiện này và
      // bật polling nếu đang rảnh.
      window.dispatchEvent(new CustomEvent("rvm:track-job", { detail: { id } }));
      pollQueue();
      return true;
    } catch {
      toast("Không làm được.", "err");
      return false;
    }
  }

  // Thẻ job vừa được bấm nút Huỷ / Tiếp tục / Thử lại trong danh sách: id +
  // trạng thái lúc bấm. Vòng poll KẾ TIẾP thấy trạng thái đã đổi thì vẽ lại
  // NGAY (focus guard không được nuốt lần vẽ đó — polling chỉ chạy 1,5s/lần và
  // dừng hẳn khi không còn job chạy) rồi trả focus về đúng thẻ cho người dùng
  // bàn phím. Quá 15s mà trạng thái không đổi (thao tác không có hiệu lực)
  // hoặc job đã rời danh sách thì quên.
  let actedJob = null;
  const ACTED_TTL_MS = 15000;
  // Thẻ đang giữ focus do ta trả về sau thao tác (Huỷ / Tiếp tục / Thử lại).
  // Focus guard KHÔNG được đứng hình chính thẻ đó: trong lúc job chạy lại tiến
  // độ của nó phải cập nhật như thường, và khi job xong thẻ phải kịp chuyển
  // sang "Xong ✓" + nút Xem/Tải (nếu chờ rời focus mới vẽ, người dùng chuột
  // nhìn thẻ đứng yên ở "Đang chạy 0%" dù job đã xong). Mỗi lần vẽ lại, focus
  // được đặt lại vào đúng nút tương ứng của thẻ, không cuộn trang. Người dùng
  // tự rời focus (Tab, bấm chỗ khác) → thôi theo thẻ, focus guard về lại như cũ.
  let followJob = null;
  const isLiveJob = (j) => !!j && (j.status === "queued" || j.status === "running");
  // Đang CHỦ ĐỘNG rời focus khỏi danh sách trước khi dựng lại DOM. Chromium
  // bắn blur + focusout cả khi phần tử đang focus bị gỡ khỏi DOM / bị disable
  // (sửa focus tự động, relatedTarget = null, target vẫn còn isConnected) —
  // không thể phân biệt với người dùng bấm ra nền trang theo sự kiện, nên
  // đánh dấu lúc ta tự làm.
  let refit = false;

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
    // Job rời danh sách (xoá) → quên luôn mốc "đã thấy sống"/"đã báo".
    for (const k of [...seenLiveJobs]) if (!ids.has(k)) seenLiveJobs.delete(k);
    for (const k of [...announcedResumeJobs]) if (!ids.has(k)) announcedResumeJobs.delete(k);
    const newlyDone = (d.jobs || []).filter((j) => j.status === "done" && !seenDoneJobs.has(j.id));
    for (const j of d.jobs || []) {
      if (j.status === "done") seenDoneJobs.add(j.id);
      else seenDoneJobs.delete(j.id);
    }
    // 0.10: nhận ra job VỪA chuyển từ đang chạy → huỷ/lỗi khi đã có ≥ 1 phần
    // xong: tự mở rộng thẻ Hàng đợi, cuộn tới job và toast "Đã huỷ — N/M phần
    // xong" kèm nút "Tiếp tục" (nút không nằm trong phần đang thu gọn). Tính
    // TRƯỚC guard focus để sự kiện không bị nuốt khi focus đang nằm trong
    // danh sách; vẽ đợt này cũng được ép qua guard (thẻ job phải có nút ngay).
    const resumableEvents = [];
    for (const j of d.jobs || []) {
      if (isLiveJob(j)) {
        seenLiveJobs.add(j.id);
        announcedResumeJobs.delete(j.id);
        continue;
      }
      if (announcedResumeJobs.has(j.id) || !seenLiveJobs.has(j.id) || !canResumeParts(j)) continue;
      const parts = (j.children || []).filter((c) => c && c.part);
      resumableEvents.push({
        id: j.id,
        error: j.status === "error",
        n: parts.filter((c) => c.status === "done").length,
        m: parts.length,
      });
      announcedResumeJobs.add(j.id);
    }
    if (actedJob && (Date.now() - actedJob.at > ACTED_TTL_MS || !ids.has(actedJob.id))) actedJob = null;
    const acted = actedJob
      ? (d.jobs || []).find((j) => j.id === actedJob.id && j.status !== actedJob.from) || null
      : null;
    // Giữ focus cho người dùng bàn phím (nút Huỷ / Tiếp tục / Tải) — trừ đúng
    // thẻ vừa được bấm nút mà trạng thái đã đổi (vẽ lại luôn), thẻ đang giữ
    // focus do ta trả về (thẻ đó, cùng các thẻ khác, phải cập nhật tiếp), và
    // đợt vẽ có job vừa dừng huỷ/lỗi còn phần chưa xong (phải ra nút ngay).
    const activeEl = document.activeElement;
    const focusRow = list.contains(activeEl) ? activeEl.closest(".q-row") : null;
    const followed = followJob ? (d.jobs || []).find((j) => j.id === followJob) : null;
    const follow = !!(focusRow && followed && focusRow.dataset.id === followJob);
    if (focusRow && !acted && !follow && !resumableEvents.length) {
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
    // Focus còn trong danh sách (thẻ được vẽ lại dù có focus: thẻ vừa thao tác
    // hoặc thẻ đang được theo) → chủ động blur TRƯỚC khi gỡ nút cũ, để
    // focusout sinh ra là của ta (xem refit) chứ không bị coi là người dùng rời đi.
    if (list.contains(document.activeElement)) {
      refit = true;
      try { document.activeElement.blur(); } finally { refit = false; }
    }
    list.innerHTML = "";
    if (!jobs.length) {
      list.innerHTML = '<div class="queue-empty">Chưa có job nào — job mới sẽ xếp hàng ở đây.</div>';
      return;
    }
    for (const j of jobs) {
      const row = document.createElement("div");
      row.className = "q-row " + j.status;
      row.dataset.id = j.id;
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
        row.appendChild(queueBtn("✖ Huỷ", `/api/jobs/${j.id}/cancel`, "POST", { job: j.id, from: j.status }));
      } else if (j.status === "error") {
        if (canResumeParts(j)) {
          row.appendChild(queueBtn("▶ Tiếp tục các phần chưa xong", `/api/jobs/${j.id}/resume`, "POST",
            { retry: true, track: j.id, job: j.id, from: j.status, resume: true }));
        }
        row.appendChild(queueBtn("↻ Thử lại", `/api/jobs/${j.id}/retry`, "POST",
          { retry: true, job: j.id, from: j.status }));
        row.appendChild(queueBtn("Xoá", `/api/jobs/${j.id}`, "DELETE"));
      } else {
        if (canResumeParts(j)) {
          row.appendChild(queueBtn("▶ Tiếp tục các phần chưa xong", `/api/jobs/${j.id}/resume`, "POST",
            { retry: true, track: j.id, job: j.id, from: j.status, resume: true }));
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
        row.appendChild(queueBtn("Xoá", `/api/jobs/${j.id}`, "DELETE"));
      }
      list.appendChild(row);
    }
    // Thẻ vừa được bấm nút đã đổi trạng thái (huỷ xong, xếp lại hàng…) → focus
    // về nút Tiếp tục nếu có, không thì nút đầu tiên không phá huỷ của thẻ.
    if (acted) {
      actedJob = null;
      followJob = focusActedRow(acted.id) ? acted.id : null;
    } else if (follow) {
      focusActedRow(followJob, true);
    }
    if (followJob && !isLiveJob((d.jobs || []).find((j) => j.id === followJob))) followJob = null;
    // 0.10: job vừa dừng huỷ/lỗi còn phần chưa xong → tự MỞ RỘNG thẻ Hàng đợi
    // (nút "Tiếp tục các phần chưa xong" không nằm trong phần thu gọn), cuộn
    // tới đúng job đó, và toast kèm nút "Tiếp tục" (nút thứ hai luôn nhìn thấy
    // được, dù người dùng đang ở đâu trên trang). Chỉ báo 1 lần cho mỗi đợt
    // dừng — các vòng polling sau không toast lại.
    for (const ev of resumableEvents) {
      const card = $("card-queue");
      if (card) card.open = true;
      const row = list.querySelector(`.q-row[data-id="${CSS.escape(String(ev.id))}"]`);
      if (row) row.scrollIntoView({ behavior: "smooth", block: "center" });
      toast(
        ev.error ? `Lỗi — ${ev.n}/${ev.m} phần xong` : `Đã huỷ — ${ev.n}/${ev.m} phần xong`,
        "info",
        9000,
        [{ label: "Tiếp tục", onClick: () => resumeJob(ev.id) }],
      );
    }
    // Job vừa chuyển sang done (Tiếp tục/Thử lại ở thẻ Hàng đợi) → nạp lại
    // kho video + pokeAuto("exported") như khi xuất bình thường.
    if (newlyDone.length) {
      loadLibrary();
      pokeAuto("exported");
    }
  }
  // Trả focus về thẻ job vừa được thao tác: ưu tiên nút "Tiếp tục các phần
  // chưa xong" (ngay sau Huỷ) cho người dùng bàn phím; không bao giờ tự đặt
  // focus lên "Xoá" (bấm Enter lần nữa sẽ xoá job) mà đặt lên chính thẻ.
  // Chỉ khi focus còn trong danh sách hoặc đã rơi về <body> (nút vừa bấm bị
  // disable làm mất focus) — người dùng đã bấm sang ô khác thì không giật lại.
  // `preventScroll` cho lần đặt lại sau mỗi lần vẽ (người dùng có thể đã cuộn
  // trang đi chỗ khác). Trả về true nếu focus đã thực sự đặt vào thẻ.
  function focusActedRow(id, preventScroll) {
    const list = $("queue-list");
    const active = document.activeElement;
    if (!list.contains(active) && active !== document.body) return false;
    const row = list.querySelector(`.q-row[data-id="${CSS.escape(String(id))}"]`);
    if (!row) return false;
    const opts = preventScroll ? { preventScroll: true } : undefined;
    const target = row.querySelector(".q-btn.resume") || row.querySelector(".q-btn:not(.destructive)");
    if (target) { target.focus(opts); return document.activeElement === target; }
    row.tabIndex = -1;
    row.focus(opts);
    return document.activeElement === row;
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
  // Người dùng tự rời focus khỏi thẻ (Tab, bấm chỗ khác) → thôi theo thẻ đó —
  // lần vẽ sau không tự giật focus về nút họ vừa rời, và vẽ lại ngay lần cuối
  // mà focus guard đã bỏ qua. Hai trường hợp KHÔNG phải người dùng rời đi:
  // focus rơi do ta chủ động blur trước khi vẽ (refit), hoặc do nút vừa bấm bị
  // disable (Chromium bắn focusout lúc sửa focus tự động) — lần vẽ sau thao tác
  // sẽ tự trả focus về đúng thẻ.
  $("queue-list").addEventListener("focusout", (e) => {
    const t = e.target;
    if (refit || (t instanceof HTMLElement && t.disabled === true)) return;
    followJob = null;
    scheduleQueueRefreshOnBlur();
  });
  // `o` = { job: id thẻ, from: trạng thái lúc bấm, retry: job được xếp lại,
  //         track: id cần theo dõi tiến độ, resume: là nút Tiếp tục }.
  function queueBtn(text, url, method, o = {}) {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "q-btn";
    b.textContent = text;
    if (o.resume) b.classList.add("resume");
    if (method === "DELETE") b.classList.add("destructive");
    b.addEventListener("click", async () => {
      b.disabled = true;
      // Nút "Tiếp tục các phần chưa xong" — dùng chung resumeJob() với nút
      // Tiếp tục trong toast (cùng 1 đường POST /resume + theo dõi tiến độ).
      if (o.resume) {
        if (await resumeJob(o.track)) {
          actedJob = { id: o.job, from: o.from || "", at: Date.now() };
        } else {
          b.disabled = false;
        }
        return;
      }
      try {
        const res = await fetch(url, { method });
        if (!res.ok) {
          const d = await res.json().catch(() => null);
          toast((d && d.error) || "Không làm được.", "err");
          b.disabled = false;
          return;
        }
        if (o.retry) {
          toast("Đã xếp lại job vào hàng đợi.", "info");
          // K3: job Tiếp tục/Thử lại cũng cần theo dõi tiến độ + nút tải như
          // job xuất: progress.js nghe sự kiện này và bật polling nếu đang rảnh.
          if (o.track) window.dispatchEvent(new CustomEvent("rvm:track-job", { detail: { id: o.track } }));
        }
        if (o.job) actedJob = { id: o.job, from: o.from || "", at: Date.now() };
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

