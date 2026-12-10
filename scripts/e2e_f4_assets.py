#!/usr/bin/env python3
"""E2E F4 — tệp đi kèm khi xuất: 1 video, 2 preset, chia 2 phần.

Kỳ vọng mỗi output (4 = 2 preset × 2 phần) có:
- `<tên>.jpg` đúng kích thước preset (đọc SOF của JPEG),
- `<tên>.txt` có biến đã thay ({ten}/{ngay}/{preset}/{phan}/{tong_phan}), dòng
  PHẦN x/y, hashtag chuẩn hoá (tự #, bỏ trùng, gộp hashtag chung), ghi công,
- `<tên>.credits.txt` gồm nguồn audio + BGM (đều thực sự dùng),
tất cả có trong zip VÀ trong kho video.

Phần cuối (Playwright, thiếu thì TỰ BỎ QUA): tab Đăng bài hiện đủ control,
gõ caption → xem trước từng nền tảng có đếm ký tự, thêm audio → hàng ghi công.
"""
import io
import json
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
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/radio-video-merger"
RUN = ROOT / "e2e_run/f4"
results = []


def check(name, ok, detail=""):
    results.append(ok)
    print(f"[{'OK' if ok else 'FAIL'}] {name}" + (f" — {detail}" if detail and not ok else ""))


def free_port():
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    p = s.getsockname()[1]
    s.close()
    return p


def api(port, path, method="GET", body=None, ctype=None, timeout=120):
    req = urllib.request.Request(f"http://127.0.0.1:{port}{path}", method=method)
    data = None
    if body is not None:
        data = body if isinstance(body, bytes) else json.dumps(body).encode()
        req.add_header("Content-Type", ctype or "application/json")
    with urllib.request.urlopen(req, data, timeout=timeout) as r:
        ct = r.headers.get("Content-Type", "")
        raw = r.read()
        return r.status, (json.loads(raw) if "json" in ct else raw)


def multipart(fields, files):
    b = "rvmf4boundary"
    out = b""
    for k, v in fields.items():
        out += f"--{b}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n".encode()
    for k, (fn, data, ft) in files.items():
        out += (
            f"--{b}\r\nContent-Disposition: form-data; name=\"{k}\"; filename=\"{fn}\"\r\n"
            f"Content-Type: {ft}\r\n\r\n"
        ).encode() + data + b"\r\n"
    out += f"--{b}--\r\n".encode()
    return out, f"multipart/form-data; boundary={b}"


def make_fixtures():
    os.makedirs(RUN, exist_ok=True)
    vid = RUN / "clip.mp4"
    subprocess.run(
        ["ffmpeg", "-y", "-hide_banner", "-loglevel", "error",
         "-f", "lavfi", "-i", "testsrc2=size=320x240:duration=2:rate=10",
         "-pix_fmt", "yuv420p", str(vid)],
        check=True,
    )
    aud = RUN / "radio.wav"

    def wav(path, seconds, freq):
        import math
        with wave.open(str(path), "wb") as w:
            w.setnchannels(1)
            w.setsampwidth(2)
            w.setframerate(16000)
            for i in range(int(16000 * seconds)):
                w.writeframes(struct.pack("<h", int(9000 * math.sin(2 * math.pi * freq * i / 16000))))

    wav(aud, 8.0, 440)
    bgm = RUN / "nhacnen.wav"
    wav(bgm, 3.0, 660)
    return vid, aud, bgm


def jpeg_dims(data: bytes):
    """Đọc kích thước JPEG từ marker SOF (không cần thư viện ảnh)."""
    i = 2
    while i + 9 < len(data):
        if data[i] != 0xFF:
            i += 1
            continue
        m = data[i + 1]
        if 0xC0 <= m <= 0xCF and m not in (0xC4, 0xC8, 0xCC):
            h, w = struct.unpack(">HH", data[i + 5:i + 9])
            return w, h
        if m in (0xD8, 0x01) or 0xD0 <= m <= 0xD7:
            i += 2
            continue
        seg_len = struct.unpack(">H", data[i + 2:i + 4])[0]
        i += 2 + seg_len
    return None


