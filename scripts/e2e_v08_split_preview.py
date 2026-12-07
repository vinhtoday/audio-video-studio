#!/usr/bin/env python3
"""E2E 0.8 — POST /api/split-preview khớp điểm chia của job thật.

Audio 25s có 2 đoạn im lặng (7.5–8.5s và 15.5–16.5s), preset giới hạn 10s.
  1. Gọi /api/split-preview → cuts/silence_snapped/parts.
  2. Chạy job THẬT cùng audio + preset, đọc part.start của các job con.
  3. So từng điểm: |preview - job| ≤ 0.05s.
  4. Thêm: 2 file audio (có trim) → preview vẫn trả parts hợp lệ, mỗi phần ≤ 10s.

Chạy: python3 scripts/e2e_v08_split_preview.py
"""
import json
import os
import shutil
import subprocess
import sys
import time
import urllib.error
import urllib.request
import uuid
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import e2e_lib as L  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
BIN = str(ROOT / "target/release/radio-video-merger") + (".exe" if os.name == "nt" else "")
RUN = ROOT / "e2e_run/v08_split"
PORT = int(os.environ.get("RVM_E2E_V08_PORT", "3210"))
BASE = f"http://127.0.0.1:{PORT}"
MEDIA = RUN / "media"
L.BASE = BASE
L.MEDIA = str(MEDIA)


def multipart(path, fields, timeout=120):
    """fields: list (name, filename|None, bytes)."""
    boundary = "----v08" + uuid.uuid4().hex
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
    req = urllib.request.Request(BASE + path, data=body, method="POST")
    req.add_header("Content-Type", f"multipart/form-data; boundary={boundary}")
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            return json.loads(r.read()), r.status
    except urllib.error.HTTPError as e:
        try:
            return json.loads(e.read()), e.code
        except Exception:
            return {"error": "HTTP error"}, e.code


def make_audio(path, silence_windows):
    """Sine 440Hz, các khoảng `silence_windows` bị bịt tiếng."""
    MEDIA.mkdir(parents=True, exist_ok=True)
    expr = "+".join(f"between(t,{a},{b})" for a, b in silence_windows)
    af = f"volume=enable='{expr}':volume=0" if expr else "anull"
    subprocess.run(
        ["ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "sine=frequency=440:duration=25",
         "-af", af, "-ac", "2", "-ar", "44100", str(path)],
        check=True,
    )
    return path


def start_server():
    shutil.rmtree(RUN, ignore_errors=True)
    (RUN / "data").mkdir(parents=True)
    (RUN / "out").mkdir(parents=True)
    (RUN / "presets_config.json").write_text(json.dumps({
        "presets": {
            "e2e_10s": {
                "name": "E2E 10 giây", "ratio": "9:16", "width": 360, "height": 640,
                "max_duration_sec": 10,
            }
        }
    }), encoding="utf-8")
    env = dict(os.environ, RVM_PORT=str(PORT), RVM_HOST="127.0.0.1",
               RVM_DATA_DIR=str(RUN / "data"))
    env.pop("RVM_WORKSPACE", None)
    log = open(RUN / "server.log", "w")
    proc = subprocess.Popen([BIN], cwd=RUN, env=env, stdout=log, stderr=subprocess.STDOUT,
                            start_new_session=True)
    for _ in range(60):
        time.sleep(0.25)
        try:
            with urllib.request.urlopen(f"{BASE}/api/health", timeout=2) as r:
                if r.status == 200:
                    return proc
        except Exception:
            pass
    proc.kill()
    raise SystemExit("server E2E 0.8 không khởi động được")


def main():
    proc = start_server()
    ok = True
    try:
        L.ensure_media()
        rep = L.Report("0.8 split-preview khớp job thật")
        audio = make_audio(MEDIA / "a25_silences.wav", [(7.5, 8.5), (15.5, 16.5)])
        data = audio.read_bytes()

        # 1) Preview
        prev, code = multipart("/api/split-preview", [
            ("audio", audio.name, data),
            ("max_duration_sec", None, b"10"),
        ])
        rep.check(code == 200, "POST /api/split-preview → 200", f"HTTP {code}: {prev}")
        cuts = prev.get("cuts") or []
        parts = prev.get("parts") or []
        snapped = prev.get("silence_snapped") or []
        rep.check(len(cuts) == 2 and len(parts) == 3, "25s / 10s → 2 điểm cắt, 3 phần", str(prev))
        rep.check(all(abs(p["end"] - p["start"]) <= 10.0 + 0.05 for p in parts), "mọi phần ≤ 10s", str(parts))
        rep.check(len(snapped) == len(cuts) and all(snapped), "cả 2 điểm cắt đều nằm trong đoạn im lặng", str(snapped))

        # 2) Job thật cùng audio + preset, chế độ split
        options = {
            "presets": [{"id": "e2e_10s"}],
            "quality": "fast", "volume": 100, "fade_out": 0,
            "fit_mode": "cover", "encoder": "auto",
            "text": {"enabled": False}, "subtitle": {"enabled": False},
            "watermark": {"enabled": False},
            "split": {"mode": "split"},
        }
        job, jc = L.post_job([
            ("videos", "bg.mp4", (Path(L.MEDIA) / "bg.mp4").read_bytes() if (Path(L.MEDIA) / "bg.mp4").exists() else b""),
            ("audio", audio.name, data),
            ("options", None, json.dumps(options).encode()),
        ])
        rep.check(jc == 200 and "job_id" in job, "tạo job thật (split) → 200", f"HTTP {jc}: {job}")
        st = L.wait_job(job["job_id"], timeout=600)
        rep.check(st.get("status") == "done", "job thật chạy xong", str(st.get("status")) + " " + str(st.get("error")))
        children = [c for c in st.get("children", []) if c.get("part")]
        children.sort(key=lambda c: c["part"]["index"])
        job_cuts = [c["part"]["start"] for c in children[1:]]
        rep.check(len(children) == 3, "job thật chia thành 3 phần", str([(c.get("label"), c.get("part")) for c in children]))
        diffs = [abs(a - b) for a, b in zip(cuts, job_cuts)]
        rep.check(len(diffs) == 2 and all(d <= 0.05 for d in diffs),
                  "điểm preview trùng điểm job thật (≤ 0.05s)", f"preview={cuts} job={job_cuts} lệch={diffs}")

        # 3) Nhiều file audio + trim → preview vẫn hợp lệ
        a1 = make_audio(MEDIA / "a25_1.wav", [(7.5, 8.5)])
        a2 = make_audio(MEDIA / "a25_2.wav", [])
        prev2, code2 = multipart("/api/split-preview", [
            ("audio", a1.name, a1.read_bytes()),
            ("audio", a2.name, a2.read_bytes()),
            ("max_duration_sec", None, b"10"),
            ("audio_trim", None, json.dumps([{"index": 0, "start": 2, "end": 20}]).encode()),
        ])
        rep.check(code2 == 200 and len(prev2.get("parts") or []) >= 3,
                  "2 file audio + trim → preview hợp lệ", f"HTTP {code2}: {prev2}")
        rep.check(all(abs(p["end"] - p["start"]) <= 10.0 + 0.05 for p in prev2.get("parts", [])),
                  "mọi phần (2 file + trim) ≤ 10s", str(prev2.get("parts")))
        ok = rep.summary()
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            proc.kill()
    return ok


if __name__ == "__main__":
    sys.exit(0 if main() else 1)
