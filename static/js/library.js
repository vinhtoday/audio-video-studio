// library.js — Kho video cuối trang: danh sách, xem/tải/xoá, dọn dẹp.

import { bindAuthDownload } from "./api.js";
import { $, escapeHtml, formatBytes, icon as svgIcon, openVideoModal, toast } from "./ui.js";
  // ======================================================= kho video (section cuối trang)
  // A3: thanh dung lượng kho + giới hạn + nút dọn.
  async function loadStorage() {
    try {
      const res = await fetch("/api/settings");
      if (!res.ok) return;
      const d = await res.json();
      const maxGB = d.library_max_gb || 5;
      const maxFiles = d.library_max_files || 200;
      const usedBytes = d.library_used_bytes || 0;
      const usedGB = usedBytes / 1e9;
      const usedFiles = d.library_used_files || 0;
      // Thanh theo % dung lượng; % số file hiển thị kèm trong text.
      const pct = Math.min(100, (usedGB / maxGB) * 100);
      const fill = $("lib-usage-fill");
      fill.style.width = `${pct.toFixed(1)}%`;
      // Màu cảnh báo: ≥80% cam (warn), 100%+ đỏ (danger).
      fill.classList.toggle("warn", pct >= 80 && pct < 100);
      fill.classList.toggle("danger", pct >= 100);
      const filePct = (usedFiles / maxFiles) * 100;
      // M5: cùng hàm formatBytes (KB/MB/GB, <10 hiện 2 chữ số).
      $("lib-usage-text").textContent =
        `Đã dùng ${formatBytes(usedBytes)} / ${formatBytes(maxGB * 1e9)} · ${usedFiles} / ${maxFiles} file`;
      const warn = $("lib-usage-warn");
      if (pct >= 100 || filePct >= 100) {
        warn.hidden = false;
        warn.textContent = "⚠ Kho đã đầy giới hạn — file cũ nhất sẽ bị tự xoá khi xuất tiếp. Nên dọn kho hoặc tăng giới hạn.";
      } else if (pct >= 80 || filePct >= 80) {
        warn.hidden = false;
        warn.textContent = "⚠ Kho đã dùng ≥ 80% giới hạn — nên dọn kho sớm để không mất file cũ khi xuất tiếp.";
      } else {
        warn.hidden = true;
      }
      const input = $("lib-max-gb");
      if (document.activeElement !== input) input.value = maxGB;
    } catch { /* offline — giữ giá trị cũ */ }
  }

  $("lib-save-limit").addEventListener("click", async () => {
    const gb = parseInt($("lib-max-gb").value, 10);
    if (!(gb >= 1 && gb <= 500)) {
      toast("Giới hạn dung lượng phải từ 1 đến 500 GB.", "err", 4000);
      return;
    }
    try {
      // Giữ nguyên giới hạn file hiện tại (đang có; UI chỉ chỉnh GB).
      const cur = await (await fetch("/api/settings")).json();
      const res = await fetch("/api/settings", {
        method: "PUT",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ library_max_gb: gb, library_max_files: cur.library_max_files || 200 }),
      });
      const d = await res.json();
      if (!res.ok) throw new Error(d.error || `Lỗi HTTP ${res.status}`);
      toast(`Đã lưu giới hạn kho: ${gb} GB`, "ok");
      loadStorage();
      loadLibrary(); // giới hạn chặt hơn có thể đã dọn bớt file
    } catch (err) {
      toast(`Không lưu được giới hạn: ${err.message}`, "err", 4500);
    }
  });

  $("lib-cleanup").addEventListener("click", async () => {
    const cur = await (await fetch("/api/settings")).json().catch(() => null);
    const gb = cur ? cur.library_max_gb : 5;
    if (!confirm(`Dọn kho ngay bây giờ?\nCác file CŨ NHẤT sẽ bị xoá cho đến khi kho còn khoảng 70% giới hạn (${gb} GB). File của job đang chạy được giữ nguyên.`)) return;
    try {
      const res = await fetch("/api/library/cleanup", { method: "POST" });
      const d = await res.json();
      if (!res.ok) throw new Error(d.error || `Lỗi HTTP ${res.status}`);
      const freed = (d.freed_bytes / 1e9).toFixed(2);
      if (d.deleted > 0) toast(`Đã dọn ${d.deleted} file, giải phóng ${freed} GB`, "ok", 4500);
      else toast("Kho đã gọn — không cần xoá file nào.", "info");
      for (const w of d.warnings || []) toast(w, "info", 6000);
      loadStorage();
      loadLibrary();
    } catch (err) {
      toast(`Dọn kho thất bại: ${err.message}`, "err", 4500);
    }
  });

  /** Nạp danh sách kho video cuối trang. */
  export async function loadLibrary() {
    loadStorage(); // A3: cập nhật thanh dung lượng song song danh sách.
    const list = $("lib-list");
    list.innerHTML = `<div class="lib-empty">Đang tải kho…</div>`;
    try {
      const res = await fetch("/api/library");
      const data = await res.json();
      const all = data.items || [];
      // F4: file đi kèm (ảnh bìa/caption/ghi công) không hiện thành dòng riêng
      // — ảnh bìa hiện THAY icon 🎬 cạnh video cùng tên.
      const isVideo = (n) => !/\.(jpg|txt|credits\.txt)$/i.test(n);
      const thumbOf = new Map(
        all
          .filter((it) => /\.jpe?g$/i.test(it.display_name || it.file || ""))
          .map((it) => [it.display_name.replace(/\.jpe?g$/i, ""), it.url_download]),
      );
      const items = all.filter((it) => isVideo(it.display_name || it.file || ""));
      // K1: thẻ gập → số video hiện ngay ở tiêu đề.
      const count = $("lib-count");
      if (count) count.textContent = items.length ? `${items.length} video` : "";
      if (!items.length) {
        list.innerHTML = `<div class="lib-empty">${svgIcon("film", "ico ico-lg")}<br>Kho trống — xuất video ở bước 5 rồi quay lại đây</div>`;
        return;
      }
      list.innerHTML = "";
      for (const it of items) {
        const row = document.createElement("div");
        row.className = "lib-item";

        const stem = (it.display_name || "").replace(/\.[^.]+$/, "");
        const icon = document.createElement("div");
        const thumbUrl = thumbOf.get(stem);
        if (thumbUrl) {
          const img = document.createElement("img");
          img.src = thumbUrl;
          img.alt = "";
          img.loading = "lazy";
          img.style.cssText = "width:44px;height:44px;object-fit:cover;border-radius:8px;";
          icon.appendChild(img);
        } else {
          icon.innerHTML = svgIcon("film");
        }
        row.appendChild(icon);

        const info = document.createElement("div");
        const name = document.createElement("div");
        name.className = "c-name";
        name.textContent = it.display_name || it.file.split("__").pop() || it.file;
        name.title = it.file;
        const meta = document.createElement("div");
        meta.className = "c-meta";
        const dt = it.modified ? new Date(it.modified * 1000).toLocaleString("vi-VN") : "";
        meta.textContent = `${it.preset_id} · ${formatBytes(it.size)}${dt ? " · " + dt : ""}`;
        info.appendChild(name);
        info.appendChild(meta);
        row.appendChild(info);

        const actions = document.createElement("div");
        actions.className = "lib-actions";
        const view = document.createElement("button");
        view.type = "button";
        view.className = "out-view-btn";
        view.textContent = "▶";
        view.title = "Xem";
        view.addEventListener("click", () => {
          openVideoModal(`Kho — ${name.textContent}`, it.url_stream, it.url_download);
        });
        const dl = document.createElement("a");
        dl.className = "out-view-btn";
        dl.style.textDecoration = "none";
        dl.style.display = "inline-flex";
        dl.style.alignItems = "center";
        bindAuthDownload(dl, it.url_download);
        dl.innerHTML = svgIcon("download");
        dl.title = "Tải xuống";
        dl.setAttribute("aria-label", `Tải xuống ${name.textContent}`);
        const del = document.createElement("button");
        del.type = "button";
        del.className = "out-view-btn";
        del.innerHTML = svgIcon("trash");
        del.title = "Xoá khỏi kho";
        del.setAttribute("aria-label", `Xoá ${name.textContent} khỏi kho`);
        del.addEventListener("click", async () => {
          if (!confirm(`Xoá "${name.textContent}" khỏi kho?`)) return;
          const q = `?file=${encodeURIComponent(it.file)}`;
          await fetch(`/api/library/${it.job_id}/${it.preset_id}${q}`, { method: "DELETE" });
          loadLibrary();
        });
        actions.appendChild(view);
        actions.appendChild(dl);
        actions.appendChild(del);
        row.appendChild(actions);

        list.appendChild(row);
      }
    } catch (err) {
      list.innerHTML = `<div class="lib-empty">Không tải được kho: ${escapeHtml(err.message)}</div>`;
    }
  }
  $("lib-refresh").addEventListener("click", loadLibrary);

