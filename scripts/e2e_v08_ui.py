#!/usr/bin/env python3
"""Nghiệm thu UI 0.8 bằng Playwright (Chromium headless).

Kiểm: "5 GB", chia phần 25s/giới hạn 10s (điểm UI so điểm job thật), Esc trả
focus, `.to-top` ≥ 44px ở 375px, lưu rồi mở lại dự án khôi phục tuỳ chọn +
file, danh sách ô thiếu nhãn rỗng sau khi có cue, `--help` thoát ngay.

Chạy: python3 scripts/e2e_v08_ui.py
"""
import json
import os
import shutil
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import e2e_lib as L  # noqa: E402
from playwright.sync_api import sync_playwright  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
BIN = str(ROOT / "target/release/radio-video-merger") + (".exe" if os.name == "nt" else "")
RUN = ROOT / "e2e_run/v08_ui"
PORT = int(os.environ.get("RVM_E2E_V08_UI_PORT", "3211"))
BASE = f"http://127.0.0.1:{PORT}"
MEDIA = RUN / "media"
L.BASE = BASE
L.MEDIA = str(MEDIA)


def start_server():
    shutil.rmtree(RUN, ignore_errors=True)
    (RUN / "data").mkdir(parents=True)
    (RUN / "presets_config.json").write_text(json.dumps({
        "presets": {
            "e2e_10s": {"name": "E2E 10 giây", "ratio": "9:16", "width": 360, "height": 640,
                        "max_duration_sec": 10}
        }
    }), encoding="utf-8")
    env = dict(os.environ, RVM_PORT=str(PORT), RVM_HOST="127.0.0.1",
               RVM_DATA_DIR=str(RUN / "data"))
    env.pop("RVM_WORKSPACE", None)
    log = open(RUN / "server.log", "w")
    proc = subprocess.Popen([BIN], cwd=RUN, env=env, stdout=log, stderr=subprocess.STDOUT,
                            start_new_session=True)
    for _ in range(60):
        time.sleep(0.25)
        try:
            with urllib.request.urlopen(f"{BASE}/api/health", timeout=2) as r:
                if r.status == 200:
                    return proc
        except Exception:
            pass
    proc.kill()
    raise SystemExit("server UI 0.8 không khởi động được")


def make_audio(path):
    MEDIA.mkdir(parents=True, exist_ok=True)
    subprocess.run(
        ["ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "sine=frequency=440:duration=25",
         "-af", "volume=enable='between(t,7.5,8.5)+between(t,15.5,16.5)':volume=0",
         "-ac", "2", "-ar", "44100", str(path)],
        check=True,
    )
    return path


