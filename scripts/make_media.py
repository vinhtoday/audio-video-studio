#!/usr/bin/env python3
"""Sinh media test chuẩn cho mọi bộ E2E — idempotent (chỉ tạo khi thiếu).

Media: e2e_media/legacy/ trong repo (đổi được bằng RVM_E2E_MEDIA_LEGACY)
  - clip1.mp4  640x360  4.0s  (testsrc + màu xanh dương)
  - clip2.mp4  1280x720 4.0s  (smptebars)
  - clip3.mp4  = copy clip1 (clip cùng size cho preset original)
  - radio8s.mp3 8s sine 440Hz
  - subs.srt  phụ đề mẫu
  - logo.png   200x80 đỏ đặc
"""
import os
import shutil
import subprocess

MEDIA = os.environ.get("RVM_E2E_MEDIA_LEGACY", os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "e2e_media", "legacy"))
os.makedirs(MEDIA, exist_ok=True)


def sh(cmd):
    r = subprocess.run(cmd, capture_output=True, text=True)
    if r.returncode != 0:
        raise SystemExit(f"FAIL: {' '.join(cmd[:3])}…\n{r.stderr[-500:]}")


def make(name, cmd):
    path = os.path.join(MEDIA, name)
    if os.path.exists(path) and os.path.getsize(path) > 0:
        print(f"  có sẵn: {name}")
        return path
    sh(cmd + [path])
    print(f"  tạo: {name}")
    return path


print("Chuẩn bị media test:")
make("clip1.mp4", [
    "ffmpeg", "-y", "-loglevel", "error",
    "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=30:duration=4",
    "-f", "lavfi", "-i", "sine=frequency=440:duration=4",
    "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p",
    "-c:a", "aac", "-shortest",
])
make("clip2.mp4", [
    "ffmpeg", "-y", "-loglevel", "error",
    "-f", "lavfi", "-i", "smptebars=size=1280x720:rate=30:duration=4",
    "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p",
])
make("radio8s.mp3", [
    "ffmpeg", "-y", "-loglevel", "error",
    "-f", "lavfi", "-i", "sine=frequency=440:duration=8",
    "-c:a", "libmp3lame", "-b:a", "128k",
])
# radio60s: 60s sine 220Hz — cho test cancel/long-job (e2e_deep J)
make("radio60s.mp3", [
    "ffmpeg", "-y", "-loglevel", "error",
    "-f", "lavfi", "-i", "sine=frequency=220:duration=60",
    "-c:a", "libmp3lame", "-b:a", "128k",
])
# gray.mp4: 640x360 nền tối trung tính 5s — nền đủ tối để chữ mờ (opacity 20%)
# vẫn phân biệt được với nền (sum pixel nước 20% ≈ 268 < 400, 100% = 765 > 700).
make("gray.mp4", [
    "ffmpeg", "-y", "-loglevel", "error",
    "-f", "lavfi", "-i", "color=c=0x303030:size=640x360:rate=30:duration=5",
    "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p",
])
# clip3 = copy clip1
if not os.path.exists(f"{MEDIA}/clip3.mp4"):
    shutil.copy(f"{MEDIA}/clip1.mp4", f"{MEDIA}/clip3.mp4")
    print("  tạo: clip3.mp4")

logo = os.path.join(MEDIA, "logo.png")
if not os.path.exists(logo):
    sh(["ffmpeg", "-y", "-loglevel", "error",
        "-f", "lavfi", "-i", "color=c=red:size=200x80:duration=1",
        "-frames:v", "1", logo])
    print("  tạo: logo.png")

srt = os.path.join(MEDIA, "subs.srt")
if not os.path.exists(srt):
    with open(srt, "w", encoding="utf-8") as f:
        f.write("""1
00:00:00,000 --> 00:00:04,000
Xin chào phụ đề

2
00:00:04,000 --> 00:00:08,000
Dòng thứ hai — tiếng Việt OK
""")
    print("  tạo: subs.srt")

print("Xong.")
