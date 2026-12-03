#!/usr/bin/env python3
"""Nghiệm thu C3 (E2E backend) — preview 10 giây + encoder phần cứng + fallback.

Server riêng (cổng 3213, data dir riêng) — KHÔNG đụng kho của app chính.

 GĐ 1 (máy không GPU): /api/encoders chỉ có libx264 (ffmpeg -encoders có liệt kê
   nvenc/qsv nhưng thử 1 khung thật thất bại). Bản xem thử start_sec=5 với audio 30s →
   file ≤ 10.2s, khung dài nhất ≤ 540, có tiếng; không xuất hiện trong /api/library;
   start_sec=25 (chạm cuối bài) → vẫn ≤ 10.2s; start_sec sai / chỉ audio_only / thiếu
   video → 400; DELETE /api/jobs/{id} → 404 sau đó.
 GĐ 2 (giả GPU RVM_FAKE_GPU_ENCODERS=h264_nvenc): /api/encoders có libx264 + h264_nvenc,
   auto = h264_nvenc; job xuất với encoder "auto" → GPU lỗi → tự thử lại libx264, job
   XONG kèm ghi chú cảnh báo (không báo lỗi).

Chạy: python3 scripts/e2e_c3.py
"""
import json
import os
import subprocess
import sys
import time
import urllib.error
import urllib.request
import uuid

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))  # thư mục gốc repo (chứa Cargo.toml)
BIN = f"{ROOT}/target/release/radio-video-merger"
RUN = f"{ROOT}/e2e_run/c3"
os.makedirs(RUN, exist_ok=True)
PORT = int(os.environ.get("RVM_E2E_C3_PORT", "3213"))
BASE = f"http://127.0.0.1:{PORT}"
DATA, OUT = f"{RUN}/data", f"{RUN}/out"
MEDIA = os.environ.get("RVM_E2E_MEDIA", os.path.join(ROOT, "e2e_media"))
if not os.path.exists(f"{MEDIA}/v1.mp4"):  # tự sinh media test khi thiếu (cần ffmpeg)
    import sys as _sys
    _sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    from e2e_lib import ensure_media as _ensure_media
    _ensure_media()
VIDEO, AUDIO30, AUDIO6 = f"{MEDIA}/v1.mp4", f"{MEDIA}/a30s.wav", f"{MEDIA}/a6.wav"


class Report:
    def __init__(self, title):
        self.title, self.rows = title, []

    def check(self, ok, label, detail=""):
        self.rows.append((bool(ok), label, detail))
        print(("  ✓ " if ok else "  ✗ ") + label + (f" — {detail}" if detail else ""), flush=True)
        return bool(ok)

    def summary(self):
        bad = [r for r in self.rows if not r[0]]
        print(f"\n=== {self.title}: {len(self.rows) - len(bad)}/{len(self.rows)} PASS ===")
        for _, label, detail in bad:
            print("  ✗", label, "—", detail)
        return len(bad) == 0


R = Report("C3 — preview 10 giây + encoder")
server = None
log = open(f"{RUN}/server.log", "w" if os.path.isdir(RUN) else "w")


def start_server(env_extra):
    global server
    stop_server()
    env = dict(os.environ, RVM_DATA_DIR=DATA, RVM_PORT=str(PORT), **env_extra)
    server = subprocess.Popen([BIN], env=env, stdout=log, stderr=subprocess.STDOUT)
    for _ in range(40):
        time.sleep(0.5)
        try:
            if req("GET", "/api/presets")[0] == 200:
                return True
        except Exception:
            pass
    return False


def stop_server():
    global server
    if server:
        server.terminate()
        try:
            server.wait(10)
        except Exception:
            server.kill()
        server = None


def req(method, path, body=None, headers=None, raw=False):
    h = dict(headers or {})
    data = body
    if isinstance(body, (dict, list)):
        data = json.dumps(body).encode()
        h["Content-Type"] = "application/json"
    r = urllib.request.Request(BASE + path, data=data, method=method, headers=h)
    try:
        with urllib.request.urlopen(r, timeout=60) as resp:
            payload = resp.read()
            return resp.status, (payload if raw else json.loads(payload or b"null"))
    except urllib.error.HTTPError as e:
        payload = e.read()
        try:
            return e.code, (payload if raw else json.loads(payload or b"null"))
        except Exception:
            return e.code, payload.decode("utf-8", "replace")