def main():
    proc = start_server()
    ok = True
    try:
        L.ensure_media()
        audio = make_audio(MEDIA / "a25_ui.wav")
        video = Path(L.MEDIA) / "v1.mp4"
        srt = MEDIA / "cue.srt"
        srt.write_text("1\n00:00:00,000 --> 00:00:02,000\nXin chào\n\n2\n00:00:02,500 --> 00:00:04,000\nHẹn gặp lại\n", encoding="utf-8")

        with sync_playwright() as pw:
            browser = pw.chromium.launch()
            ctx = browser.new_context(viewport={"width": 1280, "height": 900})
            page = ctx.new_page()
            errors = []
            page.on("pageerror", lambda e: errors.append(str(e)))
            page.on("console", lambda m: errors.append(m.text) if m.type == "error" else None)
            page.goto(BASE, wait_until="networkidle")
            # 0.9.0: mặc định Cơ bản — test cần kho video + tuỳ chọn chia phần.
            page.wait_for_selector("#auto-mode [data-mode='advanced']")
            if page.get_attribute("html", "data-mode") != "advanced":
                page.click("#auto-mode [data-mode='advanced']")
            page.wait_for_function("document.documentElement.getAttribute('data-mode') === 'advanced'")

            rep = L.Report("0.8 UI")

            # 1) Đơn vị 1000: thanh kho hiện "5 GB" (K1: kho là thẻ thu gọn —
            #    phần tử tồn tại dù đang ẩn, đọc text bằng state=attached).
            page.wait_for_selector("#lib-usage-text", state="attached")
            usage = page.text_content("#lib-usage-text") or ""
            rep.check("5 GB" in usage, "thanh kho hiện '5 GB' (hệ 1000)", usage)
            rep.check("5.00 GB" not in usage, "không hiện '5.00 GB'", usage)

            # 2) Chia phần 25s / 10s — điểm UI so điểm job thật
            page.set_input_files("#file-video", str(video))
            page.set_input_files("#file-audio", str(audio))
            page.wait_for_timeout(1500)
            page.click('.preset-chip[data-id="e2e_10s"]')
            page.click('#split-mode [data-split="split"]')
            page.wait_for_selector(".sp-cut", timeout=15000)
            page.wait_for_timeout(1200)  # debounce 400ms + fetch + vẽ lại
            ui_cuts = [float(x) for x in page.eval_on_selector_all(".sp-cut", "els => els.map(e => e.getAttribute('aria-valuenow'))")]
            rep.check(len(ui_cuts) == 2, "UI vẽ 2 điểm cắt cho audio 25s / giới hạn 10s", str(ui_cuts))

            options = {
                "presets": [{"id": "e2e_10s"}], "quality": "fast", "volume": 100, "fade_out": 0,
                "fit_mode": "cover", "encoder": "auto",
                "text": {"enabled": False}, "subtitle": {"enabled": False},
                "watermark": {"enabled": False}, "split": {"mode": "split"},
            }
            job, jc = L.post_job([
                ("videos", video.name, video.read_bytes()),
                ("audio", audio.name, audio.read_bytes()),
                ("options", None, json.dumps(options).encode()),
            ])
            st = L.wait_job(job["job_id"], timeout=600)
            kids = sorted([c for c in st.get("children", []) if c.get("part")], key=lambda c: c["part"]["index"])
            job_cuts = [c["part"]["start"] for c in kids[1:]]
            diffs = [abs(a - b) for a, b in zip(ui_cuts, job_cuts)]
            rep.check(len(kids) == 3 and len(diffs) == 2 and all(d <= 0.05 for d in diffs),
                      "điểm UI khớp điểm job thật (≤ 0.05s)", f"ui={ui_cuts} job={job_cuts} lệch={diffs}")

            # 3) Esc trả focus về nút đã mở hộp
            def refresh_library():
                # K1: Kho là thẻ thu gọn ở cuối trang; cột phải sticky hết dính
                # khi cuộn về cuối — mở thẻ rồi bấm "Làm mới".
                page.evaluate("document.getElementById('card-library').scrollIntoView({block:'end'})")
                page.wait_for_timeout(400)
                if not page.evaluate("document.getElementById('card-library').open"):
                    page.click("#card-library .sec-title")
                    page.wait_for_timeout(500)
                page.click("#lib-refresh")

            refresh_library()
            page.wait_for_selector('.out-view-btn[title="Xem"]', timeout=15000)
            view = page.query_selector('.out-view-btn[title="Xem"]')
            view.click()
            page.wait_for_selector("#video-modal:not([hidden])")
            page.keyboard.press("Escape")
            page.wait_for_timeout(300)
            focused = view.evaluate("e => e === document.activeElement")
            rep.check(focused, "Esc đóng hộp xem và trả focus về nút đã mở")

            # 3b) Phần tử đã mở bị gỡ khỏi DOM → focus về #btn-export
            refresh_library()
            page.wait_for_selector('.out-view-btn[title="Xem"]', timeout=15000)
            view2 = page.query_selector('.out-view-btn[title="Xem"]')
            view2.click()
            page.wait_for_selector("#video-modal:not([hidden])")
            view2.evaluate("e => e.remove()")
            page.keyboard.press("Escape")
            page.wait_for_timeout(300)
            active_id = page.evaluate("document.activeElement && document.activeElement.id")
            rep.check(active_id == "btn-export", "opener đã gỡ khỏi DOM → focus về #btn-export", active_id)

            # 4) Lưu dự án → đổi tuỳ chọn → mở lại khôi phục
            page.eval_on_selector("#opt-volume", "el => { el.value='75'; el.dispatchEvent(new Event('input',{bubbles:true})); }")
            page.eval_on_selector("#opt-name", "el => { el.value='Dự án E2E'; el.dispatchEvent(new Event('input',{bubbles:true})); }")
            dialog_text = {"value": "Dự án E2E"}
            def dialog_handler(d):
                d.accept(dialog_text["value"])
            page.on("dialog", dialog_handler)
            page.click("#btn-project-save")
            page.wait_for_timeout(1800)
            page.eval_on_selector("#opt-volume", "el => { el.value='40'; el.dispatchEvent(new Event('input',{bubbles:true})); }")
            page.eval_on_selector("#opt-name", "el => { el.value='Tên khác'; el.dispatchEvent(new Event('input',{bubbles:true})); }")
            page.click("#btn-project-open")
            page.wait_for_selector(".project-row", timeout=15000)
            page.click(".project-row .p-actions button:has-text('Mở')")
            page.wait_for_function("document.querySelector('#opt-volume').value === '75'", timeout=15000)
            page.wait_for_timeout(1200)
            vol = page.input_value("#opt-volume")
            name = page.input_value("#opt-name")
            cards = page.eval_on_selector_all(".audio-card", "els => els.length")
            clips = page.eval_on_selector_all(".clip-card", "els => els.length")
            preset_on = page.eval_on_selector('.preset-chip[data-id="e2e_10s"]', "e => e.classList.contains('selected')")
            rep.check(vol == "75", "mở dự án khôi phục âm lượng", vol)
            rep.check(name == "Dự án E2E", "mở dự án khôi phục tên sản phẩm", name)
            rep.check(cards == 1 and clips == 1, "mở dự án nạp lại 1 audio + 1 video", f"audio={cards} video={clips}")
            rep.check(preset_on, "mở dự án khôi phục preset đã chọn")

            # 4b) Đổi tên + xoá có xác nhận
            dialog_text["value"] = "Dự án E2E Đổi"
            page.click(".project-row .p-actions button:has-text('Đổi tên')")
            page.wait_for_function("document.querySelector('.project-row .p-name')?.textContent.includes('Đổi')", timeout=10000)
            rep.check("Đổi" in (page.text_content(".project-row .p-name") or ""), "đổi tên dự án có hiệu lực")
            page.click(".project-row .p-actions button:has-text('Xoá')")
            page.wait_for_function("!document.querySelector('.project-row')", timeout=10000)
            rep.check(page.query_selector(".project-row") is None, "xoá dự án có xác nhận → biến khỏi danh sách")

            # 5) Nhãn ô nhập: nạp .srt để bảng cue có dữ liệu rồi đo
            page.set_input_files("#cue-srt-input", str(srt))
            page.wait_for_selector("#cue-tbody tr", state="attached", timeout=10000)
            page.wait_for_timeout(300)
            missing = page.evaluate(
                "[...document.querySelectorAll('input:not([type=hidden]),select,textarea')]"
                ".filter(e=>!e.labels?.length&&!e.getAttribute('aria-label')&&!e.title&&!e.getAttribute('aria-labelledby'))"
                ".map(e=>e.id||e.className||e.tagName)"
            )
            rep.check(missing == [], "không còn ô nhập thiếu nhãn (kể cả bảng cue)", str(missing))

            # 6) Mobile 375px: .to-top ≥ 44px, không tràn ngang
            mobile = browser.new_context(viewport={"width": 375, "height": 812}, is_mobile=True, has_touch=True)
            mp = mobile.new_page()
            merr = []
            mp.on("pageerror", lambda e: merr.append(str(e)))
            mp.on("console", lambda m: merr.append(m.text) if m.type == "error" else None)
            mp.goto(BASE, wait_until="networkidle")
            mp.evaluate("window.scrollTo(0, document.body.scrollHeight)")
            mp.wait_for_selector(".to-top.show", timeout=10000)
            mp.wait_for_timeout(1500)  # chờ transition spring (scale .9 → 1) hết hẳn
            box = mp.query_selector(".to-top").bounding_box()
            rep.check(box and box["width"] >= 44 and box["height"] >= 44,
                      ".to-top vùng bấm ≥ 44px ở 375px", str(box))
            overflow = mp.evaluate("document.documentElement.scrollWidth - window.innerWidth")
            rep.check(overflow <= 1, "375px không tràn ngang", f"{overflow}px")
            rep.check(merr == [], "mobile không lỗi console", str(merr[:2]))
            mobile.close()

            rep.check(errors == [], "desktop không lỗi console", str(errors[:3]))
            ok = rep.summary()
            browser.close()
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            proc.kill()

    # 7) CLI --help / --version thoát ngay, không mở server
    rep2 = L.Report("0.8 CLI")
    for args, needle in [(["--help"], "--check"), (["-h"], "--check"), (["--version"], "Radio Video Studio"), (["-V"], "Radio Video Studio")]:
        r = subprocess.run([BIN, *args], capture_output=True, text=True, timeout=15)
        rep2.check(r.returncode == 0 and needle in r.stdout, f"{' '.join(args)} → exit 0 + in trợ giúp/phiên bản", f"rc={r.returncode} {r.stdout[:80]!r}")
    r = subprocess.run([BIN, "--foo"], capture_output=True, text=True, timeout=15)
    rep2.check(r.returncode == 1 and "--help" in (r.stderr + r.stdout), "tham số lạ → exit 1 + gợi ý --help", f"rc={r.returncode} {r.stderr[:80]!r}")
    ok = rep2.summary() and ok
    return ok


if __name__ == "__main__":
    sys.exit(0 if main() else 1)
