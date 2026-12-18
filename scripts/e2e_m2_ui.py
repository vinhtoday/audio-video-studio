#!/usr/bin/env python3
"""E2E UI M2 — giao diện "video nền nối tiếp giữa các phần" (Playwright).

Dùng lại hạ tầng của scripts/e2e_ui_front.py (media, server, chọn preset):
chạy binary mới, Chromium headless 1366×900, chế độ Nâng cao.

 A. Công tắc "Video nền nối tiếp giữa các phần" trong nhóm chia phần: mặc định
    BẬT (theo mặc định backend), lưu localStorage, bật/tắt được.
 B. Thẻ "Tóm tắt tự động": hiện "Video nền nối tiếp giữa các phần" khi bật;
    tắt → nhãn "nền lặp lại từ đầu mỗi phần".
 C. Payload: request /api/jobs mang split.continuous_background đúng trạng
    thái công tắc (bắt request bằng page.route); /api/preview mang
    options.preview.part đúng phần đã chọn và ô giây bị khoá.
 D. Ô "Xem thử từ phần N": đổ đúng số phần theo kế hoạch của server, chọn
    phần được giữ khi kế hoạch không đổi, ẩn khi không chia phần.
 E. Ô phạm vi thanh tiến độ: hiện khi bật thanh tiến độ, payload mang
    visuals.progress_scope; giá trị lưu localStorage.
"""
import json
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import e2e_ui_front as T  # noqa: E402

from playwright.sync_api import sync_playwright  # noqa: E402

OUT = os.path.join(T.RUN, "shots_m2ui")


class Rep:
    def __init__(self):
        self.rows = []

    def check(self, ok, label, detail=""):
        self.rows.append((bool(ok), label, str(detail)))
        print(("  ✓ " if ok else "  ✗ ") + label + (f" — {detail}" if detail else ""))
        return bool(ok)

    def summary(self):
        bad = [r for r in self.rows if not r[0]]
        print(f"\n=== UI M2: video nền nối tiếp (giao diện): {len(self.rows) - len(bad)}/{len(self.rows)} PASS ===")
        for _, label, detail in bad:
            print("  ✗", label, "—", detail)
        return not bad


rep = Rep()


def reload_with_files(page):
    """Tải lại trang rồi NẠP LẠI video/audio/preset/chia phần.

    File input không sống sót qua reload (trình duyệt không khôi phục được
    File object) — trước 0.10 script chỉ tải lại trang rồi đọc thẻ tóm tắt /
    bấm Xuất → summary rỗng (mất [B]) và #btn-export disable kẹt 30 giây
    (mất [C]). Nạp lại đủ bộ sau MỖI lần reload (toggle nền nối tiếp vẫn do
    localStorage giữ — helper không đụng vào)."""
    T.goto_home(page)
    T.to_mode(page, "advanced")
    page.set_input_files("#file-video", [T.VIDEO])
    page.set_input_files("#file-audio", [T.A30S])
    T.wait_audio_probed(page)
    T.ensure_preset(page, "tiktok_9x16")
    page.click("#split-mode [data-split='split']")
    page.wait_for_timeout(1500)


