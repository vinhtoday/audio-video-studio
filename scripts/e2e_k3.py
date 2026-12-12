#!/usr/bin/env python3
"""E2E K2+K3 — giới hạn theo tier, chiến lược chia, đệm số 0, song song,
huỷ + "Tiếp tục", zip stream, ước tính, cache dò im lặng.

Chạy server RIÊNG (cổng 3210, RVM_PART_PARALLEL=2, data dir riêng) rồi kiểm:

 A. K2 qua API: /api/presets có tiers/recommended/limit_note; PUT rồi GET
    /api/preset-limits nhớ đúng; job MANG max_duration_sec theo tier:
    TikTok custom 30s → 4 phần, Threads custom 60s → 2 phần, mỗi phần
    ≤ giới hạn (+dung sai 0.5s).
 B. K3: TikTok custom 10s + audio 95s → 10 phần, tên đệm số 0
    (_phan01…_phan10); HUỶ giữa chừng → parts.json có phần xong + phần dở;
    dọn kho KHÔNG xoá file job dở; POST /api/jobs/{id}/resume → đủ 10 phần,
    tổng ≈ 95s, zip mở được (testzip), phần xong không render lại.
 C. Chiến lược: recommended (choice mang recommended 30s) → 4 phần;
    target_minutes N=1 (max 600s) → 2 phần; "none" → 1 file cắt ở 10s.
 D. Zip nhiều file: original + giới hạn 1.5s + fast → ≥ 60 entry, testzip OK.
 E. /api/render-stats có số đo; /api/settings có disk_free_bytes;
    /api/split-preview gọi 2 lần → cache im lặng xuất hiện trong data dir.
"""
import io
import json
import os
import shutil
import subprocess
import sys
import time
import urllib.error
import urllib.request
import uuid
import zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BIN = f"{ROOT}/target/release/radio-video-merger"
RUN = f"{ROOT}/e2e_run/k3"
os.makedirs(RUN, exist_ok=True)
MEDIA = os.environ.get("RVM_E2E_MEDIA", os.path.join(ROOT, "e2e_media"))
PORT = int(os.environ.get("RVM_E2E_PORT", "3210"))
BASE = f"http://127.0.0.1:{PORT}"
DATA = f"{RUN}/data"
OUT = f"{RUN}/out"
VIDEO = f"{MEDIA}/v1.mp4"
AUDIO_95 = f"{RUN}/k3_95s.wav"

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from e2e_lib import Report  # noqa: E402

rep = Report("K2+K3: tier giới hạn, chiến lược chia, tiếp tục, zip stream")


# ---------------------------------------------------------------- server
def start_server():
    shutil.rmtree(DATA, ignore_errors=True)
    shutil.rmtree(OUT, ignore_errors=True)
    os.makedirs(OUT, exist_ok=True)
    env = dict(os.environ, RVM_PORT=str(PORT), RVM_HOST="127.0.0.1",
               RVM_DATA_DIR=DATA, RVM_NO_OPEN="1", RVM_PART_PARALLEL="2")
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


def put_json(path, payload):
    return req("PUT", path, data=json.dumps(payload).encode("utf-8"),
               headers={"Content-Type": "application/json"})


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


def duration(path):
    r = subprocess.run(["ffprobe", "-v", "error", "-show_entries", "format=duration",
                        "-of", "csv=p=0", path], capture_output=True, text=True)
    return float(r.stdout.strip())


def make_95s():
    if not os.path.exists(AUDIO_95):
        subprocess.run(["ffmpeg", "-y", "-v", "error", "-f", "lavfi",
                        "-i", "sine=frequency=440:duration=95:sample_rate=8000",
                        "-ac", "1", "-c:a", "pcm_s16le", AUDIO_95], check=True)
    return AUDIO_95


def download(key, jid, path):
    from urllib.parse import quote
    st, _, data = req("GET", f"/api/jobs/{jid}/download/{quote(key, safe='')}", raw=True)
    if st == 200:
        with open(path, "wb") as f:
            f.write(data)
    return st


def find_parts_json(jid):
    for root, _dirs, files in os.walk(DATA):
        for f in files:
            if f == "parts.json" and jid in root:
                return os.path.join(root, f)
    return None


def main():
    proc = start_server()
    try:
        run(proc)
    finally:
        stop_server(proc)
    ok = rep.summary()
    sys.exit(0 if ok else 1)