def main():
    data = Path(tempfile.mkdtemp(prefix="rvm-f4-"))
    port = free_port()
    # Như e2e_b2_split: chạy server với cwd riêng + presets_config.json ép
    # max_duration_sec nhỏ → audio 8s chia thành 2 phần đúng ý.
    run = RUN / "server"
    os.makedirs(run, exist_ok=True)
    with open(run / "presets_config.json", "w", encoding="utf-8") as f:
        json.dump({"presets": {
            "x_16x9": {"max_duration_sec": 4},
            "custom": {"max_duration_sec": 4},
        }}, f, ensure_ascii=False)
    env = {k: v for k, v in os.environ.items() if not k.startswith("RVM_")}
    env.update({"RVM_DATA_DIR": str(data), "RVM_PORT": str(port), "RVM_HOST": "127.0.0.1"})
    log = open(run / "server.log", "w")
    proc = subprocess.Popen([str(BIN)], cwd=run, env=env, stdout=log, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
    try:
        for _ in range(80):
            try:
                api(port, "/api/health")
                break
            except Exception:
                time.sleep(0.25)
        else:
            print((data / "server.log").read_text()[-2000:])
            return 1

        # 1. capabilities: caption_platforms đủ.
        _, cap = api(port, "/api/capabilities")
        cps = cap.get("caption_platforms", [])
        check(
            "capabilities có caption_platforms",
            {p["id"] for p in cps} >= {"tiktok", "facebook", "youtube_shorts", "threads", "x"},
            str(cps)[:150],
        )
        check(
            "captions_config.json được ghi vào thư mục dữ liệu (sửa được)",
            (data / "captions_config.json").is_file(),
        )

        # 2. Job: 1 video + 1 audio + BGM, 2 preset, chia 2 phần, bật cả 3 loại file kèm.
        vid, aud, bgm = make_fixtures()
        options = {
            "presets": [{"id": "x_16x9"}, {"id": "custom", "custom_width": 320, "custom_height": 180}],
            "split": {"mode": "split", "cuts": {"x_16x9": [4.0], "custom": [4.0]}},
            "thumbnail": {"enabled": True, "title": "{ten} — Buổi sáng", "position": "middle"},
            "caption": {
                "enabled": True,
                "platform": "x",
                "title": "{ten} — {ngay} ({preset})",
                "description": "Nghe {kenh} buổi sáng — phần {phan}/{tong_phan}",
                "hashtags": "nhacviet, #BuoiSang, nhacviet",
                "common_hashtags": "#radio",
            },
            "credits": [
                {"audio_index": 0, "title": "Nhạc A", "author": "X", "license": "CC-BY 4.0",
                 "url": "https://example.com/a", "attribution_text": "Bởi X"},
                {"bgm": True, "title": "Nhạc nền", "author": "Z", "license": "CC0"},
            ],
            "output_name": "Buoi sang",
        }
        body, ct = multipart(
            {"options": json.dumps(options)},
            {
                "videos": ("clip.mp4", vid.read_bytes(), "video/mp4"),
                "audio": ("radio.wav", aud.read_bytes(), "audio/wav"),
                "bgm": ("nhacnen.wav", bgm.read_bytes(), "audio/wav"),
            },
        )
        _, d = api(port, "/api/jobs", "POST", body, ct)
        job_id = d["job_id"]
        t0 = time.time()
        job = None
        while time.time() - t0 < 600:
            _, job = api(port, f"/api/jobs/{job_id}")
            if job["status"] in ("done", "error", "cancelled"):
                break
            time.sleep(0.7)
        check("job xong", job["status"] == "done", str(job.get("error"))[:300])
        check("4 output (2 preset × 2 phần)", job["done_count"] == 4, f"{job['done_count']}")
        check(
            "không có cảnh báo cắt caption (đủ trong giới hạn nền tảng X)",
            not [n for n in job.get("notes", []) if n.startswith("Caption:")],
            str(job.get("notes"))[:200],
        )

        # 3. Zip: đủ .jpg/.txt/.credits.txt cho từng output.
        _, zdata = api(port, f"/api/jobs/{job_id}/download", timeout=300)
        zf = zipfile.ZipFile(io.BytesIO(zdata))
        names = zf.namelist()
        videos = [n for n in names if n.endswith(".mp4")]
        check("zip có 4 video", len(videos) == 4, str(names))
        check("zip có 4 ảnh .jpg", len([n for n in names if n.endswith(".jpg")]) == 4, str(names))
        check("zip có 4 caption .txt", len([n for n in names if n.endswith(".txt") and not n.endswith(".credits.txt")]) == 4, str(names))
        check("zip có 4 .credits.txt", len([n for n in names if n.endswith(".credits.txt")]) == 4, str(names))

        # 4. Nội dung từng output.
        expect_dims = {"x_16x9": (1280, 720), "custom": (320, 180)}
        today = time.strftime("%Y-%m-%d")
        for video in sorted(videos):
            stem = video.rsplit("/", 1)[-1][:-4]
            folder = video.rsplit("/", 1)[0] if "/" in video else ""
            jpg = f"{folder}/{stem}.jpg" if folder else f"{stem}.jpg"
            txt = f"{folder}/{stem}.txt" if folder else f"{stem}.txt"
            cred = f"{folder}/{stem}.credits.txt" if folder else f"{stem}.credits.txt"
            dims = jpeg_dims(zf.read(jpg))
            preset = "x_16x9" if "_x_16x9" in stem else "custom"
            check(f"{stem}: .jpg đúng kích thước preset {expect_dims[preset]}", dims == expect_dims[preset], str(dims))
            content = zf.read(txt).decode("utf-8")
            phan = "1" if "phan1" in stem else "2"
            check(f"{stem}: PHẦN {phan}/2", f"PHẦN {phan}/2" in content, content[:250])
            check(f"{stem}: biến đã thay", "Buoi sang" in content and today in content and "{ten}" not in content, content[:250])
            check(
                f"{stem}: hashtag chuẩn hoá + gộp hashtag chung",
                "#nhacviet #BuoiSang #radio" in content,
                content[:400],
            )
            check(f"{stem}: ghi công trong .txt", "Nhạc A — X (CC-BY 4.0)" in content and "Bởi X" in content and "Nhạc nền — Z (CC0)" in content, content[-300:])
            credits_txt = zf.read(cred).decode("utf-8")
            check(
                f"{stem}: .credits.txt đủ nguồn audio + BGM",
                "Nhạc A" in credits_txt and "https://example.com/a" in credits_txt and "Nhạc nền" in credits_txt,
                credits_txt[:300],
            )

        # 5. Kho video: có đủ file kèm cạnh video.
        _, lib = api(port, "/api/library")
        lib_names = [it.get("display_name", "") for it in lib.get("items", [])]
        check(
            "kho có đủ .jpg/.txt/.credits.txt",
            len([n for n in lib_names if n.endswith(".jpg")]) == 4
            and len([n for n in lib_names if n.endswith(".txt") and not n.endswith(".credits.txt")]) == 4
            and len([n for n in lib_names if n.endswith(".credits.txt")]) == 4,
            str(lib_names)[:300],
        )

        # 6. (Playwright — thiếu thì TỰ BỎ QUA) tab Đăng bài + xem trước + ghi công.
        try:
            from playwright.sync_api import sync_playwright
        except ImportError:
            print("[BỎ QUA] Playwright chưa cài — bỏ qua phần UI của E2E F4.")
            playwright = None
        else:
            with sync_playwright() as pw:
                browser = pw.chromium.launch()
                page = browser.new_page()
                errors = []
                page.on("pageerror", lambda e: errors.append(str(e)))
                page.goto(f"http://127.0.0.1:{port}")
                page.wait_for_selector("#file-audio", state="attached")
                # 0.9.0: mặc định Cơ bản — tab Đăng bài cần Nâng cao cho đủ control.
                page.wait_for_selector("#auto-mode [data-mode='advanced']")
                if page.get_attribute("html", "data-mode") != "advanced":
                    page.click("#auto-mode [data-mode='advanced']")
                page.wait_for_function("document.documentElement.getAttribute('data-mode') === 'advanced'")
                page.click('[data-tab="post"]')
                page.wait_for_selector("#tab-post.show")
                check("tab Đăng bài: đủ control", page.is_visible("#th-enable") and page.is_visible("#cap-title") and page.is_visible("#cap-tags"))
                page.check("#th-enable")
                page.fill("#cap-title", "Buổi sáng thứ hai")
                page.fill("#cap-tags", "nhacviet, #BuoiSang, nhacviet")
                page.wait_for_selector("[data-capcopy]", timeout=10000)
                count = page.locator("[data-capcopy]").count()
                check("xem trước từng nền tảng (5) có nút copy", count >= 5, f"{count}")
                counts = page.locator("[data-count]").first.evaluate("el => el.parentElement.innerText")
                check("đếm ký tự tiêu đề hiện dạng x/limit", "/" in counts, counts)
                # Thêm audio → hàng ghi công xuất hiện theo file.
                page.set_input_files("#file-audio", str(aud))
                page.wait_for_timeout(800)
                check("hàng ghi công theo file audio", page.locator("#credits-list > div").count() == 1)
                page.locator("#credits-list input").nth(2).fill("CC-BY 4.0")
                page.wait_for_timeout(200)
                warn = page.text_content("#credits-warn") or ""
                check("cảnh báo CC-BY thiếu attribution", "CC-BY" in warn and "ghi công" in warn, warn[:150])
                check("không lỗi console UI F4", not errors, "; ".join(errors[:2]))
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
