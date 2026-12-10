#!/usr/bin/env python3
"""E2E sweep bản chuẩn: POST multipart đúng format, nhiều kịch bản,
poll tới xong, verify output bằng ffprobe, gom mọi lỗi."""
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
results = []

def sh(cmd, check=True):
    r = subprocess.run(cmd, shell=True, capture_output=True, text=True)
    if check and r.returncode != 0:
        issues.append(f"lệnh thất bại: {cmd}\n{r.stderr[-300:]}")
    return r

def make_media():
    os.makedirs(MEDIA, exist_ok=True)
    # video có tiếng 3s, video không tiếng 2s, audio 8s
    sh(f"ffmpeg -y -f lavfi -i testsrc=size=640x360:rate=24:duration=3 "
       f"-f lavfi -i sine=frequency=440:duration=3 -shortest "
       f"-c:v libx264 -preset ultrafast -c:a aac {MEDIA}/v1.mp4")
    sh(f"ffmpeg -y -f lavfi -i testsrc2=size=640x360:rate=24:duration=2 "
       f"-c:v libx264 -preset ultrafast {MEDIA}/v2.mp4")
    sh(f"ffmpeg -y -f lavfi -i sine=frequency=660:duration=8 {MEDIA}/a1.wav")
    # logo watermark 100x100 PNG
    sh(f"ffmpeg -y -f lavfi -i color=c=red@0.8:size=100x100:duration=1 "
       f"-frames:v 1 {MEDIA}/logo.png")
    # file .srt phụ đề
    with open(f"{MEDIA}/sub.srt", "w", encoding="utf-8") as f:
        f.write("1\n00:00:00,000 --> 00:00:03,000\nXin chào Radio\n\n"
                "2\n00:00:03,000 --> 00:00:08,000\nPhụ đề thử nghiệm\n")

def post_job(fields, timeout=30):
    """fields: list of (name, filename|None, content_bytes)"""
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

def wait_job(jid, timeout=180):
    deadline = time.time() + timeout
    status = {}
    while time.time() < deadline:
        with urllib.request.urlopen(f"{BASE}/api/jobs/{jid}", timeout=15) as r:
            status = json.loads(r.read())
        st = status.get("status")
        if st in ("done", "error", "failed", "completed", "cancelled"):
            return status
        time.sleep(2)
    return status

def verify(jid, child, expect_dur=None):
    pid = child["preset_id"]
    out = f"{MEDIA}/out_{jid[:8]}_{pid}.mp4"
    sh(f"curl -s -m 90 -o {out} {BASE}/api/jobs/{jid}/download/{pid}")
    probe = sh(f"ffprobe -v error -show_entries stream=codec_type,width,height "
               f"-show_entries format=duration -of json {out}")
    try:
        info = json.loads(probe.stdout or "{}")
    except json.JSONDecodeError:
        issues.append(f"[{pid}] output không parse được: {probe.stderr[-200:]}")
        return False
    streams = info.get("streams", [])
    dur = float(info.get("format", {}).get("duration", 0))
    has_v = any(s.get("codec_type") == "video" for s in streams)
    has_a = any(s.get("codec_type") == "audio" for s in streams)
    w = next((s.get("width") for s in streams if s.get("codec_type") == "video"), 0)
    h = next((s.get("height") for s in streams if s.get("codec_type") == "video"), 0)
    ok = has_v and has_a and dur > 5
    if expect_dur and abs(dur - expect_dur) > 1.5:
        ok = False
    results.append(f"[{pid}] {w}x{h} {dur:.1f}s v={has_v} a={has_a} => {'OK' if ok else 'LỖI'}")
    if not ok:
        issues.append(f"output {pid} sai: {w}x{h} {dur:.1f}s v={has_v} a={has_a} (job {jid[:8]})")
    return ok

def read(p):
    with open(p, "rb") as f:
        return f.read()

make_media()

# ==== Kịch bản 1: cơ bản — 2 video + 1 audio, 2 preset, blur, xfade, text ====
fields = [
    ("videos", "v1.mp4", read(f"{MEDIA}/v1.mp4")),
    ("videos", "v2.mp4", read(f"{MEDIA}/v2.mp4")),
    ("audio", "a1.wav", read(f"{MEDIA}/a1.wav")),
    ("options", None, json.dumps({
        "presets": [{"id": "tiktok_9x16"}, {"id": "fb_feed_4x5"}],
        "fit_mode": "blur", "transition": "fade", "xfade_duration": 0.5,
        "audio": {"volume": 100, "fade_out": 1, "fast_mode": False},
        "text": {"content": "Đài PT-TH thử nghiệm", "position": "bottom",
                 "font_size": 42, "color": "#FFFFFF", "enabled": True},
    }, ensure_ascii=False).encode()),
]
try:
    j1 = post_job(fields)
    st = wait_job(j1["job_id"])
    print(f"K1 {j1['job_id'][:8]}: {st.get('status')}")
    if st.get("status") != "done":
        issues.append(f"K1 lỗi: {json.dumps(st, ensure_ascii=False)[:300]}")
    else:
        for c in st.get("children", []):
            verify(j1["job_id"], c, expect_dur=8)