def multipart(fields, files):
    b = uuid.uuid4().hex
    out = bytearray()
    for k, v in fields:
        out += f"--{b}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n".encode()
    for k, path, fname in files:
        out += f"--{b}\r\nContent-Disposition: form-data; name=\"{k}\"; filename=\"{fname}\"\r\nContent-Type: application/octet-stream\r\n\r\n".encode()
        with open(path, "rb") as f:
            out += f.read()
        out += b"\r\n"
    out += f"--{b}--\r\n".encode()
    return bytes(out), {"Content-Type": f"multipart/form-data; boundary={b}"}


def post_job(path, options, videos, audios, extra=()):
    body, h = multipart([("options", json.dumps(options)), *extra], [("videos", v, os.path.basename(v)) for v in videos] + [("audio", a, os.path.basename(a)) for a in audios])
    return req("POST", path, body, h)


def wait_job(jid, limit=240):
    t0 = time.time()
    last = None
    while time.time() - t0 < limit:
        st, d = req("GET", f"/api/jobs/{jid}")
        last = d
        if st == 200 and d.get("status") in ("done", "error", "cancelled"):
            return d
        time.sleep(1)
    return last or {}


def probe(path):
    r = subprocess.run(["ffprobe", "-v", "error", "-show_entries",
                        "stream=codec_type,codec_name,width,height:format=duration", "-of", "json", path],
                       capture_output=True, text=True)
    return json.loads(r.stdout or "{}")


