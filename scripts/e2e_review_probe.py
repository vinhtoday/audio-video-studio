#!/usr/bin/env python3
"""E2E REVIEW PROBE — nghiệm thu các fix từ đợt review sâu (0.9.1+).

 A. Color validation (bảo mật filtergraph): màu lạ — chứa dấu , : có thể
    chấm dứt filter và chèn filter mới — bị chặn 400 ở POST /api/jobs
    (text / subtitle / watermark / thumbnail / visualizer) và ở
    PUT /api/templates; màu hex hợp lệ thì job vẫn chạy xong.
 B. Resume nhiều tầng: huỷ → Tiếp tục → HUỶ GIỮA CHỪNG LẦN NỮA → Tiếp tục
    (kịch bản bug cũ: manifest dựng lại mất cờ done → render lại phần xong).
    parts.json phải không bao giờ giảm số phần done; job cuối đủ 5 phần,
    zip đúng 5 entry duy nhất, kho không có bản " (2)".
 C. upload_guard: POST /api/jobs với Content-Length 9 GB (> trần 8 GB) →
    413 payload_too_large NGAY (không stream 9 GB), server còn sống.

Chạy: python3 scripts/e2e_review_probe.py
"""
import io
import json
import os
import shutil
import socket
import subprocess
import sys
import time
import urllib.error
import urllib.request
import uuid
import zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BIN = f"{ROOT}/target/release/radio-video-merger"
RUN = f"{ROOT}/e2e_run/review_probe"
os.makedirs(RUN, exist_ok=True)
MEDIA = os.environ.get("RVM_E2E_MEDIA", os.path.join(ROOT, "e2e_media"))
PORT = int(os.environ.get("RVM_E2E_PORT", "3220"))
BASE = f"http://127.0.0.1:{PORT}"
DATA = f"{RUN}/data"
VIDEO = f"{MEDIA}/v1.mp4"
AUDIO_95 = f"{RUN}/probe_95s.wav"

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from e2e_lib import Report  # noqa: E402

rep = Report("REVIEW PROBE: màu hợp lệ, resume nhiều tầng, upload_guard")


def start_server():
    shutil.rmtree(DATA, ignore_errors=True)
    os.makedirs(DATA, exist_ok=True)
    env = dict(os.environ, RVM_PORT=str(PORT), RVM_HOST="127.0.0.1",
               RVM_DATA_DIR=DATA, RVM_NO_OPEN="1", RVM_PART_PARALLEL="1")
    log = open(f"{RUN}/server.log", "w")
    proc = subprocess.Popen([BIN], cwd=RUN, env=env, stdout=log, stderr=subprocess.STDOUT,
                            start_new_session=True)
    for _ in range(80):
        time.sleep(0.25)
        try:
            with urllib.request.urlopen(f"{BASE}/api/health", timeout=2) as r:
                if r.status == 200:
                    return proc
        except Exception:
            pass
    proc.kill()
    raise SystemExit("server không khởi động được; xem server.log")


def stop_server(proc):
    proc.terminate()
    try:
        proc.wait(timeout=15)
    except subprocess.TimeoutExpired:
        proc.kill()
        proc.wait()


def req(method, path, data=None, headers=None, raw=False, timeout=300):
    r = urllib.request.Request(BASE + path, data=data, method=method)
    for k, v in (headers or {}).items():
        r.add_header(k, v)
    try:
        with urllib.request.urlopen(r, timeout=timeout) as resp:
            body = resp.read()
            return resp.status, resp.headers, (body if raw else json.loads(body) if body else {})
    except urllib.error.HTTPError as e:
        body = e.read()
        if raw:
            return e.code, e.headers, body
        try:
            return e.code, e.headers, json.loads(body)
        except Exception:
            return e.code, e.headers, {"error": body[:300].decode("utf-8", "replace")}


def post_job(opts, audio, timeout=300):
    b = "----" + uuid.uuid4().hex
    body = b""

    def field(name, value):
        nonlocal body
        body += f"--{b}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n".encode() + value + b"\r\n"

    def file(name, fname, content):
        nonlocal body
        body += f"--{b}\r\nContent-Disposition: form-data; name=\"{name}\"; filename=\"{fname}\"\r\n".encode()
        body += b"Content-Type: application/octet-stream\r\n\r\n" + content + b"\r\n"

    with open(VIDEO, "rb") as f:
        file("videos", "v1.mp4", f.read())
    with open(audio, "rb") as f:
        file("audio", os.path.basename(audio), f.read())
    field("options", json.dumps(opts, ensure_ascii=False).encode("utf-8"))
    body += f"--{b}--\r\n".encode()
    r = urllib.request.Request(BASE + "/api/jobs", data=body, method="POST")
    r.add_header("Content-Type", f"multipart/form-data; boundary={b}")
    try:
        with urllib.request.urlopen(r, timeout=timeout) as resp:
            return resp.status, json.loads(resp.read())
    except urllib.error.HTTPError as e:
        return e.code, json.loads(e.read() or b"{}")


