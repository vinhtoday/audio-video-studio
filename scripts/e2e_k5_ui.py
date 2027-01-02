#!/usr/bin/env python3
"""E2E UI K5 — Lô dự án trên giao diện thật (Playwright Chromium 1366×900 + 375px).

 A. Mở "Mở dự án": mỗi dòng có ô chọn; "Chọn tất cả" ↔ nút "Xuất hàng loạt (n)"
    (đã chọn hết → tick, chọn một phần → gạch ngang).
 B. Bấm Xuất hàng loạt → thẻ "Lô dự án" tự mở, 2 dòng Chờ/Đang chạy → Xong ✓
    100%; nút Huỷ / Tiếp tục / Xoá hiện đúng lúc; toast "Lô xong"; ô chọn được
    bỏ tick sau khi xếp hàng.
 C. Bấm tên dự án trong lô (đã xong) → dự án mở: toast "Đã mở dự án …".
 D. Tải lại trang → thẻ Lô dự án hiện lại với trạng thái đã xong (batches.json).
 E. Huỷ lô đang chạy (xác nhận) → "Đã huỷ" → nút "Tiếp tục phần chưa xong" hiện
    → bấm → chạy tới xong. Xoá lô đã dừng (xác nhận) → thẻ chuyển sang lô gần
    nhất còn lại; xoá hết lô → thẻ ẩn.
 F. 375px không tràn ngang; không lỗi console.

Chạy: python3 scripts/e2e_k5_ui.py
Cần: target/release/radio-video-merger, ffmpeg, `pip install playwright && playwright install chromium`.
"""
import os
import shutil
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import e2e_k5_batch_dashboard as D  # noqa: E402 — dùng chung helper server/API
from e2e_lib import Report, ensure_media  # noqa: E402

from playwright.sync_api import sync_playwright  # noqa: E402

R = Report("K5 — Lô dự án (giao diện)")


def text(page, sel):
    return (page.locator(sel).first.inner_text() or "").strip()


def wait_js(page, js, timeout=15000):
    page.wait_for_function(js, timeout=timeout)


def open_cfg(page):
    """Mở thẻ "Cấu hình" (<details> thu gọn mặc định) để thấy nút Mở dự án."""
    if not page.evaluate("document.getElementById('card-ctpl').open"):
        page.click("#card-ctpl summary.cfg-summary")
    page.wait_for_selector("#btn-project-open", state="visible", timeout=15000)


