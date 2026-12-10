#!/usr/bin/env python3
"""E2E visualizer sóng (sau bản sửa 1/5 + bicubic): render lại đúng job
"full" của e2e_v04.py rồi đo pixel xanh trong vùng viz."""
import os
import sys, os, tempfile
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
os.environ.setdefault("RVM_BASE", "http://127.0.0.1:3100")
import e2e_lib as L

L.MEDIA = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "e2e_media")

if not L.ensure_server(L.BASE):
    raise SystemExit("server không chạy được — xem e2e_run/server-<cổng>/server.log")

L.ensure_media()

# Tái tạo media nếu sandbox đã xoá (đúng tham số của e2e_v04.py)
import subprocess, pathlib
bg = pathlib.Path(L.MEDIA) / "bg.mp4"
a6 = pathlib.Path(L.MEDIA) / "a6.wav"
if not bg.exists():
    subprocess.run(["ffmpeg", "-y", "-f", "lavfi", "-i",
                    "color=c=0x202020:s=640x360:d=3:r=30", "-pix_fmt", "yuv420p", str(bg)],
                   check=True, capture_output=True)
if not a6.exists():
    subprocess.run(["ffmpeg", "-y", "-f", "lavfi", "-i",
                    "sine=frequency=440:duration=6",
                    "-af", "tremolo=f=2:d=0.9", str(a6)],
                   check=True, capture_output=True)

SRT = "1\n00:00:00,000 --> 00:00:03,000\nXin chào các bạn\n\n2\n00:00:03,500 --> 00:00:05,500\nHẹn gặp lại\n"

options = {
    "presets": [{"id": "tiktok_9x16"}],
    "quality": "fast",
    "volume": 100,
    "fade_out": 0,
    "text": {"enabled": False},
    "subtitle": {"enabled": False},
    "watermark": {"enabled": False},
    "visuals": {"visualizer": "wave", "progress_bar": False},
}

files = [("videos", "bg.mp4", bg.read_bytes()),
         ("audio", "a6.wav", a6.read_bytes()),
         ("subtitle", "sub.srt", SRT.encode("utf-8"))]

r, _ = L.post_job([("options", None, __import__("json").dumps(options).encode())] + files)
jid = r["job_id"]
st = L.wait_job(jid)
print("job:", jid, "→", st["status"])
assert st["status"] == "done", st
L.download(jid, "tiktok_9x16", f"{L.MEDIA}/viz_wave.mp4")
print("đã tải viz_wave.mp4")

# Đo pixel "xanh neon" (G trội hơn R/B) trong vùng viz TikTok 1080x1920
import numpy as np
from PIL import Image
ok = False
for t in (1.0, 2.0, 4.0):
    im = np.asarray(Image.open(L.frame_at(f"{L.MEDIA}/viz_wave.mp4", t, os.path.join(tempfile.gettempdir(), "viz_frame.png"))).convert("RGB"), dtype=np.int16)
    region = im[1094:1440, :, :]
    # Nền = màu trung vị của chính dải visualizer (video nền trong bộ test
    # là màu đặc). Điểm "khác nền" = chênh > 20 ở bất kỳ kênh nào; ngưỡng là
    # TỈ LỆ điểm ảnh trong dải (≥ 0.5%), không phải số pixel tuyệt đối.
    bg = np.median(region.reshape(-1, 3), axis=0)
    diff = np.max(np.abs(region - bg), axis=2)
    ratio = float((diff > 20).mean())
    g = region[:, :, 1]
    mx = np.maximum(region[:, :, 0], region[:, :, 2])
    cnt20 = int(((g - mx) > 20).sum())
    mean_g = float(region[:, :, 1].mean())
    # bbox pixel xanh toàn khung
    full_g = im[:, :, 1]; full_mx = np.maximum(im[:, :, 0], im[:, :, 2])
    mask = (full_g - full_mx) > 20
    ys, xs = np.nonzero(mask)
    bbox = (int(xs.min()), int(ys.min()), int(xs.max()), int(ys.max())) if len(xs) else None
    print(f"t={t}s | tỉ lệ pixel khác nền trong dải viz: {ratio:.2%} (ngưỡng 0.5%) | "
          f"pixel xanh: {cnt20} | G trung bình: {mean_g:.1f} | bbox xanh: {bbox}")
    if ratio >= 0.005:
        ok = True
print("KẾT LUẬN:", "PASS — sóng hiển thị rõ" if ok else "FAIL — vẫn không thấy sóng")
sys.exit(0 if ok else 1)
