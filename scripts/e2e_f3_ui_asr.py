#!/usr/bin/env python3
"""Nghiệm thu UI F3 bằng Playwright (Chromium headless) — ASR engine + bảng cue.

Server riêng (cổng 3206, data dir riêng) rồi mở giao diện thật:

 A. Tab Phụ đề: khối engine hiện khi chọn nguồn "Tự động"; nhãn engine đúng lựa
    chọn ("Chạy trên máy bạn" khi local, "Dùng dịch vụ online" khi online) —
    cả nhãn cạnh nút nguồn lẫn nhãn cạnh select; model/ngôn ngữ/karaoke có mặt.
 B. Bảng cue sửa được: mở file .srt mẫu → từng dòng có input bắt đầu/kết thúc
    (mm:ss.s) và nội dung; sửa mốc → chuẩn hoá về mm:ss.s; tìm & thay đổi chữ;
    xoá dòng; "Dùng phụ đề này khi xuất" chuyển nguồn sang "Tệp .srt" + badge.
 C. Nút "Nhận dạng": gửi POST /api/asr đúng payload (engine/model/ngôn ngữ/
    karaoke/màu + file audio); job xong → bảng cue + nhãn "Chạy trên máy bạn"
    hiện đúng (backend bị bắt route để trả job mẫu — không cần whisper).
 D. Không lỗi console; bố cục điện thoại 375px không tràn ngang.

Chạy: python3 scripts/e2e_f3_ui_asr.py
"""
import json
import math
import os
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import time
import urllib.request
import wave
from pathlib import Path

from playwright.sync_api import sync_playwright

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BIN = f"{ROOT}/target/release/radio-video-merger"
RUN = f"{ROOT}/e2e_run/f3_ui"
PORT = int(os.environ.get("RVM_E2E_UI_PORT", "3206"))
BASE = f"http://127.0.0.1:{PORT}"
results = []


def check(name, ok, detail=""):
    results.append(ok)
    print(f"[{'OK' if ok else 'FAIL'}] {name}" + (f" — {detail}" if detail and not ok else ""))


def free_port():
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    port = s.getsockname()[1]
    s.close()
    return port


