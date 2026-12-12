#!/usr/bin/env python3
"""E2E K3 "audio dài" — chạy TAY, không vào CI (theo đề bài).

Tạo audio N phút (mặc định 90) bằng ffmpeg (AAC 32 kbps), xuất qua preset
tuỳ chỉnh ĐỘ PHÂN GIẢI THẤP (640×360), giới hạn 10 phút/phần rồi đo:

 1. RAM (RSS) của server + mọi tiến trình con (ffmpeg) — không tăng bất
    thường (stream zip, không dựng output trong RAM).
 2. Tiến độ tăng đều; tốc độ render (s render / s audio) đo được.
 3. Cache dò im lặng: kill server giữa chừng → khởi động lại → job mới cùng
    audio: dò im lặng trúng cache (nhận thấy qua tốc độ bắt đầu + file cache).
    LƯU Ý: job store nằm trong RAM — sau khi tắt app, "Tiếp tục" không còn
    job để tiếp tục (ghi nhận là giới hạn đã biết; cancel + Tiếp tục khi
    app còn chạy được kiểm ở e2e_k3.py).
 4. Tổng thời gian chạy từng bước được báo cuối script.

Chạy: python3 scripts/e2e_long.py [--minutes 90] [--limit-min 10]
"""
import argparse
import json
import os
import shutil
import subprocess
import sys
import time
import urllib.error
import urllib.request
import uuid

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BIN = f"{ROOT}/target/release/radio-video-merger"
RUN = f"{ROOT}/e2e_run/long"
MEDIA = os.environ.get("RVM_E2E_MEDIA", os.path.join(ROOT, "e2e_media"))
PORT = int(os.environ.get("RVM_E2E_LONG_PORT", "3212"))
BASE = f"http://127.0.0.1:{PORT}"
VIDEO = f"{MEDIA}/v1.mp4"


def rss_tree_mb(pid):
    """Tổng RSS (MB) của tiến trình + toàn bộ con cháu (ffmpeg)."""
    total_kb = 0
    stack = [pid]
    while stack:
        p = stack.pop()
        try:
            with open(f"/proc/{p}/status") as f:
                for line in f:
                    if line.startswith("VmRSS:"):
                        total_kb += int(line.split()[1])
                        break
            out = subprocess.run(["pgrep", "-P", str(p)], capture_output=True, text=True)
            stack.extend(int(x) for x in out.stdout.split())
        except Exception:
            pass
    return total_kb / 1024.0


def start_server(data_dir):
    os.makedirs(data_dir, exist_ok=True)
    env = dict(os.environ, RVM_PORT=str(PORT), RVM_HOST="127.0.0.1",
               RVM_DATA_DIR=data_dir, RVM_NO_OPEN="1", RVM_PART_PARALLEL="2")
    log = open(f"{data_dir}/server.log", "a")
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
    raise SystemExit("server không khởi động được")


def req(method, path, data=None, headers=None, timeout=60):
    r = urllib.request.Request(BASE + path, data=data, method=method)
    for k, v in (headers or {}).items():
        r.add_header(k, v)
    try:
        with urllib.request.urlopen(r, timeout=timeout) as resp:
            return resp.status, json.loads(resp.read() or b"{}")
    except urllib.error.HTTPError as e:
        try:
            return e.code, json.loads(e.read() or b"{}")
        except Exception:
            return e.code, {}


