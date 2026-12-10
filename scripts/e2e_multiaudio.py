#!/usr/bin/env python3
"""E2E: N audio (2 file) → 1 preset → done; stream Range; library có file;
đổi 'radio'→'audio' không còn trong UI (check sau)."""
import os
import tempfile
import json, sys, time, requests

BASE = os.environ.get("RVM_E2E_BASE", "http://127.0.0.1:3000")
MEDIA = os.environ.get("RVM_E2E_MEDIA_LEGACY", os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "e2e_media", "legacy"))

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import e2e_lib as _lib  # noqa: E402

_lib.ensure_legacy_media()  # bộ media legacy (clip1.mp4, radio8s.mp3…)
if not _lib.ensure_server(BASE):
    raise SystemExit("server không chạy được — xem e2e_run/server-<cổng>/server.log")

OPTS = {
    "volume": 100, "fade_out": 0, "fast_mode": False, "fit_mode": "cover",
    "xfade_duration": 0, "xfade_transition": "fade",
    "presets": [{"id": "tiktok_9x16"}],
    "text": {"enabled": False, "content": "", "font": {"kind": "default"}, "size_px": 42,
             "color": "#FFFFFF", "border_w": 3, "border_color": "#000000",
             "position": "bottom", "start_sec": None, "end_sec": None},
    "subtitle": {"enabled": False, "font_size": 28, "color": "#FFFFFF", "font": {"kind": "default"}},
    "watermark": {"enabled": False, "kind": "text", "channel_name": "", "font": {"kind": "default"},
                  "size_px": 36, "color": "#FFFFFF", "border_w": 2, "border_color": "#000000",
                  "shadow": False, "opacity_pct": 70, "margin_px": 24, "position": "bottom_right",
                  "logo_scale_pct": 18, "moving": False, "move_every_sec": 5},
}

def wait_done(job, timeout=180):
    t0 = time.time()
    while time.time() - t0 < timeout:
        d = requests.get(f"{BASE}/api/jobs/{job}", timeout=10).json()
        if d["status"] in ("done", "error", "cancelled"):
            return d
        time.sleep(0.5)
    raise TimeoutError(job)

fails = []
def check(name, ok, detail=""):
    print(f"{'✓' if ok else '✗'} {name} {detail}")
    if not ok:
        fails.append(name)

# 1. submit với 2 audio
files = [("videos", ("clip1.mp4", open(f"{MEDIA}/clip1.mp4", "rb"))),
         ("audio", ("radio8s.mp3", open(f"{MEDIA}/radio8s.mp3", "rb"))),
         ("audio", ("radio60s.mp3", open(f"{MEDIA}/radio60s.mp3", "rb")))]
r = requests.post(f"{BASE}/api/jobs", files=files,
                  data={"options": json.dumps(OPTS)}, timeout=60)
r.raise_for_status()
job = r.json()["job_id"]
print("job:", job)

d = wait_done(job)
check("job 2-audio done", d["status"] == "done", d.get("error") or "")

# 2. duration output ≈ 68s (8+60)
url = f"{BASE}/api/jobs/{job}/stream/tiktok_9x16"
r = requests.get(url, timeout=30)
check("stream 200", r.status_code == 200)
import subprocess
with open(os.path.join(tempfile.gettempdir(), "streamed.mp4"), "wb") as f:
    f.write(r.content)
dur = subprocess.run(["ffprobe", "-v", "error", "-show_entries", "format=duration",
                      "-of", "csv=p=0", os.path.join(tempfile.gettempdir(), "streamed.mp4")], capture_output=True, text=True).stdout.strip()
check("duration ~68s (8+60 ghép nối)", 65 <= float(dur) <= 72, f"thực tế {dur}s")

# 3. Range request
r2 = requests.get(url, headers={"Range": "bytes=0-1023"}, timeout=30)
check("Range 206", r2.status_code == 206)
check("Range content-range", r2.headers.get("Content-Range", "").startswith("bytes 0-1023/"))
check("Range length 1024", len(r2.content) == 1024, f"len={len(r2.content)}")
r3 = requests.get(url, headers={"Range": "bytes=1000-"}, timeout=30)
check("Range mở end 206", r3.status_code == 206)

# 4. library — kiểm theo job_id (kho có thể chứa output của các test khác)
lib = requests.get(f"{BASE}/api/library", timeout=10).json()
items = [i for i in lib["items"] if i["job_id"] == job]
check("library có item của job này", len(items) == 1, f"job items={len(items)}")
item = items[0]
check("library preset đúng", item["preset_id"] == "tiktok_9x16", item["preset_id"])
rs = requests.get(f"{BASE}{item['url_stream']}", timeout=30)
check("library stream 200", rs.status_code == 200)
rdl = requests.get(f"{BASE}{item['url_download']}", timeout=30)
check("library download attachment", "attachment" in rdl.headers.get("Content-Disposition", ""))

# 5. xoá file library của job này
rd = requests.delete(f"{BASE}/api/library/{item['job_id']}/{item['preset_id']}?file={item['file']}", timeout=10)
check("library delete", rd.status_code == 200)
lib2 = requests.get(f"{BASE}/api/library", timeout=10).json()
check("library hết item của job sau xoá", not [i for i in lib2["items"] if i["job_id"] == job])

print()
print("KẾT QUẢ:", "PASS" if not fails else f"FAIL: {fails}")
sys.exit(0 if not fails else 1)
