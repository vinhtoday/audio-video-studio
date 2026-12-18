// progress.js — Tiến độ job (p1): polling job đang chọn, gộp kết quả nhiều job khi ghép tuần tự.

import { bindAuthDownload, triggerDownload } from "./api.js";
import { $, openPreviewModal, openVideoModal, showError, showJobEncoder, toast } from "./ui.js";
import { state } from "./state.js";
import { discardPreviewJob } from "./preview.js";
import { refreshExportButton } from "./export.js";
import { childUnit, finishPolling, pollQueue, renderChildren } from "./queue.js";
import { loadLibrary } from "./library.js";
import { pokeAuto } from "./ui.js";

  // K3: bấm "Tiếp tục các phần chưa xong" / "Thử lại" ở thẻ Hàng đợi →
  // theo dõi tiến độ job đó như một job xuất (nút tải, kho tự nạp khi xong).
  // Chỉ bật khi chưa có vòng poll tiến độ nào đang chạy — không cướp polling
  // của lần xuất đang chạy. Job đứng trong state.jobIds mà vòng poll đã dừng
  // (xong / huỷ / lỗi) thì vẫn phải bật lại: Tiếp tục ngay sau khi huỷ chính
  // job này, thẻ tiến độ phải chạy tiếp chứ không đứng ở "Đã huỷ." với danh
  // sách phần của lúc huỷ. Việc "đang theo dõi" nhìn vào pollTimer, không
  // vào jobIds (finishPolling không xoá jobIds).
  window.addEventListener("rvm:track-job", (e) => {
    const id = e.detail && e.detail.id;
    if (!id || state.pollTimer) return;
    state.jobId = id;
    state.jobIds = [id];
    state.jobIsPreview = false;
    state.busy = true;
    refreshExportButton();
    startPolling();
  });

  /** Chạy vòng polling tiến độ job đang chọn. */
  export function startPolling() {
    const pw = $("progress-wrap");
    pw.classList.add("show");
    pw.style.display = "block";
    // M2: job mới → reset mốc tiến độ của job cũ.
    state.lastShownPct = 0;
    state.shownNotes.clear(); // B4: ghi chú server của job mới được toast lại từ đầu
    $("progress-fill").style.width = "0%";
    $("progress-label").textContent = "Đang xử lý… 0%";
    $("progress-pct").textContent = "0%";
    $("child-list").innerHTML = "";
    $("btn-cancel").style.display = "inline-flex";
    $("btn-download-zip").style.display = "none";
    if (state.pollTimer) window.clearInterval(state.pollTimer);
    state.pollTimer = window.setInterval(poll, 700);
    pollQueue(); // C4: hàng đợi cập nhật cùng lúc
  }

  let pollFails = 0;
  let pollBusy = false;
  export async function poll() {
    if (pollBusy || !state.jobIds.length) return;
    pollBusy = true;
    try {
      // C4: theo dõi MỌI job (chế độ ghép tạo nhiều job anh em) — gộp các
      // trạng thái thành một `data` rồi chạy tiếp logic cũ ở dưới.
      const results = await Promise.all(
        state.jobIds.map((id) => fetch(`/api/jobs/${id}`).then(async (r) => {
          const d = await r.json();
          if (!r.ok) throw new Error(d.error || `Lỗi HTTP ${r.status}`);
          return d;
        })),
      );
      pollFails = 0;
      const children = [];
      const notes = [];
      for (let i = 0; i < results.length; i++) {
        for (const c of results[i].children || []) children.push({ ...c, jobId: state.jobIds[i] });
        notes.push(...(results[i].notes || []));
      }
      const n = results.length;
      const doneJobs = results.filter((d) => d.status === "done").length;
      const errJobs = results.filter((d) => d.status === "error");
      const queueJobs = results.filter((d) => d.status === "queued");
      const data = {
        status: doneJobs === n ? "done"
          : errJobs.length ? "error"
          : results.some((d) => d.status === "cancelled") ? "cancelled"
          : queueJobs.length ? "queued" : "running",
        progress: Math.round(results.reduce((s, d) => s + Math.max(0, Math.min(100, d.progress || 0)), 0) / n),
        done_count: doneJobs,
        total_count: n,
        children,
        notes,
        error: errJobs[0] ? (errJobs[0].error || "Xử lý lỗi.") : null,
        has_zip: results.some((d) => d.has_zip),
        encoder: results[0] ? results[0].encoder : undefined,
        queue_pos: queueJobs[0] ? queueJobs[0].queue_pos : undefined,
      };

      // M2: tiến độ thanh chỉ nhận giá trị >= giá trị đã hiển thị — cùng
      // job_id không bao giờ lùi; reset duy nhất khi startPolling (job mới).
      const pct = Math.max(0, Math.min(100, Math.round(data.progress || 0)));
      if (pct >= (state.lastShownPct ?? 0)) {
        $("progress-fill").style.width = `${pct}%`;
        $("progress-pct").textContent = `${pct}%`;
        state.lastShownPct = pct;
      }
      renderChildren(data.children || []);
      // C3: encoder video đang dùng — hiện trong log job.
      showJobEncoder(data.encoder);
      // B4: ghi chú từ server (crossfade bị tắt/giảm vì chuỗi ngắn…) — toast ngay khi xuất hiện, mỗi ghi chú một lần.
      for (const n of data.notes || []) {
        if (state.shownNotes.has(n)) continue;
        state.shownNotes.add(n);
        toast(n, "info", 7000);
      }

      switch (data.status) {
        case "queued":
          $("progress-label").textContent = data.queue_pos
            ? `Đang chờ trong hàng đợi… (vị trí ${data.queue_pos})`
            : "Đang chờ trong hàng đợi…";
          break;
        case "running":
          $("progress-label").textContent = data.total_count > 1
            ? `Đang xử lý… (${data.done_count}/${data.total_count} job)`
            : `Đang xử lý… (${data.done_count}/${data.total_count} ${childUnit(data.children || [])})`;
          break;
        case "done":
          finishPolling();
          // Lần cập nhật CUỐI: vẽ lại danh sách job con NGAY CẢ KHI focus
          // đang nằm trong đó — polling đã dừng, không còn "vòng sau" để
          // hiện nút Xem/Tải nữa.
          renderChildren(data.children || [], true);
          $("progress-fill").style.width = "100%";
          $("progress-pct").textContent = "100%";
          $("progress-label").textContent =
            data.done_count < data.total_count
              ? `Xong ${data.done_count}/${data.total_count} ${data.total_count > 1 ? "job" : childUnit(data.children || [])}.`
              : "Hoàn tất! Sẵn sàng tải xuống.";
          if (data.has_zip) {
            bindAuthDownload($("btn-download-zip"), `/api/jobs/${state.jobId}/download`);
            $("btn-download-zip").style.display = "inline-flex";
          }
          // Job xong nhưng có cảnh báo (một preset lỗi / điểm cắt tay bị
          // bỏ / ASR lỗi) — vẫn là thành công, chỉ cần báo rõ chứ không
          // được thay thế UI "Xong" bằng hộp lỗi.
          if (data.error) toast(data.error, "err", 9000);
          if (state.jobIsPreview) {
            // C3: bản xem thử → mở ngay hộp xem với nhãn "Bản xem thử"; không đụng kho video.
            const firstDone = (data.children || [])[0];
            const key = firstDone ? firstDone.key || firstDone.preset_id : null;
            if (key) {
              openPreviewModal(
                `Bản xem thử — ${firstDone.label}`,
                `/api/jobs/${state.jobId}/stream/${encodeURIComponent(key)}`,
              );
            }
            toast("Bản xem thử sẵn sàng ✓", "ok", 5000);
          } else {
            // M7: KHÔNG tự mở hộp xem video — toast "Xong ✓" kèm nút hành động.
            // B2: URL theo khoá job con (`<preset>.phanN` khi chia phần).
            const firstDone = (data.children || []).find((c) => c.status === "done");
            // C4: output này có thể thuộc job anh em — dùng đúng job của nó.
            const firstJobId = firstDone ? firstDone.jobId || state.jobId : state.jobId;
            const firstKey = firstDone ? firstDone.key || firstDone.preset_id : null;
            const streamUrl = firstKey
              ? `/api/jobs/${firstJobId}/stream/${encodeURIComponent(firstKey)}`
              : null;
            const dlUrl = firstKey
              ? `/api/jobs/${firstJobId}/download/${encodeURIComponent(firstKey)}`
              : (data.has_zip ? `/api/jobs/${state.jobId}/download` : null);
            const actions = [];
            if (firstDone) {
              actions.push({
                label: "Xem",
                onClick: () =>
                  openVideoModal(
                    `Hoàn tất — ${firstDone.label}`,
                    streamUrl,
                    dlUrl,
                  ),
              });
            }
            if (dlUrl) {
              actions.push({
                label: "Tải",
                onClick: () => triggerDownload(dlUrl),
              });
            }
            toast(
              data.done_count < data.total_count
                ? `Xong ✓ ${data.done_count}/${data.total_count} ${childUnit(data.children || [])}`
                : "Xong ✓",
              "ok",
              6000,
              actions,
            );
          }
          pokeAuto("exported"); // đã xuất thành công → Cơ bản thu gọn giới thiệu 3 bước
          loadLibrary(); // nạp lại kho video ở cuối trang
          state.busy = false;
          refreshExportButton();
          break;
        case "error":
          finishPolling();
          renderChildren(data.children || [], true);
          $("progress-label").textContent = "Thất bại.";
          showError(data.error || "Xử lý lỗi không xác định.");
          discardPreviewJob(); // C3: bản xem thử lỗi → xoá job tạm
          state.busy = false;
          refreshExportButton();
          pollQueue(); // 0.10: thẻ Hàng đợi vẽ lại ngay (nút Tiếp tục hiện < 1s)
          break;
        case "cancelled":
          finishPolling();
          renderChildren(data.children || [], true);
          $("progress-label").textContent = "Đã huỷ.";
          // 0.10: job huỷ mà đã có ≥ 1 phần xong → queue.js tự mở rộng thẻ
          // Hàng đợi + toast "Đã huỷ — N/M phần xong" kèm nút "Tiếp tục" —
          // không toast "Đã huỷ job." trùng lời nữa.
          {
            const resumable = results.some(
              (r) => r.status === "cancelled"
                && (r.children || []).some((c) => c && c.part && c.status === "done"),
            );
            if (!resumable) toast("Đã huỷ job.", "info");
          }
          discardPreviewJob(); // C3: huỷ bản xem thử → xoá file tạm ngay
          state.busy = false;
          refreshExportButton();
          pollQueue(); // 0.10: thẻ Hàng đợi vẽ lại ngay (nút Tiếp tục hiện < 1s)
          break;
      }
    } catch (err) {
      // Lỗi mạng tạm thời (job vẫn chạy ở server): chịu 4 lần liên tiếp
      // trước khi chịu thua — tránh báo lỗi oan khi wifi chập chờn.
      pollFails++;
      if (pollFails >= 4) {
        finishPolling();
        state.busy = false;
        refreshExportButton();
        showError(`Không lấy được tiến độ: ${err.message}`);
      }
    } finally {
      pollBusy = false;
    }
  }
