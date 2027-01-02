#!/usr/bin/env python3
"""Chụp ảnh giao diện (desktop dark/light + mobile, Cơ bản và Nâng cao) để so
sánh trước/sau khi thiết kế lại — không phải test, chỉ là công cụ xem ảnh.

Chạy: python3 scripts/ui_shots.py <thư_mục_ra> [--bin <exe>] [--full]
      python3 scripts/ui_shots.py docs --docs     # 3 ảnh cho README (dark/light/mobile)
`--docs` nạp kịch bản thật (2 video + audio 30 s, chọn TikTok, chế độ Cơ bản)
và ghi `screenshot-dark.png`, `screenshot-light.png` (1440×900) +
`screenshot-mobile.png` (375×812) nén palette cho gọn.
Cần: target/release/radio-video-merger, playwright + chromium (+ Pillow cho --docs).
"""
import argparse
import os
import socket
import subprocess
import tempfile
import time
import urllib.request
from pathlib import Path

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/radio-video-merger"


def free_port():
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    port = s.getsockname()[1]
    s.close()
    return port


def set_theme(page, theme):
    cur = page.evaluate("document.documentElement.dataset.theme || 'dark'")
    if cur != theme:
        page.click("#btn-theme")
        page.wait_for_timeout(300)
    page.mouse.move(4, 600)  # không giữ hover trên nút theme sau khi bấm


def reveal_all(page):
    """Cuộn hết trang để các thẻ 'hiện dần khi cuộn tới' được mở rồi về đầu trang."""
    page.evaluate("""async () => { const h = document.documentElement.scrollHeight;
      for (let y = 0; y < h; y += 500) { window.scrollTo(0, y); await new Promise(r => setTimeout(r, 80)); }
      window.scrollTo(0, 0); }""")
    page.wait_for_timeout(3200)  # dự phòng 'hiện hết sau 3s' của lớp reveal


def load_scenario(page, media):
    """2 video + audio 30 s, chọn TikTok (như kịch bản của e2e_ui_front)."""
    page.set_input_files("#file-video", [f"{media}/v1.mp4", f"{media}/v2.mp4"])
    page.set_input_files("#file-audio", f"{media}/a30s.wav")
    for _ in range(50):
        if page.evaluate("[...document.querySelectorAll('#audio-list .audio-card .c-dur')].every((e) => e.textContent && e.textContent !== '0:00' && !/^đang/.test(e.textContent))"):
            break
        page.wait_for_timeout(400)
    pid = "tiktok_9x16"
    if not page.evaluate("(id) => document.querySelector(`.preset-chip[data-id='${id}']`)?.classList.contains('selected')", pid):
        page.click(f".preset-chip[data-id='{pid}']")
    page.wait_for_timeout(1200)


def shrink(path):
    """PNG 8-bit palette (như các ảnh cũ trong docs/) để ảnh README nhẹ."""
    from PIL import Image
    im = Image.open(path).convert("RGB")
    im.quantize(colors=256, method=Image.Quantize.MEDIANCUT).save(path, optimize=True)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("outdir")
    ap.add_argument("--bin", default=None)
    ap.add_argument("--full", action="store_true", help="chụp cả trang Cơ bản hết chiều dài")
    ap.add_argument("--docs", action="store_true", help="3 ảnh cho README với kịch bản thật")
    args = ap.parse_args()
    out = Path(args.outdir)
    out.mkdir(parents=True, exist_ok=True)
    port = free_port()
    data = Path(tempfile.mkdtemp(prefix="rvm-shots-"))
    env = {k: v for k, v in os.environ.items() if not k.startswith("RVM_")}
    env.update({"RVM_DATA_DIR": str(data), "RVM_PORT": str(port), "RVM_HOST": "127.0.0.1"})
    proc = subprocess.Popen([str(Path(args.bin) if args.bin else BIN)], env=env, stdout=subprocess.DEVNULL,
                            stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
    base = f"http://127.0.0.1:{port}"
    for _ in range(80):  # đợi server nghe cổng
        time.sleep(0.25)
        try:
            urllib.request.urlopen(base + "/api/presets", timeout=2).read()
            break
        except Exception:
            pass
    try:
        with sync_playwright() as p:
            browser = p.chromium.launch()
            media = None
            if args.docs:
                import sys
                sys.path.insert(0, str(ROOT / "scripts"))
                from e2e_lib import ensure_media
                media = ensure_media()
            views = [({"width": 1440, "height": 900}, "desktop"), ({"width": 375, "height": 812}, "mobile")]
            for vp, tag in views:
                ctx = browser.new_context(viewport=vp, device_scale_factor=1)
                page = ctx.new_page()
                page.goto(base)
                page.wait_for_selector("#auto-mode [data-mode='advanced']", timeout=20000)
                page.wait_for_timeout(900)
                if media:
                    load_scenario(page, media)
                reveal_all(page)
                if args.docs:
                    if tag == "desktop":
                        set_theme(page, "dark")
                        page.screenshot(path=str(out / "screenshot-dark.png"))
                        set_theme(page, "light")
                        page.screenshot(path=str(out / "screenshot-light.png"))
                    else:
                        set_theme(page, "dark")
                        page.screenshot(path=str(out / "screenshot-mobile.png"))
                    ctx.close()
                    continue
                for theme in ("dark", "light"):
                    set_theme(page, theme)
                    page.screenshot(path=str(out / f"{tag}-{theme}-basic.png"), full_page=args.full)
                set_theme(page, "dark")
                page.click("#auto-mode [data-mode='advanced']")
                page.wait_for_function("document.documentElement.getAttribute('data-mode') === 'advanced'")
                reveal_all(page)
                page.screenshot(path=str(out / f"{tag}-dark-advanced.png"), full_page=False)
                ctx.close()
            browser.close()
            if args.docs:
                for n in ("screenshot-dark.png", "screenshot-light.png", "screenshot-mobile.png"):
                    shrink(out / n)
                print("đã ghi 3 ảnh README vào", out)
    finally:
        proc.terminate()
        try:
            proc.wait(10)
        except Exception:
            proc.kill()


if __name__ == "__main__":
    main()