def wait_job(jid, timeout=600):
    deadline = time.time() + timeout
    status = {}
    while time.time() < deadline:
        _, _, status = req("GET", f"/api/jobs/{jid}", timeout=30)
        if status.get("status") in ("done", "error", "cancelled"):
            return status
        time.sleep(0.4)
    return status


def wait_done_count(jid, want, timeout=600):
    """Chờ job có ≥ `want` job con done (đang chạy). Trả số done hiện có."""
    deadline = time.time() + timeout
    best = 0
    while time.time() < deadline:
        _, _, s = req("GET", f"/api/jobs/{jid}", timeout=30)
        if s.get("status") in ("done", "error", "cancelled"):
            return sum(1 for c in s.get("children", []) if c.get("status") == "done"), True
        best = sum(1 for c in s.get("children", []) if c.get("status") == "done")
        if best >= want:
            return best, False
        time.sleep(0.3)
    return best, False


def parts_json_done(jid):
    for root, _, files in os.walk(DATA):
        if "parts.json" in files and jid in root:
            with open(os.path.join(root, "parts.json"), encoding="utf-8") as f:
                m = json.load(f)
            return [p["key"] for p in m.get("parts", []) if p.get("done")]
    return []


def duration(path):
    r = subprocess.run(["ffprobe", "-v", "error", "-show_entries", "format=duration",
                        "-of", "csv=p=0", path], capture_output=True, text=True)
    return float(r.stdout.strip())


def make_95s():
    if not os.path.exists(AUDIO_95):
        subprocess.run(
            ["ffmpeg", "-y", "-v", "error", "-f", "lavfi",
             "-i", "sine=frequency=440:sample_rate=44100:duration=95",
             "-c:a", "pcm_s16le", AUDIO_95], check=True)
    return AUDIO_95


