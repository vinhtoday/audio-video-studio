#!/usr/bin/env python3
"""E2E phụ đề tự động (ASR) trong job: audio có lời nói tiếng Việt → job với
subtitle.auto=true → output phải có phụ đề burn-in.

- Mẫu giọng nói: `speech_vi.wav` trong thư mục media legacy (đổi bằng
  RVM_E2E_SPEECH); chưa có thì sinh bằng `z-ai tts`. Không có mẫu và không sinh
  được → BỎ QUA kèm lý do (không tính là fail).
- Engine: mặc định local (cần `whisper-cli` trong PATH, model tiny tự tải);
  máy không có `whisper-cli` → engine online (`asr_engine: "online"`, cần CLI
  `z-ai`). Không có cả hai → BỎ QUA.
- Kiểm burn-in bằng HIỆU hai bản render cùng input (có phụ đề / không phụ đề):
  ở dải dưới khung phải có nhiều pixel khác biệt rõ (chữ), còn phần trên khung
  gần như trùng nhau — khác biệt đúng là do chữ phụ đề, không phải do nền.
"""
import json
import os
import shutil
import subprocess
import sys
import time

import numpy as np
import requests

BASE = os.environ.get("RVM_E2E_BASE", "http://127.0.0.1:3000")
MEDIA = os.environ.get("RVM_E2E_MEDIA_LEGACY", os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "e2e_media", "legacy"))

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import e2e_lib as _lib  # noqa: E402

_lib.ensure_legacy_media()  # bộ media legacy (clip1.mp4, radio8s.mp3…)
if not _lib.ensure_server(BASE):
    raise SystemExit("server không chạy được — xem e2e_run/server-<cổng>/server.log")

SPEECH = os.environ.get("RVM_E2E_SPEECH", os.path.join(MEDIA, "speech_vi.wav"))
SPEECH_TEXT = ("Xin chào quý vị và các bạn, chào mừng đến với chương trình Radio Đêm. "
               "Hôm nay chúng ta cùng nghe những câu chuyện thú vị và những bản nhạc hay nhất.")
OUT = os.path.join(MEDIA, "out")
os.makedirs(OUT, exist_ok=True)


def options(with_subs, engine):
    """Cùng input, chỉ khác phụ đề: phụ đề tự động (engine chọn) hoặc không phụ đề (bản đối chứng)."""
    return {
        "volume": 100, "fade_out": 0, "fast_mode": False, "fit_mode": "cover",
        "xfade_duration": 0, "xfade_transition": "fade",
        "presets": [{"id": "x_16x9"}],
        "text": {"enabled": False}, "watermark": {"enabled": False},
        "subtitle": {"enabled": with_subs, "auto": True, "font_size": 28, "color": "#FFFFFF",
                     "font": {"kind": "default"}, "asr_engine": engine, "asr_lang": "vi"},
    }


def render(opts, out_name):
    """Tạo job → chờ → stream output x_16x9 ra file. Trả (trạng thái, đường dẫn|None)."""
    with open(f"{MEDIA}/clip1.mp4", "rb") as v, open(SPEECH, "rb") as a:
        r = requests.post(f"{BASE}/api/jobs",
                          files=[("videos", ("clip1.mp4", v)), ("audio", (os.path.basename(SPEECH), a))],
                          data={"options": json.dumps(opts)}, timeout=120)
    r.raise_for_status()
    job = r.json()["job_id"]
    t0 = time.time()
    d = {}
    while time.time() - t0 < 900:
        d = requests.get(f"{BASE}/api/jobs/{job}", timeout=10).json()
        if d["status"] in ("done", "error", "cancelled"):
            break
        time.sleep(1)
    path = os.path.join(OUT, out_name)
    if d.get("status") != "done":
        return d, None
    r = requests.get(f"{BASE}/api/jobs/{job}/stream/x_16x9", timeout=120)
    r.raise_for_status()
    with open(path, "wb") as f:
        f.write(r.content)
    return d, path