def main():
    shutil.rmtree(D.WORK, ignore_errors=True)
    D.WORK.mkdir(parents=True)
    media = ensure_media()
    data = D.WORK / "data"
    base, proc = D.start_server(data, {"RVM_MAX_JOBS": "1"})
    try:
        slugs = {}
        for key, name, audio in (("a", "Kênh một", "a6.wav"), ("b", "Kênh hai", "a6.wav"), ("c", "Kênh dài", "a30s.wav")):
            st, d = D.create_project(base, name, ["tiktok_9x16"], f"{media}/{audio}", name)
            assert st == 201 and d.get("slug"), f"tạo dự án {name}: HTTP {st} {d}"
            slugs[key] = d["slug"]
        console_errors = []
        with sync_playwright() as p:
            ctx = p.chromium.launch().new_context(viewport={"width": 1366, "height": 900})
            page = ctx.new_page()
            page.on("console", lambda m: console_errors.append(m.text) if m.type == "error" else None)
            page.on("pageerror", lambda e: console_errors.append(str(e)))
            page.on("dialog", lambda d: d.accept())
            page.goto(base)
            page.wait_for_selector("#card-ctpl summary.cfg-summary", timeout=20000)
            open_cfg(page)

            print("\n— A. Ô chọn dự án ↔ nút Xuất hàng loạt —")
            R.check(page.get_by_role("details", name="Lô dự án").count() == 0 or page.locator("#card-batch").get_attribute("hidden") is not None,
                    "chưa có lô → thẻ Lô dự án ẩn", str(page.locator("#card-batch").get_attribute("hidden")))
            page.click("#btn-project-open")
            wait_js(page, "document.querySelectorAll('#project-list .project-row').length === 3")
            R.check(page.locator("#project-list .p-sel").count() == 3, "mỗi dòng dự án có ô chọn")
            btn = page.locator("#btn-project-batch")
            R.check(btn.is_disabled(), "chưa chọn dự án → nút Xuất hàng loạt mờ")
            page.check("#project-select-all")
            R.check(not btn.is_disabled() and "(3)" in btn.inner_text(), "Chọn tất cả → nút bật, đếm (3)", btn.inner_text())
            page.uncheck("#project-select-all")
            R.check(btn.is_disabled(), "bỏ Chọn tất cả → nút mờ lại")
            page.locator("#project-list .p-sel").nth(0).check()
            js_ind = page.evaluate("document.getElementById('project-select-all').indeterminate")
            R.check(js_ind and "(1)" in btn.inner_text() and not btn.is_disabled(), "chọn 1 dòng → (1) + ô Chọn tất cả ở trạng thái gạch ngang",
                    f"indeterminate={js_ind} text={btn.inner_text()}")
            page.locator("#project-list .p-sel").nth(1).check()
            R.check("(2)" in btn.inner_text(), "chọn dòng thứ 2 → (2)", btn.inner_text())

            print("\n— B. Xuất hàng loạt 2 dự án → thẻ Lô dự án —")
            # Thứ tự lô = thứ tự các dòng được tick trong danh sách (danh sách mới nhất trước).
            expected_names = page.evaluate(
                "() => [...document.querySelectorAll('#project-list .project-row')].filter(r => r.querySelector('.p-sel').checked)"
                ".map(r => r.querySelector('.p-name').textContent.trim())")
            btn.click()
            wait_js(page, "!document.getElementById('card-batch').hidden && document.getElementById('card-batch').open", timeout=15000)
            rows = page.locator("#batch-list .batch-row")
            R.check(rows.count() == 2, "thẻ Lô dự án tự mở với 2 dòng", str(rows.count()))
            chips = [c.inner_text().strip() for c in page.locator("#batch-list .q-chip").all()]
            R.check(all(c in ("Chờ", "Đang chạy…") for c in chips), "trạng thái ban đầu Chờ/Đang chạy", str(chips))
            names = [n.inner_text().strip() for n in page.locator("#batch-list .batch-name").all()]
            R.check(names == expected_names and len(names) == 2, "đúng 2 dự án đã tick, theo thứ tự trong danh sách", f"{names} == {expected_names}")
            R.check(page.locator("#project-list .p-sel:checked").count() == 0 and btn.is_disabled(), "sau khi xếp hàng: bỏ tick + nút mờ")
            wait_js(page, "document.querySelectorAll('#batch-list .q-chip.done').length === 2", timeout=240000)
            R.check(text(page, "#batch-hint").startswith("2/2 dự án xong"), "2/2 dự án xong", text(page, "#batch-hint"))
            R.check(page.locator("#batch-list .q-pct").all_inner_texts() == ["100%", "100%"], "tiến độ từng dòng 100%")
            R.check(page.locator("#batch-cancel").is_hidden() and page.locator("#batch-resume").is_hidden()
                    and not page.locator("#batch-delete").is_hidden(), "xong: ẩn Huỷ + Tiếp tục, hiện Xoá lô")
            R.check(any("Lô xong: 2/2" in t for t in page.locator(".toast .t-msg").all_inner_texts()), 'toast "Lô xong: 2/2 dự án."')
            R.check(page.locator("#batch-list .q-btn").count() == 2, "mỗi dòng xong có nút ▶ Xem")
            R.check("2 dự án" in text(page, "#batch-count"), "đếm trên tiêu đề thẻ: 2 dự án", text(page, "#batch-count"))

            print("\n— C. Bấm tên dự án trong lô → mở dự án —")
            page.locator("#batch-list .batch-name").nth(1).click()
            page.wait_for_function("document.querySelector('.toast .t-msg') && [...document.querySelectorAll('.toast .t-msg')].some(e => e.textContent.includes('Đã mở dự án \"Kênh hai\"'))",
                                   timeout=15000)
            R.check(True, 'bấm tên → toast "Đã mở dự án \"Kênh hai\""')
            name_val = page.evaluate("document.getElementById('opt-name')?.value ?? ''")
            R.check(name_val == "Kênh hai", "tên sản phẩm điền lại từ dự án", name_val)

            print("\n— D. Tải lại trang → thẻ Lô dự án hiện lại —")
            page.reload()
            wait_js(page, "!document.getElementById('card-batch').hidden && document.querySelectorAll('#batch-list .q-chip.done').length === 2", timeout=20000)
            R.check(True, "tải lại: lô đã xong hiện lại (Xong ✓ × 2)")
            # Thẻ vẫn thu gọn/hiện nhưng không tự toast "Lô xong" lại.
            time.sleep(1.2)
            R.check(not any("Lô xong" in t for t in page.locator(".toast .t-msg").all_inner_texts()), "không toast lại \"Lô xong\" cho lô cũ")

            print("\n— E. Huỷ lô đang chạy rồi Tiếp tục —")
            open_cfg(page)
            if page.locator("#project-panel").is_hidden():
                page.click("#btn-project-open")
            wait_js(page, "document.querySelectorAll('#project-list .project-row').length === 3")
            page.locator("#project-list .p-sel").nth(2).check()
            page.click("#btn-project-batch")
            wait_js(page, "document.querySelectorAll('#batch-list .batch-row').length === 1 && document.querySelector('#batch-list .q-chip.running') !== null", timeout=60000)
            R.check(True, "lô 1 dự án dài: Đang chạy…")
            page.click("#batch-cancel")
            wait_js(page, "['Đã huỷ','Lỗi','Xong ✓'].includes(document.querySelector('#batch-list .q-chip').innerText.trim())", timeout=60000)
            chip = page.locator("#batch-list .q-chip").first.inner_text().strip()
            R.check(chip != "Xong ✓", "Huỷ lô (xác nhận) → dự án dừng", chip)
            if chip != "Xong ✓":
                R.check(not page.locator("#batch-resume").is_hidden(), "nút Tiếp tục phần chưa xong hiện")
                page.click("#batch-resume")
                wait_js(page, "document.querySelector('#batch-list .q-chip.done') !== null", timeout=300000)
                R.check(text(page, "#batch-hint").startswith("1/1 dự án xong"), "Tiếp tục → 1/1 xong", text(page, "#batch-hint"))

            print("\n— E2. Xoá lô —")
            page.click("#batch-delete")
            wait_js(page, "document.querySelectorAll('#batch-list .batch-row').length === 2 && document.querySelectorAll('#batch-list .q-chip.done').length === 2", timeout=15000)
            R.check(text(page, "#batch-count").strip() == "2 dự án", "xoá lô dài → thẻ chuyển sang lô gần nhất còn lại (2 dự án, đã xong)", text(page, "#batch-count"))
            page.wait_for_selector("#batch-delete", state="visible", timeout=10000)
            R.check(True, "lô cuối cùng: nút Xoá vẫn hiện")
            page.click("#batch-delete")
            wait_js(page, "document.getElementById('card-batch').hidden", timeout=15000)
            R.check(True, "xoá lô cuối → thẻ Lô dự án ẩn")
            st, listing = D.request(base, "GET", "/api/batches")
            R.check(st == 200 and listing.get("batches") == [], "server: không còn lô nào", str(listing)[:80])

            print("\n— F. 375px + console —")
            page.set_viewport_size({"width": 375, "height": 800})
            time.sleep(0.6)
            overflow = page.evaluate("document.documentElement.scrollWidth - window.innerWidth")
            R.check(overflow <= 1, "375px không tràn ngang", f"{overflow}px")
            noise = [e for e in console_errors if "favicon" not in e]
            R.check(not noise, "không lỗi console", str(noise[:3]))
            ctx.close()
        return True
    finally:
        D.stop(proc)


if __name__ == "__main__":
    if not D.BIN.exists():
        print(f"Thiếu {D.BIN} — build release trước: cargo build --release")
        sys.exit(2)
    ok = False
    try:
        ok = main()
    except Exception as e:  # noqa: BLE001
        R.check(False, "ngoài lệ", repr(e))
    ok = R.summary() and ok
    if ok:
        shutil.rmtree(D.WORK, ignore_errors=True)
    else:
        print(f"\nGiữ thư mục làm việc để xem lại: {D.WORK}")
    sys.exit(0 if ok else 1)
