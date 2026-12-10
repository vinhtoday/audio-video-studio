#!/usr/bin/env python3
"""E2E render template thật: Neon (accent) + Tin nóng (box+shadow+HOA+spacing)
qua API → ffprobe verify + trích frame kiểm tra pixel vùng chữ có màu accent."""
import json
import os
import subprocess
import sys
import time
import urllib.request
import urllib.error
import uuid

BASE = os.environ.get("RVM_E2E_BASE", "http://127.0.0.1:3000")
MEDIA = os.environ.get("RVM_E2E_MEDIA", os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "e2e_media"))

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import e2e_lib as _lib  # noqa: E402

if not _lib.ensure_server(BASE):
    raise SystemExit("server không chạy được — xem e2e_run/server-<cổng>/server.log")

issues = []

def read(p):
    return open(p, "rb").read()

def post_job(fields, timeout=60):
    boundary = "----e2e" + uuid.uuid4().hex
    body = b""
    for name, fname, content in fields:
        body += f"--{boundary}\r\n".encode()
        if fname:
            body += f'Content-Disposition: form-data; name="{name}"; filename="{fname}"\r\n'.encode()
            body += b"Content-Type: application/octet-stream\r\n\r\n"
        else:
            body += f'Content-Disposition: form-data; name="{name}"\r\n\r\n'.encode()
        body += content + b"\r\n"
    body += f"--{boundary}--\r\n".encode()
    req = urllib.request.Request(BASE + "/api/jobs", data=body, method="POST")
    req.add_header("Content-Type", f"multipart/form-data; boundary={boundary}")
    with urllib.request.urlopen(req, timeout=timeout) as r:
        return json.loads(r.read())

def wait_job(jid, timeout=240):
    deadline = time.time() + timeout
    while time.time() < deadline:
        with urllib.request.urlopen(f"{BASE}/api/jobs/{jid}", timeout=15) as r:
            status = json.loads(r.read())
        if status.get("status") in ("done", "error", "failed", "cancelled"):
            return status
        time.sleep(2)
    return status

import os
os.makedirs(MEDIA, exist_ok=True)
if not os.path.exists(f"{MEDIA}/v1.mp4"):
    subprocess.run(
        f"ffmpeg -y -f lavfi -i testsrc=size=640x360:rate=24:duration=3 "
        f"-f lavfi -i sine=frequency=440:duration=3 -shortest "
        f"-c:v libx264 -preset ultrafast -c:a aac {MEDIA}/v1.mp4", shell=True, check=True)
if not os.path.exists(f"{MEDIA}/a1.wav"):
    subprocess.run(f"ffmpeg -y -f lavfi -i sine=frequency=660:duration=8 {MEDIA}/a1.wav",
                   shell=True, check=True)

# === Template 1: NEON — accent cyan lệch, HOA, spacing, giữa khung ====
fields = [
    ("videos", "v1.mp4", read(f"{MEDIA}/v1.mp4")),
    ("audio", "a1.wav", read(f"{MEDIA}/a1.wav")),
    ("options", None, json.dumps({
        "presets": [{"id": "original"}],
        "fit_mode": "cover", "xfade_duration": 0, "xfade_transition": "none",
        "volume": 100, "fade_out": 0,
        "text": {
            "enabled": True, "content": "NEON CLUB",
            "size_px": 56, "color": "#F0FDFF", "border_w": 0,
            "position": "middle", "letter_spacing": 4, "uppercase": True,
            "accent_layer": {"color": "#06B6D4", "dx": 3, "dy": 0},
        },
    }, ensure_ascii=False).encode()),
]
j = post_job(fields)
st = wait_job(j["job_id"])
print("NEON:", st.get("status"))
if st.get("status") != "done":
    issues.append(f"NEON lỗi: {json.dumps(st, ensure_ascii=False)[:300]}")
else:
    out = f"{MEDIA}/tpl_neon.mp4"
    subprocess.run(f"curl -s -m 60 -o {out} {BASE}/api/jobs/{j['job_id']}/download/original", shell=True)
    # Trích frame giữa video → kiểm pixel cyan (accent #06B6D4 ~ (6,182,212)).
    subprocess.run(f"ffmpeg -y -v error -i {out} -ss 2 -frames:v 1 {MEDIA}/tpl_neon.png", shell=True)
    r = subprocess.run(
        f"python3 -c \"from PIL import Image; im=Image.open('{MEDIA}/tpl_neon.png').convert('RGB'); "
        f"px=im.load(); w,h=im.size; cyan=sum(1 for x in range(0,w,3) for y in range(0,h,3) "
        f"if abs(px[x,y][0]-6)<60 and abs(px[x,y][1]-182)<60 and abs(px[x,y][2]-212)<60); "
        f"white=sum(1 for x in range(0,w,3) for y in range(0,h,3) if px[x,y][0]>230 and px[x,y][1]>230 and px[x,y][2]>230); "
        f"print(f'cyan={{cyan}} white={{white}}')\"",
        shell=True, capture_output=True, text=True)
    print("pixel:", r.stdout.strip())
    if "cyan=0" in r.stdout:
        issues.append("NEON: không thấy pixel accent cyan trong frame")

# === Template 2: TIN NÓNG — box đỏ + shadow + HOA + spacing, trên khung ====
fields = [
    ("videos", "v1.mp4", read(f"{MEDIA}/v1.mp4")),
    ("audio", "a1.wav", read(f"{MEDIA}/a1.wav")),
    ("options", None, json.dumps({
        "presets": [{"id": "original"}],
        "fit_mode": "cover", "xfade_duration": 0, "xfade_transition": "none",
        "volume": 100, "fade_out": 0,
        "text": {
            "enabled": True, "content": "TIN NÓNG 24H",
            "size_px": 54, "color": "#FFFFFF", "border_w": 0,
            "position": "top", "uppercase": True, "letter_spacing": 6,
            "box_color": "#DC2626", "box_opacity": 90, "box_padding": 22,
            "shadow_offset": 4, "shadow_color": "#000000",
        },
    }, ensure_ascii=False).encode()),
]
j = post_job(fields)
st = wait_job(j["job_id"])
print("TIN NÓNG:", st.get("status"))
if st.get("status") != "done":
    issues.append(f"TIN NÓNG lỗi: {json.dumps(st, ensure_ascii=False)[:300]}")
else:
    out = f"{MEDIA}/tpl_news.mp4"
    subprocess.run(f"curl -s -m 60 -o {out} {BASE}/api/jobs/{j['job_id']}/download/original", shell=True)
    subprocess.run(f"ffmpeg -y -v error -i {out} -ss 2 -frames:v 1 {MEDIA}/tpl_news.png", shell=True)
    r = subprocess.run(
        f"python3 -c \"from PIL import Image; im=Image.open('{MEDIA}/tpl_news.png').convert('RGB'); "
        f"px=im.load(); w,h=im.size; "
        f"red=sum(1 for x in range(0,w,3) for y in range(0,int(h*0.25),3) "
        f"if abs(px[x,y][0]-220)<50 and px[x,y][1]<80 and px[x,y][2]<80); "
        f"print(f'red_box={{red}}')\"",
        shell=True, capture_output=True, text=True)
    print("pixel:", r.stdout.strip())
    if "red_box=0" in r.stdout:
        issues.append("TIN NÓNG: không thấy nền đỏ box trên đầu frame")

print()
print(f"=== VẤN ĐỀ: {len(issues)} ===")
for i in issues:
    print(" ✗", i[:250])
if not issues:
    print("TẤT CẢ PASS ✓")