def probe(path):
    out = subprocess.run(["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries",
                          "stream=width,height:format=duration", "-of", "json", path],
                         capture_output=True, text=True, check=True).stdout
    info = json.loads(out)
    return int(info["streams"][0]["width"]), int(info["streams"][0]["height"]), float(info["format"]["duration"])


def gray_frame(path, w, h, sec):
    raw = subprocess.run(["ffmpeg", "-v", "error", "-ss", f"{sec:.2f}", "-i", path, "-frames:v", "1",
                          "-vf", "format=gray", "-f", "rawvideo", "-"], capture_output=True, check=True).stdout
    return np.frombuffer(raw[: w * h], dtype=np.uint8).reshape(h, w)


def diffs(a, b):
    """Tỉ lệ pixel lệch quá 40 mức xám: (dải dưới 22% khung — nơi có phụ đề, phần trên 60% khung)."""
    cut = int(a.shape[0] * 0.78)
    d = np.abs(a.astype(np.int16) - b.astype(np.int16)) > 40
    return float(d[cut:].mean()), float(d[: int(a.shape[0] * 0.6)].mean())


def skip(why):
    print(f"KẾT QUẢ: BỎ QUA — {why}")
    sys.exit(0)


def fail(why):
    print(f"KẾT QUẢ: FAIL — {why}")
    sys.exit(1)


# 1. Mẫu giọng nói: dùng file có sẵn, không thì sinh bằng TTS.
if not os.path.exists(SPEECH):
    zai = shutil.which("z-ai")
    if not zai:
        skip(f"chưa có mẫu giọng nói {SPEECH} và máy không có `z-ai` để sinh — "
             "đặt RVM_E2E_SPEECH chỉ một file WAV có lời nói rồi chạy lại")
    print("sinh mẫu giọng nói bằng z-ai tts…")
    r = subprocess.run([zai, "tts", "--input", SPEECH_TEXT, "--output", SPEECH, "--format", "wav"],
                       capture_output=True, text=True, timeout=180)
    if r.returncode != 0 or not os.path.exists(SPEECH):
        skip(f"z-ai tts không sinh được mẫu ({(r.stderr or r.stdout).strip()[-200:]}) — "
             "đặt RVM_E2E_SPEECH chỉ file WAV có lời nói")

# 2. Chọn engine ASR: local khi máy có whisper-cli, không thì online.
if shutil.which("whisper-cli"):
    engine = "local"
elif shutil.which("z-ai"):
    engine = "online"
else:
    skip("máy không có `whisper-cli` (engine local) lẫn `z-ai` (engine online) — không chạy được ASR")
print("engine ASR:", engine)

# 3. Hai bản render cùng input: đối chứng (không phụ đề) và phụ đề tự động.
d0, ctrl = render(options(False, engine), "autosub_control.mp4")
if ctrl is None:
    fail(f"job đối chứng (không phụ đề) không xong: {d0.get('error')}")
d1, auto = render(options(True, engine), "autosub_auto.mp4")
if auto is None:
    fail(f"job phụ đề tự động (engine {engine}) không xong: {d1.get('error')}")

# 4. So khung: chữ phụ đề phải làm dải dưới khác biệt rõ, phần trên gần như trùng.
w, h, dur = probe(auto)
rows = []
for frac in (0.35, 0.55, 0.75):
    low, up = diffs(gray_frame(auto, w, h, dur * frac), gray_frame(ctrl, w, h, dur * frac))
    rows.append((low, up))
    print(f"  khung {dur * frac:.1f}/{dur:.1f}s — lệch dải dưới {low:.4f}, phần trên {up:.4f}")
if any(low > 0.01 and low > 10 * up + 0.001 for low, up in rows):
    print(f"KẾT QUẢ: PASS — phụ đề tự động (engine {engine}) đã burn vào video")
    sys.exit(0)
fail("không thấy chữ phụ đề khác biệt so với bản không phụ đề")