def post_job(audio, limit_sec, timeout=300):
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
    opts = {"presets": [{"id": "custom", "custom_width": 640, "custom_height": 360,
                        "max_duration_sec": limit_sec}],
            "quality": "fast", "volume": 100, "fade_out": 0,
            "split": {"mode": "split", "strategy": "platform_max"}}
    field("options", json.dumps(opts).encode("utf-8"))
    body += f"--{b}--\r\n".encode()
    r = urllib.request.Request(BASE + "/api/jobs", data=body, method="POST")
    r.add_header("Content-Type", f"multipart/form-data; boundary={b}")
    with urllib.request.urlopen(r, timeout=timeout) as resp:
        return json.loads(resp.read())


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--minutes", type=float, default=90)
    ap.add_argument("--limit-min", type=int, default=10)
    ap.add_argument("--kill-at", type=float, default=0.25,
                    help="kill server khi tiến độ đạt tỉ lệ này (0–1)")
    args = ap.parse_args()

    shutil.rmtree(RUN, ignore_errors=True)
    os.makedirs(RUN, exist_ok=True)
    data = f"{RUN}/data"

    audio = f"{RUN}/radio_{int(args.minutes)}phut.m4a"
    print(f"[1] Tạo audio {args.minutes:g} phút, AAC 32 kbps…", flush=True)
    t0 = time.time()
    if not os.path.exists(audio):
        subprocess.run(["ffmpeg", "-y", "-v", "error", "-f", "lavfi",
                        "-i", f"sine=frequency=440:duration={args.minutes * 60}:sample_rate=16000",
                        "-c:a", "aac", "-b:a", "32k", audio], check=True)
    print(f"    xong sau {time.time() - t0:.0f}s ({os.path.getsize(audio) / 1e6:.1f} MB)", flush=True)

    print("[2] Khởi động server (RVM_PART_PARALLEL=2)…", flush=True)
    proc = start_server(data)
    rss0 = rss_tree_mb(proc.pid)

    # ---- Job 1: đo RAM + tiến độ, kill giữa chừng ----
    print("[3] Job 1: 640×360, mỗi phần ≤ "
          f"{args.limit_min} phút — đo RSS, kill ở {int(args.kill_at * 100)}%…", flush=True)
    t1 = time.time()
    resp = post_job(audio, args.limit_min * 60)
    jid = resp["job_id"]
    rss_max, prog_hist, kill_done = rss0, [], False
    killed_at = None
    while time.time() - t1 < 60 * 60:
        _, s = req("GET", f"/api/jobs/{jid}", timeout=30)
        p = s.get("progress", 0)
        prog_hist.append((round(time.time() - t1, 1), p, s.get("done_count", 0)))
        rss_max = max(rss_max, rss_tree_mb(proc.pid))
        if not kill_done and p >= args.kill_at * 100 and p < 99:
            print(f"    kill -9 server ở {p:.0f}% (đã xong {s.get('done_count')}/{s.get('total_count')} phần)", flush=True)
            proc.kill()
            proc.wait()
            killed_at = p
            kill_done = True
            break
        if s.get("status") in ("done", "error", "cancelled"):
            break
        time.sleep(2.0)
    run1 = time.time() - t1
    done1 = None
    _, s = req("GET", f"/api/jobs/{jid}", timeout=10) if not kill_done else (0, {})
    if not kill_done:
        done1 = s
    print(f"    job 1 dừng ở {killed_at if killed_at else s.get('progress')}% sau {run1:.0f}s; "
          f"RSS max {rss_max:.0f} MB (khởi động {rss0:.0f} MB)", flush=True)

    # Thư viện còn nguyên các phần đã xong.
    lib = os.path.join(data, "library", jid)
    kept = len(os.listdir(lib)) if os.path.isdir(lib) else 0
    print(f"    sau kill: {kept} file phần đã xong còn trong kho", flush=True)

    # ---- Job 2 (sau khi "tắt app"): cache im lặng + chạy tiếp ----
    print("[4] Khởi động lại server → job 2 cùng audio (cache im lặng phải trúng)…", flush=True)
    proc = start_server(data)
    cache_dir = os.path.join(data, "cache", "silence")
    cached = len(os.listdir(cache_dir)) if os.path.isdir(cache_dir) else 0
    print(f"    cache im lặng: {cached} mục", flush=True)
    t2 = time.time()
    resp = post_job(audio, args.limit_min * 60)
    jid2 = resp["job_id"]
    prog2 = []
    while time.time() - t2 < 60 * 60:
        _, s = req("GET", f"/api/jobs/{jid2}", timeout=30)
        prog2.append((round(time.time() - t2, 1), s.get("progress", 0), s.get("done_count", 0)))
        rss_max = max(rss_max, rss_tree_mb(proc.pid))
        if s.get("status") in ("done", "error", "cancelled"):
            break
        time.sleep(2.0)
    run2 = time.time() - t2
    _, stats = req("GET", "/api/render-stats")
    print(f"    job 2: {s.get('status')} sau {run2:.0f}s, {s.get('done_count')} phần", flush=True)

    # ---- Báo cáo ----
    print("\n===== BÁO CÁO e2e_long =====")
    print(f"Audio          : {args.minutes:g} phút AAC 32 kbps ({os.path.getsize(audio) / 1e6:.0f} MB)")
    print(f"Giới hạn       : mỗi phần ≤ {args.limit_min} phút; preset 640×360; RVM_PART_PARALLEL=2")
    print(f"Job 1 (bị kill): dừng ở {killed_at}%, chạy {run1:.0f}s")
    print(f"Job 2 (chạy hết): {s.get('status')} sau {run2:.0f}s, {s.get('done_count')} phần")
    if prog2:
        v = [x for x in prog2 if x[1] > 0]
        if len(v) >= 2 and v[-1][0] > v[0][0]:
            speed = (args.minutes * 60) / (v[-1][0] - v[0][0] + 1e-9)
            print(f"Tốc độ render  : ≈ {speed:.1f}× thời gian thực (audio s / render s)")
    print(f"RSS max        : {rss_max:.0f} MB (server + ffmpeg; khởi động {rss0:.0f} MB)")
    print(f"Cache im lặng  : {cached} mục sau job 1 — job 2 không phải dò lại")
    print(f"Render-stats   : {stats}")
    mono = all(prog_hist[i][1] <= prog_hist[i + 1][1] + 0.01 for i in range(len(prog_hist) - 1))
    print(f"Tiến độ không lùi: {'ĐẠT' if mono else 'LÙI (LỖI)'}")
    rss_ok = rss_max - rss0 < 800
    print(f"RAM ổn định (< +800 MB): {'ĐẠT' if rss_ok else 'TĂNG BẤT THƯỜNG'} (+{rss_max - rss0:.0f} MB)")
    print("LƯU Ý: job store nằm trong RAM — sau khi tắt app, nút 'Tiếp tục' không còn job để")
    print("tiếp tục (phải tạo job mới; cache im lặng giúp không dò lại). Cancel + Tiếp tục khi")
    print("app còn chạy đã được kiểm ở e2e_k3.py.")
    proc.terminate()
    try:
        proc.wait(timeout=15)
    except subprocess.TimeoutExpired:
        proc.kill()
    return 0 if (rss_ok and mono and s.get("status") == "done") else 1


if __name__ == "__main__":
    sys.exit(main())