def main():
    if not os.path.exists(VIDEO):
        raise SystemExit(f"thiếu media {VIDEO} — chạy ensure_server/make_media trước")
    make_95s()
    proc = start_server()
    issues = []
    try:
        # ================= A. màu hợp lệ — chặn filtergraph =================
        print("\n[A] Color validation")
        vectors = [
            ("text.color",
             {"presets": [{"id": "original"}], "quality": "fast", "volume": 100, "fade_out": 0,
              "text": {"enabled": True, "content": "X", "color": "red,drawtext=textfile=/etc/passwd"}}),
            ("subtitle.color",
             {"presets": [{"id": "original"}], "quality": "fast", "volume": 100, "fade_out": 0,
              "subtitle": {"enabled": True, "color": "blue:fontsize=50"}}),
            ("watermark.color",
             {"presets": [{"id": "original"}], "quality": "fast", "volume": 100, "fade_out": 0,
              "watermark": {"enabled": True, "kind": "text", "channel_name": "@x",
                            "color": "white:x=y"}}),
            ("thumbnail.color",
             {"presets": [{"id": "original"}], "quality": "fast", "volume": 100, "fade_out": 0,
              "thumbnail": {"enabled": True, "color": "#GGGGGG", "outline_color": "#FFFFFF"}}),
            ("visuals.visualizer_color",
             {"presets": [{"id": "original"}], "quality": "fast", "volume": 100, "fade_out": 0,
              "visuals": {"visualizer": "wave", "visualizer_color": "red,format=yuv420p"}}),
        ]
        for name, opts in vectors:
            st, d = post_job(opts, f"{MEDIA}/a1.wav")
            ok = st == 400 and "hex" in json.dumps(d, ensure_ascii=False)
            rep.check(ok, f"A: {name} lạ → 400 + nhắc hex", f"HTTP {st} {json.dumps(d, ensure_ascii=False)[:140]}")
            if not ok:
                issues.append(name)

        # Template kênh cũng chặn màu lạ (render về sau không chui được).
        tpl = {"version": 1, "name": "Probe Màu", "options": vectors[0][1]}
        st, _, d = req("PUT", "/api/templates/probe-mau", data=json.dumps(tpl, ensure_ascii=False).encode(),
                       headers={"Content-Type": "application/json"})
        rep.check(st == 400 and "hex" in json.dumps(d, ensure_ascii=False),
                  "A: PUT /api/templates với màu lạ → 400", f"HTTP {st} {json.dumps(d, ensure_ascii=False)[:140]}")

        # Màu hex hợp lệ: job vẫn chạy xong bình thường.
        st, j = post_job({**vectors[0][1],
                         "text": {"enabled": True, "content": "OK", "color": "#FF00AA",
                                  "border_color": "#FFFFFF"}},
                        f"{MEDIA}/a1.wav")
        s = wait_job(j.get("job_id", ""))
        rep.check(st == 200 and s.get("status") == "done",
                  "A: màu hex hợp lệ → job chạy xong", f"HTTP {st} status={s.get('status')}")

        # ================= B. resume nhiều tầng =================
        print("\n[B] Resume nhiều tầng (huỷ → tiếp tục → huỷ → tiếp tục)")
        # TikTok giới hạn tuỳ chỉnh 20s + audio 95s → 5 phần.
        req("PUT", "/api/preset-limits",
            data=json.dumps({"tiktok_9x16": {"custom_sec": 20}}).encode(),
            headers={"Content-Type": "application/json"})
        opts = {"presets": [{"id": "tiktok_9x16"}], "quality": "fast", "volume": 100, "fade_out": 0,
                "split": {"mode": "split"}}
        st, j = post_job(opts, AUDIO_95)
        jid = j.get("job_id", "")
        rep.check(st == 200 and bool(jid), "B: tạo job chia 5 phần", f"HTTP {st} {jid[:8]}…")

        # Lần 1: chờ ≥ 1 phần xong rồi huỷ.
        n1, ket_thuc = wait_done_count(jid, 1, timeout=180)
        _, _, _ = req("POST", f"/api/jobs/{jid}/cancel", data=b"", timeout=60)
        s1 = wait_job(jid)
        d1 = parts_json_done(jid)
        rep.check(not ket_thuc and len(d1) >= 1, "B: huỷ lần 1 khi ≥ 1 phần xong (parts.json ghi đúng)",
                  f"done={len(d1)} job_status={s1.get('status')}")

        # Lần 2: Tiếp tục, chờ thêm ≥ 2 phần xong rồi huỷ NGAY giữa chừng.
        st, _ = req("POST", f"/api/jobs/{jid}/resume", data=b"", timeout=60)
        n2, ket_thuc = wait_done_count(jid, len(d1) + 2, timeout=180)
        req("POST", f"/api/jobs/{jid}/cancel", data=b"", timeout=60)
        s2 = wait_job(jid)
        d2 = parts_json_done(jid)
        rep.check(len(d2) >= len(d1) and set(d1) <= set(d2),
                  "B: huỷ giữa chừng lần 2 — parts.json KHÔNG mất phần done cũ (manifest tái dùng)",
                  f"lần1={len(d1)} lần2={len(d2)} (trùng {len(set(d1) & set(d2))})")

        # Lần 3: Tiếp tục nốt → đủ 5 phần, zip 5 entry duy nhất.
        st, _ = req("POST", f"/api/jobs/{jid}/resume", data=b"", timeout=60)
        s3 = wait_job(jid, timeout=300)
        d3 = parts_json_done(jid)
        rep.check(s3.get("status") == "done" and len(d3) == 5,
                  "B: Tiếp tục lần 3 → đủ 5 phần, job done",
                  f"status={s3.get('status')} done={len(d3)}")

        st, hdrs, body = req("GET", f"/api/jobs/{jid}/download", raw=True, timeout=120)
        zpath = f"{RUN}/out.zip"
        with open(zpath, "wb") as f:
            f.write(body)
        with zipfile.ZipFile(zpath) as z:
            names = z.namelist()
            rep.check(st == 200 and len(names) == 5 and len(set(names)) == 5
                      and z.testzip() is None,
                      "B: zip 5 entry duy nhất, testzip sạch", f"{names}")

        # Kho: đúng 5 file video của job (không có bản " (2)" từ render lại).
        lib_dir = os.path.join(DATA, "library", jid)
        vids = [f for f in os.listdir(lib_dir) if f.endswith(".mp4")] if os.path.isdir(lib_dir) else []
        rep.check(len(vids) == 5 and not any(" (2)" in v for v in vids),
                  "B: kho đúng 5 file, không bản trùng '(2)'", f"{sorted(vids)}")

        # Tổng thời lượng ≈ 95s.
        total = sum(duration(os.path.join(lib_dir, v)) for v in vids)
        rep.check(abs(total - 95) <= 3.0, "B: tổng 5 phần ≈ 95s", f"{total:.1f}s")

        # ================= C. upload_guard =================
        print("\n[C] upload_guard — chặn sớm qua Content-Length")
        # 9 GB > trần 8 GB (RVM_MAX_UPLOAD_GB mặc định 8) → 413 NGAY.
        length = 9 * 1024 * 1024 * 1024
        raw = (f"POST /api/jobs HTTP/1.1\r\nHost: 127.0.0.1:{PORT}\r\n"
               f"Content-Type: multipart/form-data; boundary=rvmprobe\r\n"
               f"Content-Length: {length}\r\nConnection: close\r\n\r\n").encode()
        t0 = time.time()
        s = socket.create_connection(("127.0.0.1", PORT), timeout=10)
        s.sendall(raw)
        resp = s.recv(4096).decode("utf-8", "replace")
        s.close()
        elapsed = time.time() - t0
        code = resp.split(" ")[1] if " " in resp else "?"
        rep.check(code == "413" and elapsed < 5,
                  "C: Content-Length 9 GB → 413 tức thì (không stream)", f"code={code} {elapsed:.1f}s")
        st, _, h = req("GET", "/api/health")
        rep.check(st == 200, "C: server còn sống sau khi chặn", f"HTTP {st}")
    finally:
        stop_server(proc)
    rep.summary()


if __name__ == "__main__":
    main()
