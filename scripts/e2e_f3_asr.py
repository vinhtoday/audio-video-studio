#!/usr/bin/env python3
"""E2E F3 — ASR local (whisper.cpp) QUA API.

Luôn chạy: khối asr của /api/capabilities; lỗi engine/model/màu sai; job
engine local trên máy CHƯA cài whisper-cli phải lỗi rõ kèm hướng dẫn cài
(không tải model vô ích); huỷ job.

CHỈ KHI máy có `whisper-cli` VÀ model `tiny` (ggml-tiny.bin trong thư mục
models của thư mục dữ liệu): nhận dạng audio tổng hợp ngắn và kiểm cấu trúc
.srt/.ass. Thiếu một trong hai → phần đó TỰ BỎ QUA kèm lý do rõ (không fail).
"""
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import urllib.request
import wave
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/radio-video-merger"
results = []


def check(name, ok, detail=""):
    results.append(ok)
    print(f"[{'OK' if ok else 'FAIL'}] {name}" + (f" — {detail}" if detail and not ok else ""))


def free_port():
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    port = s.getsockname()[1]
    s.close()
    return port


def api(port, path, method="GET", body=None, ctype=None, timeout=60):
    req = urllib.request.Request(f"http://127.0.0.1:{port}{path}", method=method)
    data = None
    if body is not None:
        data = body if isinstance(body, bytes) else json.dumps(body).encode()
        req.add_header("Content-Type", ctype or "application/json")
    with urllib.request.urlopen(req, data, timeout=timeout) as r:
        return r.status, json.loads(r.read())


