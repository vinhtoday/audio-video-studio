#!/usr/bin/env python3
"""E2E UI M3 — giao diện "thẻ tiêu đề từng phần" (Playwright).

Dùng lại hạ tầng của scripts/e2e_ui_front.py (media, server, chọn preset):
Chromium headless 1366×900, TikTok custom 12s + audio 30s → 3 phần.

 A. Nhóm "Thẻ tiêu đề từng phần" (Nâng cao) chỉ hiện khi chia ≥ 2 phần.
 B. Bật thẻ → đủ tuỳ chọn; bảng 3 hàng (số + khoảng + tiêu đề sửa được).
 C. Chỉnh tiêu đề từng hàng, ảnh riêng (input bền #file-pt-pick), ảnh dùng
    chung (#file-pt-image) → payload /api/preview mang đúng part_title +
    per_part + file part_image_N.
 D. Chọn hàng → lớp CSS #pt-preview-layer hiện đúng tiêu đề + nền ảnh.
 E. Khối Cơ bản: chỉ hiện khi ≥ 2 phần; công tắc + mẫu + ảnh dùng chung; tắt
    khi audio không chia phần; trang Cơ bản ≤ 2500px; 375px không tràn ngang.
 F. Không lỗi console khi thao tác.
"""
import json
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import e2e_ui_front as T  # noqa: E402

from playwright.sync_api import sync_playwright  # noqa: E402

OUT = os.path.join(T.RUN, "shots_m3ui")
IMG_RED = os.path.join(T.RUN, "the_do.png")
IMG_BLUE = os.path.join(T.RUN, "the_xanhduong.png")


class Rep:
    def __init__(self):
        self.rows = []

    def check(self, ok, label, detail=""):
        self.rows.append((bool(ok), label, str(detail)))
        print(("  ✓ " if ok else "  ✗ ") + label + (f" — {detail}" if detail else ""))
        return bool(ok)

    def summary(self):
        bad = [r for r in self.rows if not r[0]]
        print(f"\n=== UI M3: thẻ tiêu đề từng phần (giao diện): {len(self.rows) - len(bad)}/{len(self.rows)} PASS ===")
        for _, label, detail in bad:
            print("  ✗", label, "—", detail)
        return not bad


rep = Rep()