def main():
    os.makedirs(OUT, exist_ok=True)
    T.make_media()
    proc = T.start_server()
    caught = {}

    def catch(route, key, fields):
        """Bắt request, nhặt các trường JSON cần từ body multipart rồi cho đi tiếp.

        post_data_buffer là PROPERTY (bytes) — bản 0.9.2 gọi như hàm
        `post_data_buffer()` nên luôn TypeError, `caught` rỗng và các kiểm
        payload [C] tự đỏ."""
        try:
            body = route.request.post_data_buffer
            text = body.decode("utf-8", "replace")
            i = text.find('name="options"')
            if i >= 0:
                opts = json.loads(text[i:].split("\r\n\r\n", 1)[1].split("\r\n--", 1)[0])
                caught[key] = opts
                route.continue_()
                return
        except Exception as e:  # noqa: BLE001
            caught[key + "_err"] = str(e)
        route.continue_()

    try:
        with sync_playwright() as p:
            browser = p.chromium.launch()
            ctx = browser.new_context(viewport={"width": 1366, "height": 900})
            page = ctx.new_page()
            page.on("dialog", lambda d: d.accept())
            st, body = T.api("PUT", "/api/preset-limits", {"tiktok_9x16": {"custom_sec": 12}})
            assert st == 200 and body.get("ok") is True, body
            T.goto_home(page)
            T.to_mode(page, "advanced")
            page.set_input_files("#file-video", [T.VIDEO])
            page.set_input_files("#file-audio", T.A30S)
            T.wait_audio_probed(page)
            T.ensure_preset(page, "tiktok_9x16")
            # Bật chế độ chia phần.
            page.click("#split-mode [data-split='split']")
            page.wait_for_timeout(1500)

            # ---------------- A. Công tắc ----------------
            print("\n[A] Công tắc 'Video nền nối tiếp giữa các phần'")
            toggle = page.locator("#opt-continuous-bg")
            rep.check(toggle.count() == 1, "có ô công tắc trong nhóm chia phần")
            rep.check(toggle.is_checked(), "mặc định BẬT (theo mặc định backend)")
            rep.check(page.locator("#continuous-bg-note").count() == 1,
                      "có ghi chú giải thích dưới công tắc")
            # Lưu localStorage: đợi nhấn lưu cài đặt rồi tải lại trang.
            page.wait_for_timeout(1200)  # đợi debounce lưu cài đặt
            reload_with_files(page)
            rep.check(page.locator("#opt-continuous-bg").is_checked(),
                      "tải lại trang — vẫn BẬT (localStorage)")
            # Tắt rồi tải lại → nhớ trạng thái TẮT.
            page.uncheck("#opt-continuous-bg")
            page.wait_for_timeout(1200)  # đợi debounce lưu cài đặt
            reload_with_files(page)
            rep.check(not page.locator("#opt-continuous-bg").is_checked(),
                      "tắt công tắc → tải lại vẫn TẮT (localStorage)")
            page.check("#opt-continuous-bg")  # bật lại cho phần sau
            page.wait_for_timeout(1200)

            # ---------------- B. Nhãn thẻ tóm tắt ----------------
            print("\n[B] Nhãn thẻ 'Tóm tắt tự động'")
            page.wait_for_timeout(600)
            summary = page.inner_text("#auto-summary")
            rep.check("Video nền nối tiếp giữa các phần" in summary,
                      "bật → hiện 'Video nền nối tiếp giữa các phần'")
            page.uncheck("#opt-continuous-bg")
            page.wait_for_timeout(600)
            summary = page.inner_text("#auto-summary")
            rep.check("nền lặp lại từ đầu mỗi phần" in summary,
                      "tắt → nhãn hành vi cũ hiện")
            page.check("#opt-continuous-bg")
            page.wait_for_timeout(400)

            # ---------------- C. Payload /api/jobs ----------------
            print("\n[C] Payload request")
            page.route("**/api/jobs", lambda r: catch(r, "jobs", None))
            page.click("#btn-export")
            deadline = time.time() + 20
            while time.time() < deadline and "jobs" not in caught:
                page.wait_for_timeout(200)
            oj = caught.get("jobs") or {}
            rep.check(oj.get("split", {}).get("continuous_background") is True,
                      "/api/jobs gửi split.continuous_background=true khi bật",
                      str(oj.get("split", {}))[:80])
            rep.check(oj.get("visuals", {}).get("progress_scope") in ("part", "overall"),
                      "/api/jobs gửi visuals.progress_scope",
                      str(oj.get("visuals", {}))[:80])
            # Huỷ job vừa tạo cho sạch hàng đợi — mở thẻ Hàng đợi trước
            # (trang vừa reload trong [A] nên thẻ đang thu gọn, nút Huỷ
            # nằm trong phần đóng sẽ không bấm được).
            T.ui_wait(page, "() => document.querySelectorAll('#queue-list .q-row').length > 0")
            if page.get_attribute("#card-queue", "open") is None:
                page.click("#card-queue .sec-title")
                page.wait_for_timeout(400)
            cancel = page.locator("#queue-list .q-btn", has_text="Huỷ")
            if cancel.count():
                cancel.first.click()
            page.wait_for_timeout(1500)

            # ---------------- D. Ô "Xem thử từ phần N" ----------------
            print("\n[D] Ô 'Xem thử từ phần N'")
            sel = page.locator("#opt-preview-part")
            rep.check(sel.count() == 1, "có ô chọn phần cạnh nút Xem thử")
            page.wait_for_timeout(800)
            opts_count = page.eval_on_selector("#opt-preview-part", "e => e.options.length")
            rep.check(opts_count == 4, "đổ đủ 3 phần + ô 'Từ giây…' (audio 30s / giới hạn 12s)",
                      f"{opts_count - 1} phần")
            txt = page.eval_on_selector("#opt-preview-part", "e => e.options[1].textContent")
            rep.check("Phần 1" in txt, "tuỳ chọn hiển thị 'Phần 1 …'", txt)
            page.select_option("#opt-preview-part", "2")
            rep.check(page.locator("#opt-preview-start").is_disabled(),
                      "chọn phần → ô 'bắt đầu từ giây' bị khoá")
            page.route("**/api/preview", lambda r: catch(r, "preview", None))
            page.click("#btn-preview")
            deadline = time.time() + 25
            while time.time() < deadline and "preview" not in caught:
                page.wait_for_timeout(200)
            op = caught.get("preview") or {}
            rep.check(op.get("preview", {}).get("part") == 2,
                      "/api/preview gửi options.preview.part=2",
                      str(op.get("preview", {})))
            rep.check(op.get("split", {}).get("continuous_background") is True,
                      "/api/preview gửi split.continuous_background",
                      str(op.get("split", {}))[:80])
            # Chuyển sang chế độ "Cắt cụt" → không chia phần → ô ẩn.
            # Đóng hẳn hộp xem video của bản xem thử (nếu mở) + xác nhận
            # dialog "Cắt cụt mất X% audio" đã có handler từ đầu script.
            for _ in range(24):
                if page.locator("#video-modal:not([hidden])").count():
                    page.click("#video-modal-close", no_wait_after=True)
                    page.wait_for_timeout(400)
                else:
                    break
            page.click("#split-mode [data-split='cut']")
            page.wait_for_timeout(700)
            rep.check(page.locator("#opt-preview-part").is_hidden(),
                      "không chia phần → ô chọn phần ẩn")

            # ---------------- E. Ô phạm vi thanh tiến độ ----------------
            print("\n[E] Ô phạm vi thanh tiến độ")
            # #opt-progress nằm trong tab "Âm lượng & ghép" (#tab-mix) — kích
            # hoạt tab trước, không thì ô ẩn (display:none) và page.check kẹt.
            page.click("#ovl-tabs .tab-btn[data-tab='mix']")
            page.wait_for_timeout(300)
            scope = page.locator("#opt-progress-scope")
            rep.check(scope.count() == 1, "có ô 'Thanh tiến độ khi chia phần'")
            rep.check(scope.is_hidden(), "ẩn khi thanh tiến độ đang tắt")
            page.check("#opt-progress")
            page.wait_for_timeout(300)
            rep.check(scope.is_visible(), "bật thanh tiến độ → ô phạm vi hiện")
            page.select_option("#opt-progress-scope", "overall")
            page.wait_for_timeout(300)
            rep.check(page.eval_on_selector("#opt-progress-scope", "e => e.value") == "overall",
                      "chọn 'overall' được giữ")
            browser.close()
    finally:
        T.stop_server(proc)
    ok = rep.summary()
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