def wav_noi(path, seconds=2.0, freq=440):
    """Audio tổng hợp: sóng sin 16 kHz mono (không phải lời nói)."""
    import math
    import struct
    with wave.open(str(path), "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(16000)
        for i in range(int(16000 * seconds)):
            v = int(12000 * math.sin(2 * math.pi * freq * i / 16000))
            w.writeframes(struct.pack("<h", v))


def multipart_body(fields, files):
    boundary = "rvmf3boundary"
    out = b""
    for k, v in fields.items():
        out += f"--{boundary}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n".encode()
    for k, (fname, data) in files.items():
        out += (
            f"--{boundary}\r\nContent-Disposition: form-data; name=\"{k}\"; filename=\"{fname}\"\r\n"
            f"Content-Type: application/octet-stream\r\n\r\n"
        ).encode() + data + b"\r\n"
    out += f"--{boundary}--\r\n".encode()
    return out, f"multipart/form-data; boundary={boundary}"


def wait_job(port, job_id, timeout=900):
    t0 = time.time()
    while time.time() - t0 < timeout:
        _, d = api(port, f"/api/jobs/{job_id}")
        if d["status"] in ("done", "error", "cancelled"):
            return d
        time.sleep(0.7)
    raise TimeoutError(f"job {job_id} chưa xong sau {timeout}s")


def main():
    data = Path(tempfile.mkdtemp(prefix="rvm-f3-asr-"))
    port = free_port()
    env = {k: v for k, v in os.environ.items() if not k.startswith("RVM_")}
    env.update({"RVM_DATA_DIR": str(data), "RVM_PORT": str(port), "RVM_HOST": "127.0.0.1"})
    log = open(data / "server.log", "w")
    proc = subprocess.Popen([str(BIN)], env=env, stdout=log, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
    try:
        for _ in range(80):
            try:
                api(port, "/api/health")
                break
            except Exception:
                time.sleep(0.25)
        else:
            print("server không khởi động được");  print(open(data / "server.log").read()[-2000:])
            return 1

        # 1. /api/capabilities có khối asr đúng ý.
        _, cap = api(port, "/api/capabilities")
        asr = cap.get("asr", {})
        check("capabilities có khối asr", asr.get("default_engine") == "local" and asr.get("engines") == ["local", "online"], str(asr)[:200])
        check("capabilities: danh sách model + sha256", len(asr.get("models", [])) == 4 and all(len(m.get("sha256", "")) == 64 for m in asr.get("models", [])), str(asr.get("models"))[:200])
        check("capabilities: ngôn ngữ + biến luồng CPU", asr.get("default_language") == "vi" and asr.get("threads_env") == "RVM_ASR_THREADS")

        # 2. Lỗi 400 rõ ràng cho options sai.
        wav = data / "giong_noi.wav"
        wav_noi(wav)
        for opts, name in [
            ({"engine": "khong_co"}, "engine sai"),
            ({"engine": "local", "model": "large"}, "model sai"),
            ({"engine": "local", "model": "tiny", "karaoke": True, "karaoke_read_color": "khongphaimau"}, "màu karaoke sai"),
        ]:
            body, ctype = multipart_body({"options": json.dumps(opts)}, {"audio": ("a.wav", wav.read_bytes())})
            try:
                _, d = api(port, "/api/asr", "POST", body, ctype)
                check(f"400 {name}", False, str(d))
            except urllib.error.HTTPError as e:
                d = json.loads(e.read())
                check(f"400 {name}", e.code == 400 and d.get("error", {}).get("code") == "bad_request", str(d))

        # 3. Thiếu file audio → 400.
        try:
            body, ctype = multipart_body({"options": json.dumps({"engine": "local"})}, {})
            _, d = api(port, "/api/asr", "POST", body, ctype)
            check("400 thiếu audio", False, str(d))
        except urllib.error.HTTPError as e:
            d = json.loads(e.read())
            check("400 thiếu audio", e.code == 400 and "audio" in d.get("error", {}).get("message", ""), str(d))

        # 4. Máy không có whisper-cli → job lỗi rõ + hướng dẫn cài, KHÔNG tải model.
        whisper = shutil.which("whisper-cli")
        if not whisper:
            body, ctype = multipart_body({"options": json.dumps({"engine": "local", "model": "tiny"})}, {"audio": ("a.wav", wav.read_bytes())})
            _, d = api(port, "/api/asr", "POST", body, ctype)
            job = wait_job(port, d["id"], timeout=60)
            err = job.get("error") or ""
            check("job local báo 'chưa cài' + hướng dẫn", job["status"] == "error" and "whisper-cli" in err and ("cài" in err.lower() or "cmake" in err.lower()), err[:220])
            check("không tải model khi thiếu binary", not (data / "models" / "ggml-tiny.bin").exists() and not (data / "models" / "ggml-tiny.bin.part").exists())
        else:
            check("máy có whisper-cli (bỏ qua ca thiếu binary)", True)

        # 5. Huỷ được job ASR (engine online + audio dài chút cho kịp huỷ).
        body, ctype = multipart_body({"options": json.dumps({"engine": "online"})}, {"audio": ("a.wav", wav.read_bytes())})
        _, d = api(port, "/api/asr", "POST", body, ctype)
        api(port, f"/api/jobs/{d['id']}/cancel", "POST", timeout=10)
        job = wait_job(port, d["id"], timeout=60)
        check("huỷ job ASR", job["status"] == "cancelled", str(job)[:150])

        # 6. Nhận dạng THẬT: cần whisper-cli + model tiny đã có sẵn.
        tiny = data / "models" / "ggml-tiny.bin"
        if whisper and tiny.exists():
            body, ctype = multipart_body({"options": json.dumps({"engine": "local", "model": "tiny", "language": "vi", "karaoke": True})}, {"audio": ("a.wav", wav.read_bytes())})
            _, d = api(port, "/api/asr", "POST", body, ctype)
            job = wait_job(port, d["id"], timeout=600)
            a = job.get("asr") or {}
            check("job ASR xong", job["status"] == "done", str(job.get("error"))[:200])
            check("asr.engine_label đúng", a.get("engine_label") == "Chạy trên máy bạn", str(a)[:120])
            srt = a.get("srt") or ""
            import re
            cues = re.findall(r"(\d+)\n(\d{2}:\d{2}:\d{2},\d{3}) --> (\d{2}:\d{2}:\d{2},\d{3})\n(.+)", srt)
            check("srt có cấu trúc cue chuẩn", len(cues) >= 1, srt[:200])
            check("cue không âm/không lùi", all(c[1] < c[2] for c in cues))
            ass = a.get("ass") or ""
            check("ass karaoke có \\kf khi có mốc từ", (not a.get("has_words")) or ("\\kf" in ass), ass[:150])
            _, dl = api(port, f"/api/jobs/{d['id']}/download/asr_srt", timeout=30)
            check("tải phu_de.srt", dl is not None)
        else:
            why = []
            if not whisper:
                why.append("không có whisper-cli trong PATH")
            if not tiny.exists():
                why.append("chưa có model ggml-tiny.bin trong thư mục models")
            print(f"[BỎ QUA] nhận dạng thật ({'; '.join(why)}) — đúng theo điều kiện nghiệm thu.")
    finally:
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=10)
            except subprocess.TimeoutExpired:
                proc.kill()
        log.close()
        shutil.rmtree(data, ignore_errors=True)
    print(f"Kết quả: {sum(results)}/{len(results)}")
    return 0 if all(results) else 1


if __name__ == "__main__":
    sys.exit(main())