def main():
    os.makedirs(OUT, exist_ok=True)
    # Ảnh thẻ cho kịch bản.
    import subprocess
    for path, color in ((IMG_RED, "0xD02020"), (IMG_BLUE, "0x2060D0")):
        if not os.path.exists(path):
            subprocess.run(["ffmpeg", "-y", "-v", "error", "-f", "lavfi",
                            "-i", f"color=c={color}:s=640x360:d=1", "-frames:v", "1", path], check=True)
    T.make_media()
    proc = T.start_server()
    caught = {}

    def catch(route, key):
        try:
            body = route.request.post_data_buffer.decode("utf-8", "replace")
            i = body.find('name="options"')
            if i >= 0:
                opts = json.loads(body[i:].split("\r\n\r\n", 1)[1].split("\r\n--", 1)[0])
                caught[key] = opts
            caught[key + "_files"] = body.count("part_image_")
            route.continue_()
        except Exception as e:  # noqa: BLE001
            caught[key + "_err"] = str(e)
            route.continue_()

    try:
        with sync_playwright() as p:
            browser = p.chromium.launch()
            ctx = browser.new_context(viewport={"width": 1366, "height": 900})
            page = ctx.new_page()
            errors = []
            page.on("pageerror", lambda e: errors.append(str(e)))
            page.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
            st, body = T.api("PUT", "/api/preset-limits", {"tiktok_9x16": {"custom_sec": 12}})
            assert st == 200 and body.get("ok") is True, body
            T.goto_home(page)
            T.to_mode(page, "advanced")

            # Chưa có audio → nhóm thẻ ẩn.
            rep.check(page.locator("#pt-advanced").is_hidden(), "chưa có audio → nhóm thẻ ẩn")

            page.set_input_files("#file-video", [T.VIDEO])
            page.set_input_files("#file-audio", T.A30S)
            T.wait_audio_probed(page)
            T.ensure_preset(page, "tiktok_9x16")
            page.click("#split-mode [data-split='split']")
            page.wait_for_timeout(1500)

            # ---------------- A/B ----------------
            print("\n[A+B] Nhóm hiện khi ≥ 2 phần; bảng từng phần")
            rep.check(page.locator("#pt-advanced").is_visible(), "chia ≥ 2 phần → nhóm thẻ hiện")
            page.check("#opt-pt-enable")
            page.wait_for_timeout(300)
            rep.check(page.locator("#pt-opts").is_visible(), "bật thẻ → khung tuỳ chọn hiện")
            rep.check(page.locator("#pt-table .pt-row").count() == 3, "bảng có đúng 3 hàng",
                      f"{page.locator('#pt-table .pt-row').count()}")
            row1 = page.locator("#pt-table .pt-row").nth(0)
            rep.check("0:00" in row1.inner_text(), "hàng 1 có khoảng thời gian", row1.inner_text()[:40])
            # Sửa tiêu đề từng hàng.
            for i, title in enumerate(("Mở đầu chương trình", "Bản tin buổi sáng", "Thời tiết cuối tuần")):
                page.locator(".pt-title").nth(i).fill(title)
            page.wait_for_timeout(300)

            # ---------------- C: ảnh riêng + ảnh dùng chung ----------------
            print("\n[C] Ảnh riêng từng phần + ảnh dùng chung")
            page.locator(".pt-drop").nth(1).click()  # hàng 2 → input bền
            page.set_input_files("#file-pt-pick", IMG_RED)
            page.wait_for_timeout(300)
            rep.check("the_do" in page.locator(".pt-drop").nth(1).inner_text(),
                      "ảnh riêng phần 2 gắn đúng hàng", page.locator(".pt-drop").nth(1).inner_text())
            page.set_input_files("#file-pt-image", IMG_BLUE)
            page.wait_for_timeout(300)
            rep.check("the_xanhduong" in page.locator("#pt-image-name").inner_text(),
                      "ảnh dùng chung hiển thị tên", page.locator("#pt-image-name").inner_text())
            # Bật ảnh bìa từng phần + thẻ kết.
            page.check("#opt-pt-thumb")
            page.check("#opt-pt-end")
            page.wait_for_timeout(200)

            # ---------------- D: lớp preview ----------------
            print("\n[D] Lớp xem trước trên khung preview")
            page.locator("#pt-table .pt-row").nth(1).click()
            page.wait_for_timeout(200)
            layer = page.locator("#pt-preview-layer")
            rep.check(layer.is_visible(), "chọn hàng → lớp thẻ hiện trên khung preview")
            txt = layer.inner_text()
            rep.check("Bản tin buổi sáng" in txt, "lớp hiện đúng tiêu đề phần đang chọn", txt[:60])
            # Payload: bắt request /api/preview.
            page.route("**/api/preview", lambda r: catch(r, "preview"))
            page.click("#btn-preview")
            deadline = time.time() + 25
            while time.time() < deadline and "preview" not in caught:
                page.wait_for_timeout(200)
            op = caught.get("preview") or {}
            pt = op.get("part_title") or {}
            rep.check(pt.get("enabled") is True, "payload: part_title.enabled", str(pt)[:80])
            rep.check(pt.get("seconds") == 3 and pt.get("end_card", {}).get("enabled") is True,
                      "payload: seconds + thẻ kết", f"{pt.get('seconds')}/{pt.get('end_card')}")
            pp = {x.get("index"): x for x in pt.get("per_part", [])}
            rep.check(pp.get(2, {}).get("title") == "Bản tin buổi sáng" and pp.get(2, {}).get("image_ref") == "part_image_2",
                      "payload: per_part[2] có tiêu đề + image_ref", str(pp.get(2)))
            rep.check((op.get("thumbnail") or {}).get("per_part") is True, "payload: thumbnail.per_part")
            rep.check(caught.get("preview_files", 0) >= 2, "request mang ảnh part_image_N",
                      str(caught.get("preview_files")))
            # Bản xem thử xong sẽ TỰ MỞ hộp xem video (hidden=false) — đợi
            # nó mở rồi đóng hẳn (nút × xoá luôn job xem thử) và đợi yên ổn.
            try:
                page.wait_for_selector("#video-modal:not([hidden])", timeout=40000)
                closed = False
                for _ in range(10):
                    page.click("#video-modal-close", no_wait_after=True)
                    page.wait_for_timeout(800)
                    if not page.locator("#video-modal:not([hidden])").count():
                        closed = True
                        break
                rep.check(closed, "đóng hộp xem video của bản xem thử")
            except Exception:
                rep.check(False, "đóng hộp xem video của bản xem thử", "không thấy hộp mở")

            # ---------------- E: Cơ bản ----------------
            print("\n[E] Khối Cơ bản — đúng điều kiện + chiều cao + mobile")
            T.to_mode(page, "basic")
            page.wait_for_timeout(600)
            basic = page.locator("#pt-basic")
            rep.check(basic.is_visible(), "Cơ bản: khối thẻ hiện khi ≥ 2 phần")
            rep.check(page.locator("#opt-pt-enable-basic").is_checked(), "Cơ bản: công tắc đồng bộ đang BẬT")
            h = page.evaluate("document.documentElement.scrollHeight")
            rep.check(h <= 2500, "trang Cơ bản ≤ 2500px", f"{h}px")
            page.screenshot(path=f"{OUT}/basic-pt.png", full_page=False)
            # Tắt chia phần → khối ẩn.
            # Kiểm "không chia phần → ẩn" trên TRANG MỚI (sạch trạng thái sau
            # job xem thử): audio ngắn hơn giới hạn → không chia phần.
            f = ctx.new_page()
            f.on("dialog", lambda d: d.accept())  # xác nhận "Cắt cụt mất X% audio"
            f.set_viewport_size({"width": 1366, "height": 900})
            T.goto_home(f)
            T.to_mode(f, "advanced")
            f.set_input_files("#file-video", [T.VIDEO])
            f.set_input_files("#file-audio", [T.AUDIO_SHORT if hasattr(T, "AUDIO_SHORT") else T.A30S])
            T.wait_audio_probed(f)
            T.ensure_preset(f, "tiktok_9x16")
            f.click("#split-mode [data-split='split']")
            f.wait_for_timeout(400)
            rep.check(f.locator("#pt-advanced").is_visible(), "trang mới: chia ≥ 2 phần → nhóm thẻ hiện")
            # bật thẻ rồi tắt chia phần — giống dòng người dùng thật thao tác
            if not f.locator("#opt-pt-enable").is_checked():
                f.check("#opt-pt-enable")
            f.wait_for_timeout(400)
            f.click("#split-mode [data-split='cut']")
            f.wait_for_selector("#pt-advanced[hidden]", state="attached", timeout=8000)
            rep.check(f.locator("#pt-advanced").is_hidden(), "không chia phần → nhóm thẻ ẩn (Nâng cao)")
            T.to_mode(f, "basic")
            f.wait_for_timeout(400)
            rep.check(f.locator("#pt-basic").is_hidden(), "không chia phần → khối Cơ bản ẩn")
            f.close()
            T.to_mode(page, "advanced")
            page.click("#split-mode [data-split='split']")
            page.wait_for_timeout(600)
            # Mobile 375px: không tràn ngang.
            m = ctx.new_page()
            m.set_viewport_size({"width": 375, "height": 800})
            T.goto_home(m)
            T.to_mode(m, "advanced")
            m.set_input_files("#file-video", [T.VIDEO])
            m.set_input_files("#file-audio", T.A30S)
            T.wait_audio_probed(m)
            T.ensure_preset(m, "tiktok_9x16")
            m.click("#split-mode [data-split='split']")
            m.check("#opt-pt-enable")
            m.wait_for_timeout(800)
            overflow = m.evaluate("document.documentElement.scrollWidth - document.documentElement.clientWidth")
            rep.check(overflow <= 0, "mobile 375px không tràn ngang", f"{overflow}px")
            rep.check(m.locator(".pt-row").count() == 3, "mobile: bảng 3 hàng")
            m.screenshot(path=f"{OUT}/mobile-pt.png")
            # Không lỗi console.
            rep.check(not [e for e in errors if "favicon" not in e], "không lỗi console",
                      "; ".join(errors[:2])[:160])
            browser.close()
    finally:
        T.stop_server(proc)
    ok = rep.summary()
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
