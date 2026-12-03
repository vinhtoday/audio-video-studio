#!/usr/bin/env python3
"""Nghiệm thu C4 (E2E backend) — chế độ ghép + hàng đợi.

Server riêng (cổng 3214, data dir riêng):
 GĐ 1 (RVM_MAX_JOBS mặc định 1): 3 audio (5s/7s/9s) × 1 video, chế độ
   video_per_audio + bảng đặt tên → 3 job → 3 file, mỗi file dài đúng bằng
   audio của nó (±0.5s); 2 dòng bảng dùng đúng tên riêng + 1 file không có
   dòng dùng tên nguồn đã làm sạch, KHÔNG thêm số thứ tự _N; hai tên sau khi
   làm sạch mà trùng nhau thì tên đi sau thêm " (2)".
   Bảng sai dòng / trùng tên → 400. Sequential vẫn ra 1 file dài bằng tổng.
 GĐ 2 (RVM_MAX_JOBS=2): 4 job cùng lúc → /api/queue chỉ thấy tối đa 2 job
   running (lấy mẫu liên tục); job chờ có queue_pos; cả 4 job xong.
   Huỷ tất cả: 3 job chậm → cancel-all → tất cả cancelled.
 GĐ 3: retry — job lỗi (video rác) → Error → POST /api/jobs/{id}/retry →
   chạy lại (queued → error lần nữa, đúng input giữ nguyên).

Chạy: python3 scripts/e2e_c4.py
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
RUN = f"{ROOT}/e2e_run/c4"
os.makedirs(RUN, exist_ok=True)
PORT = int(os.environ.get("RVM_E2E_C4_PORT", "3214"))
BASE = f"http://127.0.0.1:{PORT}"
DATA, OUT, MEDIA = f"{RUN}/data", f"{RUN}/out", os.environ.get("RVM_E2E_MEDIA", os.path.join(ROOT, "e2e_media"))
if not os.path.exists(f"{MEDIA}/v1.mp4"):  # tự sinh media test khi thiếu (cần ffmpeg)
    import sys as _sys
    _sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    from e2e_lib import ensure_media as _ensure_media
    _ensure_media()
VIDEO = f"{MEDIA}/v1.mp4"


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


R = Report("C4 — chế độ ghép + hàng đợi")
server = None
log = open(f"{RUN}/server.log", "w")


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
    for k, path in files:
        out += f"--{b}\r\nContent-Disposition: form-data; name=\"{k}\"; filename=\"{os.path.basename(path)}\"\r\nContent-Type: application/octet-stream\r\n\r\n".encode()
        with open(path, "rb") as f:
            out += f.read()
        out += b"\r\n"
    out += f"--{b}--\r\n".encode()
    return bytes(out), {"Content-Type": f"multipart/form-data; boundary={b}"}


def post_job(options, videos, audios):
    body, h = multipart([("options", json.dumps(options))],
                        [("videos", v) for v in videos] + [("audio", a) for a in audios])
    return req("POST", "/api/jobs", body, h)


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
                        "stream=codec_type,width,height:format=duration", "-of", "json", path],
                       capture_output=True, text=True)
    return json.loads(r.stdout or "{}")


def mk_audio(path, dur):
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-f", "lavfi",
                    "-i", f"sine=frequency=440:duration={dur}",
                    "-ar", "44100", "-ac", "2", "-c:a", "pcm_s16le", path], check=True)
    return path


def mk_garbage(path):
    with open(path, "wb") as f:
        f.write(b"this is not a video file at all" * 100)
    return path


def main():
    import shutil
    shutil.rmtree(DATA, ignore_errors=True)
    os.makedirs(DATA, exist_ok=True)
    os.makedirs(OUT, exist_ok=True)
    ok = True
    a5 = mk_audio(f"{OUT}/a5.wav", 5)
    a7 = mk_audio(f"{OUT}/a7.wav", 7)
    a9 = mk_audio(f"{OUT}/a9.wav", 9)

    print("\n— GĐ 1: chế độ ghép (server mặc định 1 job) —")
    if not R.check(start_server({}), "server GĐ 1 khởi động"):
        return False
    table = "a5.wav, Hè năm\na7.wav\tĐông 2026\n"
    opts = {"presets": [{"id": "x_16x9"}], "quality": "fast", "volume": 100,
            "fade_out": 0, "fit_mode": "cover", "merge_mode": "video_per_audio",
            "merge_names": table}
    t0 = time.time()
    st, r = post_job(opts, [VIDEO], [a5, a7, a9])
    ok &= R.check(st == 200 and len(r.get("job_ids", [])) == 3, "3 audio × 1 video → 3 job anh em",
                  f"HTTP {st} {r}")
    if st != 200:
        return False
    ok &= R.check(r.get("variants") == 3 and r.get("files") == 3, "phản hồi kèm ước tính",
                  f"variants={r.get('variants')} files={r.get('files')}")
    jobs = [wait_job(j) for j in r["job_ids"]]
    ok &= R.check(all(j.get("status") == "done" for j in jobs), "cả 3 job XONG",
                  f"{[j.get('status') for j in jobs]} ({time.time() - t0:.1f}s)")
    ok &= R.check(all(len(j.get("children", [])) == 1 and j["children"][0].get("filename") for j in jobs),
                  "mỗi job ra 1 file có tên", str([j.get("children") for j in jobs]))
    # Mỗi file dài đúng bằng audio của nó (5s / 7s / 9s).
    for idx, (j, want) in enumerate(zip(jobs, (5.0, 7.0, 9.0))):
        key = j["children"][0]["key"]
        st2, data = req("GET", f"/api/jobs/{r['job_ids'][idx]}/download/{key}", raw=True)
        p = f"{OUT}/out_{int(want)}.mp4"
        open(p, "wb").write(data)
        info = probe(p)
        dur = float(info.get("format", {}).get("duration", 0))
        ok &= R.check(st2 == 200 and abs(dur - want) <= 0.5,
                      f"file của audio {want:.0f}s dài đúng {want:.0f}s (±0.5s)", f"duration={dur:.3f}")
        vs = next((s for s in info.get("streams", []) if s.get("codec_type") == "video"), {})
        ok &= R.check(vs.get("codec_type") == "video", "file là video (16:9)", str(vs.get("width")))
    # 2 dòng có tên riêng + 1 file không có dòng → 2 file đúng tên trong bảng +
    # 1 file theo tên nguồn đã làm sạch; KHÔNG thêm "_1"/"_2"/"_3".
    names = [j["children"][0]["filename"] for j in jobs]
    ok &= R.check(sorted(names) == sorted(["Hè năm.mp4", "Đông 2026.mp4", "a9.mp4"]),
                  "2 dòng CSV + 1 file không có dòng → 2 tên riêng + 1 tên nguồn đã làm sạch, không thêm _<stt>",
                  str(names))
    # Trùng tên sau khi làm sạch (file không có dòng tên "b9" trùng tên trong
    # bảng) → tên đi sau nhận " (2)" như quy tắc chống trùng của kho. Tên dùng
    # ở đây chưa xuất hiện ở trên để không dính quy tắc chống trùng với kho.
    b9 = mk_audio(f"{OUT}/b9.wav", 4)
    st, r = post_job(dict(opts, merge_names="a5.wav, b9\na7.wav, Tên riêng 2\n"), [VIDEO], [a5, a7, b9])
    if R.check(st == 200 and len(r.get("job_ids", [])) == 3, "bảng có tên trùng với tên nguồn → vẫn nhận 3 job", f"HTTP {st} {r}"):
        jobs_trung = [wait_job(j) for j in r["job_ids"]]
        names = [j["children"][0]["filename"] for j in jobs_trung if j.get("children")]
        ok &= R.check(all(j.get("status") == "done" for j in jobs_trung) and sorted(names) == sorted(["b9.mp4", "Tên riêng 2.mp4", "b9 (2).mp4"]),
                      "tên trùng nhau → tên đi sau thêm \" (2)\" (không có _<stt>)", str(names))
    st, r = post_job(dict(opts, merge_names="a5.wav, Hè\na5.wav, Đông"), [VIDEO], [a5, a7])
    ok &= R.check(st == 400, "bảng trùng tên file nguồn → 400", f"HTTP {st} {r}")
    st, r = post_job(dict(opts, merge_names="a5.wav Hè"), [VIDEO], [a5, a7])
    ok &= R.check(st == 400, "bảng sai dòng (thiếu dấu phẩy/tab) → 400", f"HTTP {st} {r}")
    st, r = post_job(dict(opts, merge_names="a5.wav, Trùng\na7.wav, Trùng"), [VIDEO], [a5, a7])
    ok &= R.check(st == 400, "bảng 2 nguồn ra cùng tên → 400", f"HTTP {st} {r}")
    # Sequential (mặc định): 2 audio nối tiếp → 1 file dài bằng tổng.
    st, r = post_job({"presets": [{"id": "x_16x9"}], "quality": "fast", "volume": 100,
                      "fade_out": 0, "fit_mode": "cover", "merge_mode": "sequential"}, [VIDEO], [a5, a7])
    ok &= R.check(st == 200 and len(r.get("job_ids", [])) == 1, "sequential vẫn ra 1 job", f"HTTP {st} {r}")
    j = wait_job(r["job_id"])
    key = j["children"][0]["key"]
    st2, data = req("GET", f"/api/jobs/{r['job_id']}/download/{key}", raw=True)
    p = f"{OUT}/out_seq.mp4"
    open(p, "wb").write(data)
    dur = float(probe(p).get("format", {}).get("duration", 0))
    ok &= R.check(j.get("status") == "done" and abs(dur - 12.0) <= 0.6,
                  "sequential: 5s + 7s → 1 file ≈ 12s", f"status={j.get('status')} duration={dur:.3f}")

    print("\n— GĐ 2: hàng đợi RVM_MAX_JOBS=2 —")
    if not R.check(start_server({"RVM_MAX_JOBS": "2"}), "server GĐ 2 (RVM_MAX_JOBS=2) khởi động"):
        return False
    st, q = req("GET", "/api/queue")
    ok &= R.check(st == 200 and q.get("max_jobs") == 2, "/api/queue max_jobs = 2", str(q.get("max_jobs")))
    # 4 job (audio 9s, render ~ vài giây mỗi job) — lấy mẫu running/queued liên tục.
    ids = []
    o2 = {"presets": [{"id": "x_16x9"}], "quality": "fast", "volume": 100, "fade_out": 0, "fit_mode": "cover"}
    for _ in range(4):
        st, r = post_job(o2, [VIDEO], [a9])
        ok &= R.check(st == 200, f"tạo job {len(ids) + 1} (RVM_MAX_JOBS=2)", f"HTTP {st} {r}")
        if st != 200:
            return False
        ids.append(r["job_id"])
    max_running, saw_pos = 0, False
    t0 = time.time()
    done_at = {}
    while time.time() - t0 < 240:
        st, q = req("GET", "/api/queue")
        js = q.get("jobs", [])
        running = sum(1 for j in js if j["status"] == "running")
        queued = [j for j in js if j["status"] == "queued"]
        max_running = max(max_running, running)
        if any(j.get("queue_pos") for j in queued):
            saw_pos = True
        for j in js:
            if j["status"] == "done":
                done_at.setdefault(j["id"], time.time() - t0)
        if len(done_at) == 4:
            break
        time.sleep(0.3)
    ok &= R.check(max_running <= 2, f"tối đa 2 job chạy cùng lúc (quan sát được {max_running})",
                  f"max_running={max_running}")
    ok &= R.check(max_running == 2, "đúng 2 job chạy song song (hàng đợi hoạt động thật)",
                  f"max_running={max_running}")
    ok &= R.check(saw_pos, "job đang chờ có vị trí hàng đợi (queue_pos)")
    ok &= R.check(len(done_at) == 4, "cả 4 job đều xong", f"{len(done_at)}/4 sau {time.time() - t0:.1f}s")
    # Huỷ tất cả: 3 job chậm + 1 đang chạy.
    ids = []
    for _ in range(3):
        st, r = post_job(o2, [VIDEO], [mk_audio(f"{OUT}/a12_{len(ids)}.wav", 12)])
        if st == 200:
            ids.append(r["job_id"])
    time.sleep(0.8)
    st, r = req("POST", "/api/queue/cancel-all", b"{}", {"Content-Type": "application/json"})
    js = {j["id"]: j["status"] for j in req("GET", "/api/queue")[1].get("jobs", [])}
    ok &= R.check(st == 200 and all(js.get(i) in ("cancelled", "done") for i in ids),
                  "POST /api/queue/cancel-all → mọi job chờ/chạy bị huỷ",
                  f"cancelled={r.get('cancelled')} trạng thái={[js.get(i) for i in ids]}")
    for i in ids:
        d = wait_job(i, 10)
        if d.get("status") not in ("cancelled", "done"):
            ok &= R.check(False, f"job {i[:8]} kết thúc sau huỷ", d.get("status"))

    print("\n— GĐ 3: thử lại job lỗi —")
    bad = mk_garbage(f"{OUT}/rác_video.mp4")
    st, r = post_job(o2, [bad], [a5])
    jid = r.get("job_id")
    j = wait_job(jid)
    ok &= R.check(j.get("status") == "error", "job với video rác → lỗi rõ ràng", j.get("error"))
    st, r2 = req("POST", f"/api/jobs/{jid}/retry", b"{}", {"Content-Type": "application/json"})
    ok &= R.check(st == 200, "POST /api/jobs/{id}/retry nhận (job lỗi)", f"HTTP {st} {r2}")
    j2 = wait_job(jid)
    ok &= R.check(j2.get("status") == "error", "thử lại chạy lại đúng input (lỗi giống cũ)",
                  f"{j2.get('status')}: {j2.get('error')}")
    st, r3 = req("POST", f"/api/jobs/{jid}/retry", b"{}", {"Content-Type": "application/json"})
    ok &= R.check(st == 200, "thử lại lần nữa vẫn nhận", f"HTTP {st}")
    wait_job(jid, 60)
    # Job không lỗi → không retry được.
    st, r4 = post_job(o2, [VIDEO], [a5])
    jd = wait_job(r4["job_id"])
    st, _ = req("POST", f"/api/jobs/{r4['job_id']}/retry", b"{}", {"Content-Type": "application/json"})
    ok &= R.check(jd.get("status") == "done" and st == 404,
                  "job đã xong → không thử lại được (404)", f"HTTP {st}")
    return ok


if __name__ == "__main__":
    try:
        good = main()
    finally:
        stop_server()
    good = R.summary() and good
    sys.exit(0 if good else 1)
