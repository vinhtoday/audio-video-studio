#!/usr/bin/env python3
"""E2E phụ đề tự động: audio TTS tiếng Việt → job với subtitle.auto=true
→ output phải chứa phụ đề (burn-in). Kiểm qua ảnh chụp frame giữa video."""
import os
import json, subprocess, sys, time, requests

BASE = "http://127.0.0.1:3000"
MEDIA = os.environ.get("RVM_E2E_MEDIA_LEGACY", os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "e2e_media", "legacy"))
OPTS = {
    "volume": 100, "fade_out": 0, "fast_mode": False, "fit_mode": "cover",
    "xfade_duration": 0, "xfade_transition": "fade",
    "presets": [{"id": "x_16x9"}],
    "text": {"enabled": False, "content": "", "font": {"kind": "default"}, "size_px": 42,
             "color": "#FFFFFF", "border_w": 3, "border_color": "#000000",
             "position": "bottom", "start_sec": None, "end_sec": None},
    # PHỤ ĐỀ TỰ ĐỘNG — không upload file nào.
    "subtitle": {"enabled": True, "auto": True, "font_size": 28, "color": "#FFFFFF",
                 "font": {"kind": "default"}},
    "watermark": {"enabled": False, "kind": "text", "channel_name": "", "font": {"kind": "default"},
                  "size_px": 36, "color": "#FFFFFF", "border_w": 2, "border_color": "#000000",
                  "shadow": False, "opacity_pct": 70, "margin_px": 24, "position": "bottom_right",
                  "logo_scale_pct": 18, "moving": False, "move_every_sec": 5},
}

files = [("videos", ("clip1.mp4", open(f"{MEDIA}/clip1.mp4", "rb"))),
         ("audio", ("speech_vi.wav", open("/tmp/speech_vi.wav", "rb")))]
r = requests.post(f"{BASE}/api/jobs", files=files,
                  data={"options": json.dumps(OPTS)}, timeout=120)
r.raise_for_status()
job = r.json()["job_id"]
print("job:", job)

t0 = time.time()
while time.time() - t0 < 300:
    d = requests.get(f"{BASE}/api/jobs/{job}", timeout=10).json()
    if d["status"] in ("done", "error", "cancelled"):
        break
    time.sleep(1)
print("status:", d["status"], "err:", d.get("error"))

if d["status"] != "done":
    print("KẾT QUẢ: FAIL — job không done")
    sys.exit(1)

# Tải output + cắt frame giữa video để soi chữ phụ đề.
url = f"{BASE}/api/jobs/{job}/stream/x_16x9"
with open("/tmp/sub_out.mp4", "wb") as f:
    f.write(requests.get(url, timeout=60).content)
subprocess.run(["ffmpeg", "-y", "-v", "error", "-ss", "3", "-i", "/tmp/sub_out.mp4",
                "-frames:v", "1", "/tmp/sub_frame.png"], check=True)

# ASR lại frame? Không — đơn giản hơn: dùng VLM? Tránh phụ thuộc. Cách chắc chắn:
# job log đã ghi "ASR sinh phụ đề". Kiểm output có phụ đề bằng cách so sánh frame
# có/không chữ: đo số pixel sáng ở dải dưới video (phụ đề trắng).
from PIL import Image
im = Image.open("/tmp/sub_frame.png").convert("L")
w, h = im.size
band = im.crop((0, int(h * 0.75), w, int(h * 0.97)))
hist = band.histogram()
bright = sum(hist[200:]) / max(1, sum(hist))
print(f"tỉ lệ pixel sáng dải phụ đề: {bright:.4f}")
# Không phụ đề: nền tối → bright < 0.01. Có dòng chữ trắng: bright > 0.02.
ok = bright > 0.02
print("KẾT QUẢ:", "PASS — phụ đề đã burn vào video" if ok else "FAIL — không thấy chữ")
sys.exit(0 if ok else 1)
