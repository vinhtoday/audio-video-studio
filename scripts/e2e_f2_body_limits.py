#!/usr/bin/env python3
"""E2E F2 — trần body: body JSON / trường text / phần đầu multipart / tổng body
quá lớn phải trả 413 JSON và server phải còn sống (không bị OOM kill).

Mỗi ca mở một server release mới (thư mục dữ liệu tạm). Chạy:
  python3 scripts/e2e_f2_body_limits.py
"""
import http.client
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/radio-video-merger"
MIB = 1024 * 1024
CHUNK = 16 * MIB
results = []


def free_port():
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    port = s.getsockname()[1]
    s.close()
    return port


class Server:
    def __init__(self):
        self.data = Path(tempfile.mkdtemp(prefix="rvm-body-e2e-"))
        self.log = open(self.data / "server.log", "w")
        self.port = free_port()
        env = {k: v for k, v in os.environ.items() if not k.startswith("RVM_")}
        env.update({"RVM_DATA_DIR": str(self.data), "RVM_PORT": str(self.port), "RVM_HOST": "127.0.0.1"})
        self.proc = subprocess.Popen([str(BIN)], env=env, stdout=self.log, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
        for _ in range(80):
            try:
                urllib.request.urlopen(f"http://127.0.0.1:{self.port}/api/health", timeout=2).read()
                return
            except Exception:
                time.sleep(0.25)

    def alive(self):
        if self.proc.poll() is not None:
            return False
        try:
            with urllib.request.urlopen(f"http://127.0.0.1:{self.port}/api/health", timeout=5) as r:
                return r.status == 200
        except Exception:
            return False

    def post(self, path, ctype, body, length):
        """POST body (generator hoặc bytes); trả (status, json) dù server đóng sớm."""
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=300)
        try:
            conn.request("POST", path, body=body, headers={"Content-Type": ctype, "Content-Length": str(length)})
        except (OSError, http.client.HTTPException):
            pass
        try:
            resp = conn.getresponse()
            raw = resp.read()
            try:
                return resp.status, json.loads(raw)
            except ValueError:
                return resp.status, {"raw": raw[:200].decode("utf-8", "replace")}
        except (OSError, http.client.HTTPException) as e:
            return 0, {"raw": f"{type(e).__name__}: {e}"}
        finally:
            conn.close()

    def close(self):
        if self.proc.poll() is None:
            self.proc.terminate()
            try:
                self.proc.wait(timeout=10)
            except subprocess.TimeoutExpired:
                self.proc.kill()
        self.log.close()
        shutil.rmtree(self.data, ignore_errors=True)


def zeros(total):
    block = b"\0" * CHUNK
    sent = 0
    while sent < total:
        n = min(CHUNK, total - sent)
        yield block[:n]
        sent += n


def multipart(field, size, boundary="rvmtest"):
    head = (f"--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"\r\n\r\n").encode()
    tail = f"\r\n--{boundary}--\r\n".encode()

    def gen():
        yield head
        yield from zeros(size)
        yield tail

    return gen, len(head) + size + len(tail)


def check(name, ok, detail=""):
    results.append(ok)
    print(f"[{'OK' if ok else 'FAIL'}] {name}" + (f" — {detail}" if detail and not ok else ""))


def expect_413(srv, name, path, ctype, body, length):
    t0 = time.time()
    st, d = srv.post(path, ctype, body, length)
    err = d.get("error") if isinstance(d, dict) else None
    ok = st == 413 and isinstance(err, dict) and err.get("code") == "payload_too_large"
    check(f"{name}: HTTP {st} code={err.get('code') if isinstance(err, dict) else d} ({time.time() - t0:.1f} s)", ok, str(d)[:240])


def main():
    srv = Server()
    try:
        # 1. Body JSON 2 MiB > trần 1 MiB.
        expect_413(srv, "body JSON 2 MiB", "/api/output-names", "application/json", b"x" * (2 * MIB), 2 * MIB)
        # 2. Trường text multipart 2 MiB > trần 1 MiB.
        gen, n = multipart("callback_url", 2 * MIB)
        expect_413(srv, "trường text 2 MiB", "/api/jobs", "multipart/form-data; boundary=rvmtest", gen(), n)
        # 3. Phần đầu multipart 100 KiB không có delimiter > trần 64 KiB.
        expect_413(srv, "phần đầu multipart 100 KiB không delimiter", "/api/jobs",
                   "multipart/form-data; boundary=xyzb", zeros(100 * 1024), 100 * 1024)
        # 4. Tổng body multipart 8 GiB + 1 MiB > trần upload 8 GiB (RVM_MAX_UPLOAD_GB
        #    mặc định 8) — upload_guard chặn SỚM qua Content-Length, không stream 8 GB.
        gen, n = multipart("junk", 8 * 1024 * MIB + MIB)
        expect_413(srv, "tổng body multipart 8 GiB + 1 MiB", "/api/jobs", "multipart/form-data; boundary=rvmtest", gen(), n)
        check("server còn sống sau 4 ca", srv.alive())
        # 5. Request bình thường vẫn chạy.
        small = json.dumps({"output_name": "Buổi sáng", "presets": ["original"]}).encode()
        conn = http.client.HTTPConnection("127.0.0.1", srv.port, timeout=10)
        conn.request("POST", "/api/output-names", body=small, headers={"Content-Type": "application/json"})
        resp = conn.getresponse()
        data = json.loads(resp.read())
        conn.close()
        check("request JSON nhỏ vẫn 200", resp.status == 200 and bool(data.get("files")), str(data)[:200])
    finally:
        srv.close()
    print(f"Kết quả: {sum(results)}/{len(results)}")
    return 0 if all(results) and results else 1


if __name__ == "__main__":
    sys.exit(main())
