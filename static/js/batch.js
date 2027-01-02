// batch.js — K5: Lô dự án (Batch Dashboard). Chọn nhiều dự án → xếp hàng render
// lần lượt (projects_ui.js gọi trackBatch); thẻ "Lô dự án" theo dõi tiến độ
// trực tiếp (poll 1,5 s khi còn job chạy/chờ), huỷ cả lô, tiếp tục phần chưa
// xong (kể cả sau khi app bị tắt) và xoá lô. Trạng thái lô nằm trên server
// (<data>/batches.json) nên mở lại trang vẫn thấy lô dở dang.

import { $, openVideoModal, toast } from "./ui.js";

  const STATUS_TEXT = {
    queued: "Chờ", running: "Đang chạy…", done: "Xong ✓", error: "Lỗi",
    cancelled: "Đã huỷ", interrupted: "Gián đoạn (app đã tắt giữa chừng)",
  };
  const LIVE = new Set(["queued", "running"]);
  const RESUMABLE = new Set(["interrupted", "error", "cancelled"]);
  const POLL_MS = 1500;

  let currentId = null;
  let timer = null;
  let busy = false;
  /** Có yêu cầu nạp lại tới trong lúc đang poll (đổi lô / bấm hành động) → chạy lại sau. */
  let again = false;
  let lastView = null;
  /** Đã thấy lô còn chạy/chờ trong đợt theo dõi này — chỉ báo "xong" khi đó,
   *  không báo lại mỗi lần mở trang cho lô đã kết thúc từ trước. */
  let seenLive = false;
  /** Id lô đã toast "xong" — chỉ báo một lần cho mỗi đợt chạy. */
  const announced = new Set();

  function liveCount(view) {
    return (view?.projects || []).filter((p) => LIVE.has(p.status)).length;
  }

  function showCard(show) {
    const card = $("card-batch");
    if (!card) return;
    card.hidden = !show;
    if (show) card.open = true;
  }

  function resetCard(text, keepOpen = false) {
    stop();
    currentId = null;
    lastView = null;
    seenLive = false;
    again = false;
    $("card-batch").open = !!keepOpen;
    $("batch-list").innerHTML = "";
    $("batch-hint").textContent = text;
    $("batch-actions").hidden = true;
    if ($("batch-count")) $("batch-count").textContent = "";
  }

  function render(view) {
    lastView = view;
    const list = $("batch-list");
    const hint = $("batch-hint");
    const actions = $("batch-actions");
    if (!view || !list) return;
    list.innerHTML = "";
    for (const p of view.projects || []) {
      const live = LIVE.has(p.status);
      const row = document.createElement("div");
      row.className = "q-row batch-row " + p.status + (live ? " live" : "");
      row.dataset.slug = p.slug;
      const chip = document.createElement("span");
      chip.className = "q-chip " + p.status;
      chip.textContent = STATUS_TEXT[p.status] || p.status;
      row.appendChild(chip);
      const label = document.createElement("span");
      label.className = "q-label";
      const name = document.createElement("button");
      name.type = "button";
      name.className = "batch-name";
      name.textContent = p.name || p.slug;
      name.title = live ? `Dự án đang chạy — mở sau khi xong` : `Mở dự án "${p.name || p.slug}"`;
      name.addEventListener("click", () => {
        if (live) return;
        document.dispatchEvent(new CustomEvent("rvm:open-project", { detail: { slug: p.slug, live } }));
      });
      label.appendChild(name);
      if (p.total_count) {
        const count = document.createElement("span");
        count.className = "c-range";
        // Đếm "job con" = file khi chia phần, preset khi không chia (như Hàng đợi).
        const unit = p.total_count > (p.job_ids?.length || 1) ? "file" : "preset";
        count.textContent = ` · ${p.done_count || 0}/${p.total_count} ${unit}`;
        label.appendChild(count);
      }
      row.appendChild(label);
      const bar = document.createElement("span");
      bar.className = "q-bar";
      const fill = document.createElement("i");
      fill.style.width = `${Math.round(p.progress || 0)}%`;
      bar.appendChild(fill);
      row.appendChild(bar);
      const pct = document.createElement("span");
      pct.className = "q-pct";
      pct.textContent = p.status === "done" ? "100%" : `${Math.round(p.progress || 0)}%`;
      row.appendChild(pct);
      if (p.status === "done" && p.job_ids?.length) {
        // Xem nhanh file đầu của dự án (job đầu, job con đầu đã xong).
        const viewBtn = document.createElement("button");
        viewBtn.type = "button";
        viewBtn.className = "q-btn";
        viewBtn.textContent = "▶ Xem";
        viewBtn.title = "Xem nhanh file đầu tiên của dự án trong app";
        viewBtn.addEventListener("click", () => previewFirst(p));
        row.appendChild(viewBtn);
      }
      list.appendChild(row);
      if (p.error && p.status !== "done") {
        const err = document.createElement("div");
        err.className = "batch-err";
        err.textContent = p.error;
        list.appendChild(err);
      }
    }
    const total = view.total || 0;
    const done = view.done || 0;
    const live = (view.queued || 0) + (view.running || 0);
    if (hint) {
      hint.textContent = total
        ? `${done}/${total} dự án xong · ${live ? `${live} đang chạy/chờ · ` : ""}${Math.round(view.progress || 0)}%` +
          (view.presets ? ` · preset: ${view.presets.join(", ")}` : "")
        : "Lô trống.";
    }
    const count = $("batch-count");
    if (count) count.textContent = live ? `${live} dự án đang chạy` : total ? `${total} dự án` : "";
    if (actions) {
      actions.hidden = total === 0;
      $("batch-cancel").hidden = live === 0;
      $("batch-resume").hidden = !(view.projects || []).some((p) => RESUMABLE.has(p.status));
      $("batch-delete").hidden = live > 0;
    }
    // Lô vừa kết thúc (đã thấy chạy, nay mọi dự án dừng) → toast một lần.
    if (live > 0) seenLive = true;
    if (total && live === 0 && seenLive && !announced.has(view.id)) {
      announced.add(view.id);
      const failed = (view.failed || 0) + (view.cancelled || 0) + (view.interrupted || 0);
      toast(
        failed ? `Lô kết thúc: ${done}/${total} dự án xong, ${failed} cần chạy lại` : `Lô xong: ${done}/${total} dự án.`,
        failed ? "info" : "ok",
        7000,
        failed && (view.projects || []).some((p) => RESUMABLE.has(p.status))
          ? [{ label: "Tiếp tục", onClick: () => act("/resume", null, view.id) }]
          : undefined,
      );
    }
  }

  async function previewFirst(p) {
    // Tìm job con đã xong đầu tiên rồi mở player (giống nút Xem của Hàng đợi).
    try {
      for (const jid of p.job_ids || []) {
        const res = await fetch(`/api/jobs/${jid}`);
        if (!res.ok) continue;
        const d = await res.json();
        const first = (d.children || []).find((c) => c.filename);
        if (!first) continue;
        const key = first.key || first.preset_id;
        openVideoModal(`Xem — ${first.label || p.name}`, `/api/jobs/${jid}/stream/${encodeURIComponent(key)}`,
          `/api/jobs/${jid}/download/${encodeURIComponent(key)}`);
        return;
      }
      toast("Dự án này không còn file để xem trong job (file vẫn còn trong Kho video).", "info");
    } catch {
      toast("Không mở được bản xem.", "err");
    }
  }

  async function refresh() {
    if (!currentId) return;
    if (busy) {
      again = true; // đang poll lô cũ → xong vòng này nạp lại đúng lô hiện tại
      return;
    }
    busy = true;
    const id = currentId;
    try {
      const res = await fetch(`/api/batches/${id}`);
      if (currentId !== id) return; // đã chuyển sang lô khác trong lúc chờ — bỏ kết quả cũ
      if (res.status === 404) {
        resetCard("Lô không còn (đã xoá, hoặc app chạy bằng thư mục dữ liệu khác).", true);
        return;
      }
      if (!res.ok) return;
      render(await res.json());
    } catch {
      /* mạng trục trặc — vòng sau thử lại */
    } finally {
      busy = false;
    }
    if (again) {
      again = false;
      refresh();
      return;
    }
    const live = liveCount(lastView);
    if (live && !timer) timer = window.setInterval(refresh, POLL_MS);
    if (!live && timer) stop();
  }

  /** Thông điệp lỗi của API (`{error: {code, message}}` hoặc chuỗi cũ). */
  function errorMessage(d) {
    const e = d && d.error;
    if (!e) return "Không làm được.";
    return typeof e === "object" ? e.message || "Lỗi không rõ." : String(e);
  }

  function stop() {
    if (timer) {
      window.clearInterval(timer);
      timer = null;
    }
  }

  /** Gửi hành động lên server. `id` mặc định là lô đang hiển thị; nút hành động
   *  khoá trong lúc gửi (bấm đúp không gửi hai lần). */
  async function act(path, confirmText, id = null, btn = null) {
    const target = id || currentId;
    if (!target) return null;
    if (confirmText && !window.confirm(confirmText)) return null;
    if (btn) btn.disabled = true;
    try {
      const res = await fetch(`/api/batches/${target}${path}`, { method: path ? "POST" : "DELETE" });
      const d = await res.json().catch(() => null);
      if (!res.ok) {
        toast(errorMessage(d), "err", 6000);
        return null;
      }
      if (path === "/cancel") toast(`Đã huỷ ${d.cancelled || 0} job của lô.`, "info");
      if (path === "/resume") {
        announced.delete(target); // đợt chạy mới → báo kết thúc lại một lần
        toast("Đã xếp lại các dự án chưa xong vào hàng đợi.", "ok");
      }
      if (!path) {
        resetCard("Đã xoá lô.");
        initBatch(); // còn lô khác → theo dõi lô gần nhất; không → thu thẻ
        return d;
      }
      if (target === currentId) refresh();
      return d;
    } catch {
      toast("Không làm được.", "err");
      return null;
    } finally {
      if (btn) btn.disabled = false;
    }
  }

  async function resumeBatch(btn) {
    return act("/resume", null, currentId, btn);
  }

  /** Theo dõi một lô: mở thẻ, vẽ ngay rồi poll tới khi mọi dự án dừng. */
  export async function trackBatch(id) {
    if (!id) return;
    announced.delete(id);
    currentId = id;
    seenLive = false;
    stop();
    showCard(true);
    $("batch-hint").textContent = "Đang tải lô…";
    await refresh();
  }

  /** Lúc mở trang (hoặc sau khi xoá lô): nạp lại lô gần nhất còn dở dang (app
   *  tắt giữa chừng) hoặc lô gần nhất để người dùng thấy nút Tiếp tục / file
   *  đã xong; không còn lô nào → giấu thẻ. */
  export async function initBatch() {
    try {
      const res = await fetch("/api/batches");
      if (!res.ok) return;
      const d = await res.json();
      const items = Array.isArray(d.batches) ? d.batches : [];
      if (!items.length) {
        resetCard("Chưa có lô nào.");
        showCard(false);
        return;
      }
      const pending = items.find((b) => (b.queued || 0) + (b.running || 0) + (b.interrupted || 0) > 0);
      trackBatch((pending || items[0]).id);
    } catch {
      /* server bận — bỏ qua */
    }
  }

  $("batch-cancel")?.addEventListener("click", (e) => act("/cancel", "Huỷ MỌI job đang chạy / đang chờ của lô?", null, e.currentTarget));
  $("batch-resume")?.addEventListener("click", resumeBatch);
  $("batch-delete")?.addEventListener("click", (e) => act("", "Xoá lô khỏi danh sách? (Job và file đã xuất không bị đụng.)", null, e.currentTarget));