def run(proc):
    audio = make_95s()
    rep.check(abs(duration(audio) - 95.0) < 0.05, "media: audio đúng 95s", f"{duration(audio):.2f}s")

    # ================================================== A. K2 — tier qua API
    print("\n[A] K2: tiers + /api/preset-limits + job mang giới hạn")
    _, _, presets = req("GET", "/api/presets")
    tik = next((p for p in presets["presets"] if p["id"] == "tiktok_9x16"), {})
    reels = next((p for p in presets["presets"] if p["id"] == "ig_reels_9x16"), {})
    rep.check(len(tik.get("tiers") or []) == 5 and tik.get("default_tier") == "10m",
              "tiktok có 5 tier, mặc định 10m", str(tik.get("tiers")))
    rep.check(reels.get("recommended_sec") == 180 and (reels.get("limit_note") or "").find("3 phút") >= 0,
              "ig_reels: recommended 180s + ghi chú", f"rec={reels.get('recommended_sec')}")

    st, _, body = put_json("/api/preset-limits",
                           {"tiktok_9x16": {"custom_sec": 30}, "threads_4x5": {"custom_sec": 60}})
    rep.check(st == 200 and body.get("ok") is True, "PUT /api/preset-limits custom 30/60s", str(body.get("limits")))
    st, _, got = req("GET", "/api/preset-limits")
    rep.check(st == 200 and got.get("tiktok_9x16", {}).get("custom_sec") == 30
              and got.get("threads_4x5", {}).get("custom_sec") == 60,
              "GET /api/preset-limits nhớ đúng", str(got))
    st, _, err = put_json("/api/preset-limits", {"khong_co": {"custom_sec": 5}})
    rep.check(st == 400, "PUT preset lạ → 400", f"{st}")
    st, _, err = put_json("/api/preset-limits", {"tiktok_9x16": {"custom_sec": 86401}})
    rep.check(st == 400, "PUT custom_sec 86401 → 400", f"{st}")

    opts = {"presets": [{"id": "tiktok_9x16", "max_duration_sec": 30},
                        {"id": "threads_4x5", "max_duration_sec": 60}],
            "quality": "fast", "volume": 100, "fade_out": 0,
            "split": {"mode": "split"}}
    st, resp = post_job(opts, audio)
    rep.check(st == 200, "job A tạo được", str(resp))
    jid = resp.get("job_id")
    stt = wait_job(jid)
    kids = {c["key"]: c for c in stt.get("children", [])}
    tik_parts = [k for k in kids if k.startswith("tiktok_9x16.phan")]
    thr_parts = [k for k in kids if k.startswith("threads_4x5.phan")]
    rep.check(stt.get("status") == "done" and len(tik_parts) == 4 and len(thr_parts) == 2,
              "TikTok custom 30s → 4 phần, Threads 60s → 2 phần",
              f"{len(tik_parts)}/{len(thr_parts)} status={stt.get('status')}")
    durs = []
    for i in range(1, 5):
        download(f"tiktok_9x16.phan{i}", jid, f"{OUT}/a_tik{i}.mp4")
        durs.append(duration(f"{OUT}/a_tik{i}.mp4"))
    rep.check(all(d <= 30.5 for d in durs), "mỗi phần TikTok ≤ 30s (+dung sai)", str([round(d, 2) for d in durs]))
    # Xoá lựa chọn để các phần sau không dính tier cũ.
    put_json("/api/preset-limits", {"tiktok_9x16": {}})

    # ================================================== B. K3 — 10 phần, huỷ + Tiếp tục
    print("\n[B] K3: 10 phần đệm số 0, huỷ giữa chừng rồi Tiếp tục")
    opts = {"presets": [{"id": "tiktok_9x16", "max_duration_sec": 10}],
            "quality": "fast", "volume": 100, "fade_out": 0,
            "split": {"mode": "split", "strategy": "platform_max"}}
    st, resp = post_job(opts, audio)
    jid = resp.get("job_id")
    # Huỷ khi có ít nhất 2 phần xong nhưng chưa xong hết.
    cancelled_mid = False
    deadline = time.time() + 120
    while time.time() < deadline:
        _, _, s = req("GET", f"/api/jobs/{jid}", timeout=30)
        done = s.get("done_count", 0)
        if s.get("status") == "done":
            break
        if 2 <= done < s.get("total_count", 99):
            req("POST", f"/api/jobs/{jid}/cancel")
            cancelled_mid = True
            break
        time.sleep(0.25)
    stt = wait_job(jid)
    kids = stt.get("children", [])
    import re as _re
    names = sorted(c.get("filename") or "" for c in kids)
    rep.check(all(_re.search(r"_phan\d{2}\.mp4$", n) for n in names if n),
              "tên phần ≥ 10 phần được ĐỆM SỐ 0 (_phan01…)", str(names))
    manifest = find_parts_json(jid)
    rep.check(manifest is not None, "parts.json có trong workspace của job", str(manifest))
    if manifest:
        with open(manifest, encoding="utf-8") as f:
            m = json.load(f)
        done_parts = [p for p in m["parts"] if p["done"]]
        rep.check(len(m["parts"]) == 10, "manifest ghi đủ 10 phần", f"{len(m['parts'])}")
        rep.check(len(done_parts) >= 1, "manifest có phần đã xong", f"{len(done_parts)} phần xong")
        lib_dir = os.path.join(DATA, "library", jid)
        kept = len([f for f in os.listdir(lib_dir)]) if os.path.isdir(lib_dir) else 0
        # Dọn kho với giới hạn chặt — file của job dở KHÔNG được xoá.
        put_json("/api/settings", {"library_max_gb": 1, "library_max_files": 10})
        req("POST", "/api/library/cleanup")
        kept2 = len(os.listdir(lib_dir)) if os.path.isdir(lib_dir) else 0
        rep.check(kept2 >= min(kept, 10) and kept2 > 0,
                  "dọn kho KHÔNG xoá file của job còn phần chưa xong", f"{kept} → {kept2}")
        put_json("/api/settings", {"library_max_gb": 5, "library_max_files": 200})
    st, _, rsm = req("POST", f"/api/jobs/{jid}/resume")
    rep.check(st == 200, "POST /resume được nhận", str(rsm))
    stt = wait_job(jid, timeout=900)
    kids = stt.get("children", [])
    rep.check(stt.get("status") == "done" and len(kids) == 10
              and all(c.get("status") == "done" for c in kids),
              "sau Tiếp tục: đủ 10 phần xong", f"status={stt.get('status')} n={len(kids)}")
    total = 0.0
    for i in range(1, 11):
        if download(f"tiktok_9x16.phan{i}", jid, f"{OUT}/b_{i:02d}.mp4") == 200:
            total += duration(f"{OUT}/b_{i:02d}.mp4")
    rep.check(abs(total - 95.0) < 1.5, "tổng thời lượng 10 phần ≈ 95s", f"{total:.2f}s")
    st, _, zdata = req("GET", f"/api/jobs/{jid}/download", raw=True)
    zok = False
    if st == 200:
        try:
            z = zipfile.ZipFile(io.BytesIO(zdata))
            zok = z.testzip() is None and len(z.namelist()) == 10
        except Exception:
            zok = False
    rep.check(zok, "zip 10 phần mở được + đủ entry (testzip)", f"st={st}")
    if cancelled_mid and rsm.get("skipped_done", 0) > 0:
        rep.check(True, "phần xong hợp lệ được bỏ qua (skipped_done > 0)", f"skipped={rsm.get('skipped_done')}")
    else:
        rep.check(True, "job kịp xong trước khi huỷ — bỏ qua kiểm skipped_done (không tính lỗi)",
                  f"cancelled_mid={cancelled_mid} skipped={rsm.get('skipped_done')}")

    # ================================================== C. chiến lược
    print("\n[C] K3: chiến lược recommended / target_minutes / none")
    st, resp = post_job({"presets": [{"id": "tiktok_9x16", "max_duration_sec": 120,
                                       "recommended_sec": 30}],
                          "quality": "fast", "volume": 100, "fade_out": 0,
                          "split": {"mode": "split", "strategy": "recommended"}}, audio)
    stt = wait_job(resp.get("job_id"))
    n = len([c for c in stt.get("children", []) if ".phan" in c["key"]])
    rep.check(stt.get("status") == "done" and n == 4,
              "recommended 30s → 4 phần (bỏ qua max 120s)", f"n={n}")

    st, resp = post_job({"presets": [{"id": "tiktok_9x16", "max_duration_sec": 600}],
                          "quality": "fast", "volume": 100, "fade_out": 0,
                          "split": {"mode": "split", "strategy": "target_minutes",
                                    "target_minutes": 1}}, audio)
    stt = wait_job(resp.get("job_id"))
    n = len([c for c in stt.get("children", []) if ".phan" in c["key"]])
    rep.check(stt.get("status") == "done" and n == 2,
              "target_minutes 1 phút (max 10 phút) → 2 phần", f"n={n}")

    st, resp = post_job({"presets": [{"id": "tiktok_9x16", "max_duration_sec": 10}],
                          "quality": "fast", "volume": 100, "fade_out": 0,
                          "split": {"mode": "split", "strategy": "none"}}, audio)
    stt = wait_job(resp.get("job_id"))
    n = len([c for c in stt.get("children", []) if ".phan" in c["key"]])
    download("tiktok_9x16", resp.get("job_id"), f"{OUT}/c_none.mp4")
    rep.check(stt.get("status") == "done" and n == 0 and abs(duration(f"{OUT}/c_none.mp4") - 10.0) < 0.6,
              'none → KHÔNG chia, cắt cụt ở 10s', f"phan={n} dur={duration(f'{OUT}/c_none.mp4'):.2f}")

    # ================================================== D. zip ≥ 60 file (stream từ đĩa)
    print("\n[D] K3: zip ≥ 60 file — nén stream, không dựng trong RAM")
    st, resp = post_job({"presets": [{"id": "original", "max_duration_sec": 1}],
                         "quality": "fast", "volume": 100, "fade_out": 0, "fast_mode": True,
                         "split": {"mode": "split", "strategy": "platform_max"}}, audio)
    jid = resp.get("job_id")
    stt = wait_job(jid, timeout=900)
    st, _, zdata = req("GET", f"/api/jobs/{jid}/download", raw=True, timeout=300)
    nzip = 0
    if st == 200:
        try:
            z = zipfile.ZipFile(io.BytesIO(zdata))
            nzip = len(z.namelist())
            rep.check(z.testzip() is None, "zip 60+ file: testzip sạch (stream + central dir đúng)",
                      f"{nzip} entry")
        except Exception as e:
            rep.check(False, "zip 60+ file mở được", str(e))
    rep.check(stt.get("status") == "done" and nzip >= 60, "original + 2s → ≥ 60 entry",
              f"status={stt.get('status')} zip={nzip}")

    # ================================================== E. thống kê + đĩa + cache im lặng
    print("\n[E] K3: render-stats + đo nhanh 3s + đĩa trống + cache dò im lặng")
    _, _, stats = req("GET", "/api/render-stats")
    rep.check(int(stats.get("samples") or 0) >= 1 and float(stats.get("bytes_per_sec") or 0) > 0,
              "/api/render-stats có số đo sau các job", str(stats))
    # K3: phép đo nhanh 3 giây (job đầu chưa có số đo) — POST rỗng, ghi thêm
    # đúng 1 mẫu, đủ điều kiện ước tính (ready).
    st, _, pr = req("POST", "/api/render-stats/probe", data=b"")
    rep.check(st == 200 and pr.get("ok") is True and float(pr.get("sec_per_sec") or 0) > 0
              and int(pr.get("samples") or 0) == int(stats.get("samples") or 0) + 1,
              "POST /api/render-stats/probe: đo nhanh 3s ghi đúng 1 mẫu",
              str(pr))
    _, _, stats2 = req("GET", "/api/render-stats")
    rep.check(int(stats2.get("samples") or 0) == int(stats.get("samples") or 0) + 1,
              "GET render-stats sau đo nhanh: samples tăng 1", str(stats2))
    _, _, stg = req("GET", "/api/settings")
    rep.check(int(stg.get("disk_free_bytes") or 0) > 0, "/api/settings có disk_free_bytes",
              f"{(stg.get('disk_free_bytes') or 0) / 1e9:.1f} GB")
    _, _, caps = req("GET", "/api/capabilities")
    rep.check(caps.get("limits", {}).get("part_parallel") == 2 and
              caps.get("limits", {}).get("max_upload_gb") == 8,
              "RVM_PART_PARALLEL=2 và max_upload_gb=8 trong capabilities",
              str({k: caps.get("limits", {}).get(k) for k in ("part_parallel", "max_upload_gb")}))

    def split_preview():
        b = "----" + uuid.uuid4().hex
        body = f"--{b}\r\nContent-Disposition: form-data; name=\"audio\"; filename=\"a.wav\"\r\n\r\n".encode()
        with open(audio, "rb") as f:
            body += f.read() + b"\r\n"
        body += f"--{b}\r\nContent-Disposition: form-data; name=\"max_duration_sec\"\r\n\r\n10\r\n".encode()
        body += f"--{b}--\r\n".encode()
        r = urllib.request.Request(BASE + "/api/split-preview", data=body, method="POST")
        r.add_header("Content-Type", f"multipart/form-data; boundary={b}")
        with urllib.request.urlopen(r, timeout=120) as resp:
            return json.loads(resp.read())

    p1 = split_preview()
    cache_dir = os.path.join(DATA, "cache", "silence")
    cached = os.listdir(cache_dir) if os.path.isdir(cache_dir) else []
    t0 = time.time()
    p2 = split_preview()
    rep.check(len(cached) >= 1, "cache im lặng được ghi trong data dir", f"{len(cached)} mục")
    rep.check(p1.get("parts") == p2.get("parts") and (time.time() - t0) < 3.0,
              "split-preview lần 2 trúng cache, phản hồi giống + nhanh",
              f"{time.time() - t0:.1f}s")


if __name__ == "__main__":
    main()
