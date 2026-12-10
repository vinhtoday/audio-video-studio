#!/usr/bin/env python3
"""Chụp ảnh màn hình hồi quy (desktop/mobile × dark/light) để so sánh pixel.

Chạy: python3 refactor_shots.py <thư_ra> [--port 3939]
Cùng dữ liệu vào → ảnh TRƯỚC (baseline F4) và SAU (tái cấu trúc) phải khớp.
"""
import argparse
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/radio-video-merger"
MEDIA = ROOT.parent / "e2e_media"


def free_port():
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    p = s.getsockname()[1]
    s.close()
    return p


def set_theme(page, theme):
    """Bật theme mong muốn bằng nút (giữ nguyên hành vi người dùng)."""
    cur = page.evaluate("document.documentElement.dataset.theme || 'dark'")
    want = "light" if theme == "light" else "dark"
    if cur != want:
        page.click("#btn-theme")
    page.wait_for_timeout(250)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("outdir")
    ap.add_argument("--port", type=int, default=0)
    ap.add_argument("--bin", default=None, help="binary server (mặc định target/release)")
    args = ap.parse_args()
    out = Path(args.outdir)
    out.mkdir(parents=True, exist_ok=True)

    port = args.port or free_port()
    bin_path = Path(args.bin) if args.bin else BIN
    data = Path(tempfile.mkdtemp(prefix="rvm-shots-"))
    env = {k: v for k, v in os.environ.items() if not k.startswith("RVM_")}
    env.update({"RVM_DATA_DIR": str(data), "RVM_PORT": str(port), "RVM_HOST": "127.0.0.1"})
    proc = subprocess.Popen([str(bin_path)], env=env, stdout=subprocess.DEVNULL,
                            stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
    base = f"http://127.0.0.1:{port}"
    errors = []
    try:
        for _ in range(80):
            try:
                urllib.request.urlopen(base + "/api/health", timeout=2).read()
                break
            except Exception:
                time.sleep(0.25)
        else:
            print("server không khởi động được")
            return 1

        with sync_playwright() as pw:
            browser = pw.chromium.launch()
            for viewport, name in [((1440, 900), "desktop"), ((375, 812), "mobile")]:
                page = browser.new_page(viewport={"width": viewport[0], "height": viewport[1]})
                # Tắt mọi animation (rule prefers-reduced-motion của app) →
                # ảnh tất định, so sánh pixel có ý nghĩa.
                page.emulate_media(reduced_motion="reduce")
                page.on("pageerror", lambda e: errors.append(str(e)))
                page.goto(base)
                page.wait_for_selector("#file-audio", state="attached")
                # Đợi các phần tải bất đồng bộ (preset, font, hàng đợi, kho).
                page.wait_for_load_state("networkidle")
                page.wait_for_timeout(700)
                for theme in ("dark", "light"):
                    set_theme(page, theme)
                    page.wait_for_timeout(200)
                    tag = f"{name}-{theme}"
                    page.screenshot(path=str(out / f"home-{tag}.png"))
                    page.screenshot(path=str(out / f"home-{tag}-full.png"), full_page=True)
                if name != "desktop":
                    page.close()
                    continue
                # Trạng thái có tương tác (desktop): chọn preset + thêm file + tab.
                set_theme(page, "dark")
                # 0.9.0: mặc định Cơ bản — phần tương tác cần các ô Nâng cao.
                page.wait_for_selector("#auto-mode [data-mode='advanced']")
                if page.get_attribute("html", "data-mode") != "advanced":
                    page.click("#auto-mode [data-mode='advanced']")
                page.wait_for_function("document.documentElement.getAttribute('data-mode') === 'advanced'")
                page.locator(".preset-chip").first.click()
                page.set_input_files("#file-video", str(MEDIA / "v1.mp4"))
                # Đợi thẻ clip hiện đủ meta (dung lượng · thời lượng) và
                # thumbnail khung đầu vẽ xong.
                page.wait_for_selector(".clip-card .c-meta span:nth-child(2)", timeout=10000)
                page.wait_for_timeout(900)
                page.screenshot(path=str(out / "with-clip.png"), full_page=True)
                page.click('[data-tab="sub"]')
                # Đợi nội dung async của tab (engine ASR) + mạng lặng.
                page.wait_for_selector("#sub-engine-block", state="visible")
                page.wait_for_load_state("networkidle")
                page.wait_for_timeout(500)
                page.screenshot(path=str(out / "tab-sub.png"), full_page=True)
                page.click('[data-tab="post"]')
                # Đợi đủ 5 ô xem trước caption theo nền tảng.
                page.wait_for_selector("[data-capcopy]", timeout=15000)
                page.wait_for_load_state("networkidle")
                page.wait_for_timeout(500)
                page.screenshot(path=str(out / "tab-post.png"), full_page=True)
                page.close()
            browser.close()
    finally:
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=10)
            except subprocess.TimeoutExpired:
                proc.kill()
        shutil.rmtree(data, ignore_errors=True)
    if errors:
        print("LỖI CONSOLE:", errors[:5])
        return 1
    n = len(list(out.glob("*.png")))
    print(f"OK — {n} ảnh trong {out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