except urllib.error.HTTPError as e:
    issues.append(f"K1 HTTP {e.code}: {e.read().decode()[:300]}")

# ==== Kịch bản 2: phụ đề SRT + watermark logo + nhiều audio ====
fields = [
    ("videos", "v1.mp4", read(f"{MEDIA}/v1.mp4")),
    ("audio", "a1.wav", read(f"{MEDIA}/a1.wav")),
    ("audio", "a1.wav", read(f"{MEDIA}/a1.wav")),
    ("subtitle", "sub.srt", read(f"{MEDIA}/sub.srt")),
    ("logo", "logo.png", read(f"{MEDIA}/logo.png")),
    ("options", None, json.dumps({
        "presets": [{"id": "original"}],
        "fit_mode": "cover", "transition": "none", "xfade_duration": 0,
        "audio": {"volume": 80, "fade_out": 2, "fast_mode": False},
        "subtitle": {"enabled": True, "auto": False, "font_size": 24, "color": "#FFFF00"},
        "watermark": {"text": "@vinhtoday", "position": "top_right", "opacity": 0.8},
    }, ensure_ascii=False).encode()),
]
try:
    j2 = post_job(fields)
    st = wait_job(j2["job_id"])
    print(f"K2 {j2['job_id'][:8]}: {st.get('status')}")
    if st.get("status") != "done":
        issues.append(f"K2 lỗi: {json.dumps(st, ensure_ascii=False)[:300]}")
    else:
        for c in st.get("children", []):
            verify(j2["job_id"], c, expect_dur=16)
except urllib.error.HTTPError as e:
    issues.append(f"K2 HTTP {e.code}: {e.read().decode()[:300]}")

# ==== Kịch bản 3: fast_mode + volume 150% + preset custom ====
fields = [
    ("videos", "v2.mp4", read(f"{MEDIA}/v2.mp4")),
    ("audio", "a1.wav", read(f"{MEDIA}/a1.wav")),
    ("options", None, json.dumps({
        "presets": [{"id": "custom", "custom_width": 720, "custom_height": 720}],
        "fit_mode": "pad", "transition": "none", "xfade_duration": 0,
        "audio": {"volume": 150, "fade_out": 0, "fast_mode": True},
    }, ensure_ascii=False).encode()),
]
try:
    j3 = post_job(fields)
    st = wait_job(j3["job_id"])
    print(f"K3 {j3['job_id'][:8]}: {st.get('status')}")
    if st.get("status") != "done":
        issues.append(f"K3 lỗi: {json.dumps(st, ensure_ascii=False)[:300]}")
    else:
        for c in st.get("children", []):
            verify(j3["job_id"], c, expect_dur=8)
except urllib.error.HTTPError as e:
    issues.append(f"K3 HTTP {e.code}: {e.read().decode()[:300]}")

# ==== Kịch bản 4: input xấu — validate phải trả 400 rõ ràng, không panic ====
bad_cases = [
    ("K4a thiếu audio", [
        ("videos", "v1.mp4", read(f"{MEDIA}/v1.mp4")),
        ("options", None, b'{"presets":[{"id":"tiktok_9x16"}]}')]),
    ("K4b volume 500", [
        ("videos", "v1.mp4", read(f"{MEDIA}/v1.mp4")),
        ("audio", "a1.wav", read(f"{MEDIA}/a1.wav")),
        ("options", None, b'{"presets":[{"id":"tiktok_9x16"}],"audio":{"volume":500}}')]),
    ("K4c video rỗng", [
        ("videos", "v.mp4", b""),
        ("audio", "a1.wav", read(f"{MEDIA}/a1.wav")),
        ("options", None, b'{"presets":[{"id":"tiktok_9x16"}]}')]),
    ("K4d preset không tồn tại", [
        ("videos", "v1.mp4", read(f"{MEDIA}/v1.mp4")),
        ("audio", "a1.wav", read(f"{MEDIA}/a1.wav")),
        ("options", None, b'{"presets":[{"id":"khong_co_preset_nay"}]}')]),
]
for name, flds in bad_cases:
    try:
        r = post_job(flds)
        st = wait_job(r["job_id"], timeout=30)
        # job có thể được nhận nhưng phải lỗi rõ ràng ở giai đoạn probe
        if st.get("status") == "done":
            issues.append(f"{name}: app NHẬN input xấu và vẫn done (cần chặn sớm hơn)")
        else:
            results.append(f"{name}: bị chặn/failed đúng cách ({st.get('status')})")
    except urllib.error.HTTPError as e:
        results.append(f"{name}: HTTP {e.code} chặn đúng (msg: {e.read().decode()[:80]})")
    except Exception as e:
        issues.append(f"{name}: exception lạ {type(e).__name__}: {e}")

print()
print("=== KẾT QUẢ ===")
for r in results:
    print(" ", r)
print()
print(f"=== VẤN ĐỀ: {len(issues)} ===")
for i in issues:
    print(" -", i[:300])