def make_wav(path, seconds=2.0):
    with wave.open(str(path), "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(16000)
        for i in range(int(16000 * seconds)):
            w.writeframes(struct.pack("<h", int(9000 * math.sin(2 * math.pi * 440 * i / 16000))))


FIXTURE_SRT = """1
00:00:00,000 --> 00:00:02,500
Buổi sáng thứ hai.

2
00:00:02,500 --> 00:00:05,000
Trời rất đẹp.
"""


def main():
    data = Path(tempfile.mkdtemp(prefix="rvm-f3-ui-"))
    os.makedirs(RUN, exist_ok=True)
    port = free_port() if os.environ.get("RVM_E2E_UI_PORT") is None else PORT
    env = {k: v for k, v in os.environ.items() if not k.startswith("RVM_")}
    env.update({"RVM_DATA_DIR": str(data), "RVM_PORT": str(port), "RVM_HOST": "127.0.0.1"})
    log = open(data / "server.log", "w")
    proc = subprocess.Popen([BIN], env=env, stdout=log, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
    base = f"http://127.0.0.1:{port}"
    try:
        for _ in range(80):
            try:
                urllib.request.urlopen(f"{base}/api/health", timeout=2).read()
                break
            except Exception:
                time.sleep(0.25)
        else:
            print(open(data / "server.log").read()[-2000:])
            return 1

        wav = Path(RUN) / "giong_noi.wav"
        make_wav(wav)
        srt_fix = Path(RUN) / "phu_de_mau.srt"
        srt_fix.write_text(FIXTURE_SRT, encoding="utf-8")

        asr_calls = []

        def route_asr(route):
            body = route.request.post_data_buffer or b""
            asr_calls.append(body)
            route.fulfill(
                status=202,
                content_type="application/json",
                body=json.dumps({"id": "f3jobui", "status": "queued", "progress": 0.0, "label": "test"}),
            )

        def route_job(route):
            route.fulfill(
                status=200,
                content_type="application/json",
                body=json.dumps({
                    "id": "f3jobui", "status": "done", "progress": 100.0,
                    "done_count": 2, "total_count": 2, "children": [],
                    "asr": {
                        "engine": "local", "engine_label": "Chạy trên máy bạn",
                        "model": "tiny", "language": "vi", "karaoke": False,
                        "has_words": True, "warnings": [],
                        "cues": [
                            {"start": 0.0, "end": 2.5, "text": "Buổi sáng thứ hai."},
                            {"start": 2.5, "end": 5.0, "text": "Trời rất đẹp."},
                        ],
                        "srt": FIXTURE_SRT, "ass": "[Script Info]\n",
                    },
                }),
            )

        with sync_playwright() as pw:
            browser = pw.chromium.launch()
            page = browser.new_page(viewport={"width": 1280, "height": 900})
            errors = []
            page.on("pageerror", lambda e: errors.append(str(e)))
            page.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
            page.route("**/api/asr", route_asr)
            page.route("**/api/jobs/f3jobui", route_job)
            page.goto(base)
            page.wait_for_selector("#file-audio", state="attached")
            # 0.9.0: mặc định Cơ bản — khối engine nằm trong nhóm Nâng cao.
            page.wait_for_selector("#auto-mode [data-mode='advanced']")
            if page.get_attribute("html", "data-mode") != "advanced":
                page.click("#auto-mode [data-mode='advanced']")
            page.wait_for_function("document.documentElement.getAttribute('data-mode') === 'advanced'")

            # A. Tab phụ đề + khối engine + nhãn engine đúng lựa chọn.
            page.click('[data-tab="sub"]')
            page.wait_for_selector("#sub-engine-block", state="attached")
            # Khối engine theo NGUỒN phụ đề (như font/màu vẫn hiện luôn).
            check("khối engine hiện khi nguồn Tự động", page.is_visible("#sub-engine-block"))
            page.check("#sub-enable")
            page.click('[data-subsrc="file"]')
            check("khối engine ẩn khi nguồn Tệp .srt", not page.is_visible("#sub-engine-block"))
            page.click('[data-subsrc="auto"]')
            page.wait_for_selector("#sub-engine-block", state="visible")
            sel = page.locator("#sub-asr-engine")
            sel.select_option("local")
            check("nhãn local", page.text_content("#asr-engine-label").strip() == "Chạy trên máy bạn"
                  and page.text_content("#subsrc-auto-label").strip() == "Chạy trên máy bạn")
            sel.select_option("online")
            check("nhãn online", page.text_content("#asr-engine-label").strip() == "Dùng dịch vụ online"
                  and page.text_content("#subsrc-auto-label").strip() == "Dùng dịch vụ online")
            sel.select_option("local")
            check("chọn model + ngôn ngữ + karaoke",
                  page.input_value("#sub-asr-model") in ("tiny", "base", "small", "medium")
                  and page.input_value("#sub-asr-lang") in ("vi", "auto", "en")
                  and page.input_value("#sub-karaoke-read").startswith("#")
                  and page.input_value("#sub-karaoke-unread").startswith("#"))

            # B. Bảng cue: mở .srt mẫu, sửa mốc/chữ, tìm & thay, xoá, dùng khi xuất.
            page.set_input_files("#cue-srt-input", str(srt_fix))
            page.wait_for_selector("#cue-block", state="visible")
            rows = page.locator("#cue-tbody tr")
            check("bảng cue có 2 dòng", rows.count() == 2, f"co {rows.count()}")
            check("mốc hiển thị mm:ss.s", page.input_value("#cue-tbody tr:first-child .cue-start") == "00:00.0"
                  and page.input_value("#cue-tbody tr:nth-child(2) .cue-start") == "00:02.5")
            txt = page.locator("#cue-tbody tr:first-child .cue-text")
            txt.fill("Buổi sáng thứ ba.")
            page.locator("#cue-tbody tr:first-child .cue-end").fill("0:10.5")
            page.locator("#cue-tbody tr:first-child .cue-end").blur()
            check("mốc sửa được, chuẩn hoá mm:ss.s",
                  page.input_value("#cue-tbody tr:first-child .cue-end") == "00:10.5")
            page.fill("#cue-find", "Trời")
            page.fill("#cue-replace", "Nắng")
            page.click("#btn-cue-replace")
            check("tìm & thay đổi chữ",
                  page.input_value("#cue-tbody tr:nth-child(2) .cue-text") == "Nắng rất đẹp.")
            check("dòng đã sửa giữ nguyên chữ đã nhập",
                  page.input_value("#cue-tbody tr:first-child .cue-text") == "Buổi sáng thứ ba.")
            page.locator("#cue-tbody tr:first-child button").click()
            check("xoá dòng cue", page.locator("#cue-tbody tr").count() == 1)
            page.click("#btn-cue-use")
            check("dùng phụ đề này → nguồn tệp .srt + badge",
                  "selected" in (page.get_attribute('[data-subsrc="file"]', "class") or "")
                  and "đã nhận dạng" in page.text_content("#sub-file-badge"))

            # C. Nút Nhận dạng: payload đúng + job xong hiện bảng/nhãn.
            page.click('[data-subsrc="auto"]')
            page.wait_for_selector("#sub-engine-block", state="visible")
            page.set_input_files("#file-audio", str(wav))
            page.wait_for_timeout(600)  # để probe audio xong
            page.check("#sub-karaoke")
            page.click("#btn-asr-run")
            page.wait_for_function("document.querySelector('#cue-tbody') && document.querySelector('#cue-tbody').children.length === 2",
                                   timeout=15000)
            check("job xong → bảng cue hiện", page.locator("#cue-tbody tr").count() == 2)
            check("nhãn engine sau job = Chạy trên máy bạn",
                  "Chạy trên máy bạn" in page.text_content("#asr-status"))
            body = asr_calls[0] if asr_calls else b""
            opts = None
            if body:
                m = [part for part in body.split(b"\r\n") if b'"engine"' in part]
                if m:
                    opts = json.loads(m[0].split(b"\r\n\r\n")[-1] if b"\r\n\r\n" in m[0] else m[0])
            check("payload /api/asr đúng",
                  opts is not None and opts.get("engine") == "local" and opts.get("karaoke") is True
                  and opts.get("model") in ("tiny", "base", "small", "medium")
                  and opts.get("language") in ("vi", "auto")
                  and str(opts.get("karaoke_read_color", "")).startswith("#"),
                  str(opts)[:300])
            check("gửi kèm file audio", body.count(b"Content-Disposition: form-data; name=\"audio\"") >= 1)

            # D. Không lỗi console; 375px không tràn ngang.
            check("không lỗi console", not errors, "; ".join(errors[:3]))
            page.set_viewport_size({"width": 375, "height": 720})
            page.wait_for_timeout(700)
            overflow = page.evaluate("document.documentElement.scrollWidth > document.documentElement.clientWidth + 1")
            check("375px không tràn ngang", not overflow)
            browser.close()
    finally:
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=10)
            except subprocess.TimeoutExpired:
                proc.kill()
        log.close()
        shutil.rmtree(data, ignore_errors=True)
    print(f"Kết quả: {sum(results)}/{len(results)}")
    return 0 if all(results) else 1


if __name__ == "__main__":
    sys.exit(main())