def main():
    os.makedirs(DATA, exist_ok=True)
    os.makedirs(OUT, exist_ok=True)
    ok = True
    print("\n— GĐ 1: máy không GPU —")
    if not R.check(start_server({}), "server GĐ 1 khởi động"):
        return False
    st, enc = req("GET", "/api/encoders")
    ids = [e["id"] for e in enc.get("available", [])]
    ok &= R.check(st == 200 and ids == ["libx264"], "/api/encoders chỉ có libx264", str(enc))
    ok &= R.check(enc.get("auto") == "libx264", "auto → libx264", str(enc.get("auto")))

    opts = {"presets": [{"id": "tiktok_9x16"}], "quality": "fast", "volume": 100, "fade_out": 2,
            "fit_mode": "cover", "visuals": {"progress_bar": True, "progress_color": "#39FF14"},
            "encoder": "auto"}
    st0, lib0 = req("GET", "/api/library")
    t0 = time.time()
    st, r = post_job("/api/preview", opts, [VIDEO], [AUDIO30], [("start_sec", "5"), ("preset", "tiktok_9x16")])
    ok &= R.check(st == 200 and r.get("job_id"), "POST /api/preview → {job_id}", f"HTTP {st} {r}")
    if st != 200:
        return False
    jid = r["job_id"]
    j = wait_job(jid)
    ok &= R.check(j.get("status") == "done", "job bản xem thử XONG", f"{j.get('status')} {j.get('error')} ({time.time() - t0:.1f}s)")
    ok &= R.check(j.get("preview") is True and j.get("encoder") == "libx264", "job đánh dấu preview + encoder libx264", f"preview={j.get('preview')} encoder={j.get('encoder')}")
    ch = (j.get("children") or [{}])[0]
    key = ch.get("key") or ch.get("preset_id")
    st, data = req("GET", f"/api/jobs/{jid}/download/{key}", raw=True)
    p = f"{OUT}/preview_5s.mp4"
    if st == 200:
        open(p, "wb").write(data)
    pr = probe(p) if st == 200 else {}
    dur = float(pr.get("format", {}).get("duration", 0))
    vs = next((s for s in pr.get("streams", []) if s.get("codec_type") == "video"), {})
    au = next((s for s in pr.get("streams", []) if s.get("codec_type") == "audio"), {})
    ok &= R.check(st == 200 and 9.5 <= dur <= 10.2, "file ≤ 10.2 giây", f"HTTP {st} duration={dur:.3f}")
    ok &= R.check(max(vs.get("width", 0), vs.get("height", 0)) <= 540 and vs.get("width", 0) > 0, "cạnh dài ≤ 540", f"{vs.get('width')}x{vs.get('height')}")
    ok &= R.check(bool(au), "có stream audio", au.get("codec_name"))
    ok &= R.check("Bản xem thử" in (ch.get("label") or ""), "nhãn job con 'Bản xem thử'", ch.get("label"))
    st1, lib1 = req("GET", "/api/library")
    names = json.dumps(lib1, ensure_ascii=False)
    ok &= R.check("xem_thu" not in names and jid not in names and len(lib1.get("items", lib1.get("files", []))) == len(lib0.get("items", lib0.get("files", []))), "không xuất hiện trong /api/library", f"{len(lib0.get('items', lib0.get('files', [])))} → {len(lib1.get('items', lib1.get('files', [])))} file")
    st, _ = req("DELETE", f"/api/jobs/{jid}")
    st2, _ = req("GET", f"/api/jobs/{jid}")
    ok &= R.check(st == 200 and st2 == 404, "DELETE /api/jobs/{id} xoá job (404 sau đó)", f"{st}/{st2}")

    st, r = post_job("/api/preview", opts, [VIDEO], [AUDIO30], [("start_sec", "25"), ("preset", "tiktok_9x16")])
    j2 = wait_job(r["job_id"]) if st == 200 else {}
    ch2 = (j2.get("children") or [{}])[0]
    k2 = ch2.get("key") or ch2.get("preset_id")
    st, data = req("GET", f"/api/jobs/{r.get('job_id')}/download/{k2}", raw=True) if k2 else (0, b"")
    p2 = f"{OUT}/preview_25s.mp4"
    if st == 200:
        open(p2, "wb").write(data)
    d2 = float(probe(p2).get("format", {}).get("duration", 0)) if st == 200 else 0
    ok &= R.check(j2.get("status") == "done" and 9.5 <= d2 <= 10.2, "start_sec=25 (chạm cuối bài 30s) → ≤ 10.2s", f"{j2.get('status')} duration={d2:.3f}")
    req("DELETE", f"/api/jobs/{r.get('job_id')}")
    st, r = post_job("/api/preview", opts, [VIDEO], [AUDIO30], [("start_sec", "abc")])
    ok &= R.check(st == 400, "start_sec=abc → 400", f"HTTP {st}")
    st, r = post_job("/api/preview", {"presets": [{"id": "audio_only"}]}, [VIDEO], [AUDIO30])
    ok &= R.check(st == 400, "chỉ preset audio_only → 400", f"HTTP {st}")
    st, r = post_job("/api/preview", opts, [], [AUDIO30])
    ok &= R.check(st == 400, "thiếu video → 400", f"HTTP {st}")

    print("\n— GĐ 2: giả GPU (RVM_FAKE_GPU_ENCODERS=h264_nvenc) —")
    if not R.check(start_server({"RVM_FAKE_GPU_ENCODERS": "h264_nvenc"}), "server GĐ 2 khởi động"):
        return False
    st, enc = req("GET", "/api/encoders")
    ids = [e["id"] for e in enc.get("available", [])]
    ok &= R.check(st == 200 and ids == ["libx264", "h264_nvenc"], "/api/encoders có libx264 + h264_nvenc", str(enc))
    ok &= R.check(enc.get("auto") == "h264_nvenc", "auto → h264_nvenc", str(enc.get("auto")))
    xopts = {"presets": [{"id": "x_16x9"}], "quality": "fast", "volume": 100, "fade_out": 0, "fit_mode": "cover", "encoder": "auto"}
    st, r = post_job("/api/jobs", xopts, [VIDEO], [AUDIO6])
    j3 = wait_job(r["job_id"]) if st == 200 else {}
    notes = " | ".join(j3.get("notes") or [])
    ok &= R.check(j3.get("status") == "done", "job xuất với GPU giả XONG (fallback libx264)", f"{j3.get('status')} {j3.get('error')}")
    ok &= R.check("libx264" in notes.lower() or "thử lại" in notes.lower(), "ghi chú cảnh báo fallback trong job", notes)
    ok &= R.check(not j3.get("error"), "không báo lỗi cho người dùng", j3.get("error"))
    st, r = post_job("/api/jobs", dict(xopts, encoder="h264_qsv"), [VIDEO], [AUDIO6])
    j5 = wait_job(r["job_id"]) if st == 200 else {}
    ok &= R.check(st == 200 and j5.get("status") == "done" and j5.get("encoder") == "libx264",
                  "encoder GPU không có trên máy (h264_qsv) → vẫn chạy bằng libx264, không lỗi",
                  f"HTTP {st} status={j5.get('status')} encoder={j5.get('encoder')} notes={' | '.join(j5.get('notes') or [])}")
    st, r = post_job("/api/preview", opts, [VIDEO], [AUDIO6], [("start_sec", "0")])
    j4 = wait_job(r["job_id"]) if st == 200 else {}
    ok &= R.check(j4.get("status") == "done", "bản xem thử với GPU giả XONG", f"{j4.get('status')} {j4.get('error')}")
    return ok


if __name__ == "__main__":
    try:
        good = main()
    finally:
        stop_server()
    good = R.summary() and good
    sys.exit(0 if good else 1)
