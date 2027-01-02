#!/usr/bin/env python3
"""E2E K5 — Lô dự án trên web (Batch Dashboard, API /api/batches) + giao diện.

Kiểm tra:
  1. Tạo lô từ nhiều dự án → 201 kèm trạng thái trực tiếp (mọi dự án chờ/chạy,
     mỗi dự án có job_ids). RVM_MAX_JOBS=1 → chạy lần lượt; poll
     GET /api/batches/{id} tới khi xong: done = số dự án, tiến độ 100, file có
     trong Kho video; batches.json (version 1) lưu trạng thái đã kết thúc.
  2. Request sai (không có slug / slug lạ / dự án không tồn tại / preset lạ /
     id lô không có) → 400 hoặc 404 rõ ràng và KHÔNG tạo lô mới. Lô còn job
     chạy → DELETE bị từ chối 409.
  3. Huỷ cả lô đang chạy → mọi dự án dừng (đã huỷ); "Tiếp tục" xếp lại dự án
     chưa xong → chạy tới xong; lô đã xong trước đó không bị đụng.
  4. Tắt app giữa chừng (SIGKILL) → mở lại cùng thư mục dữ liệu: dự án dở dang
     hiện `interrupted`, KHÔNG tự chạy lại; "Tiếp tục" render lại → xong, file
     trong Kho không bị trùng tên.
  5. Xoá lô → 200 rồi 404; tài sản giao diện (/static/js/batch.js, #card-batch,
     #btn-project-batch, #project-select-all) phục vụ được.

Chạy: python3 scripts/e2e_k5_batch_dashboard.py
Cần: target/release/radio-video-merger (đã build release) và ffmpeg trong PATH.
"""
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
import uuid
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from e2e_lib import Report, ensure_media  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/radio-video-merger"
WORK = Path(tempfile.gettempdir()) / f"rvm-e2e-k5-{os.getpid()}"
R = Report("K5 — Lô dự án (Batch Dashboard)")
LIVE = ("queued", "running")


def free_port():
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    port = s.getsockname()[1]
    s.close()
    return port


def clean_env():
    env = dict(os.environ)
    for key in ("RVM_DATA_DIR", "RVM_PORT", "RVM_HOST", "RVM_PROJECTS_MAX_GB", "RUST_LOG", "RVM_MAX_JOBS"):
        env.pop(key, None)
    return env


def start_server(data, extra_env=None):
    """Chạy server trên cổng tự do với `data` làm thư mục dữ liệu (tạo mới hoặc
    tái dùng thư mục cũ để mô phỏng mở lại app). Trả (base, proc)."""
    data.mkdir(parents=True, exist_ok=True)
    port = free_port()
    env = clean_env()
    env.update({"RVM_DATA_DIR": str(data), "RVM_PORT": str(port), "RVM_HOST": "127.0.0.1"})
    env.update(extra_env or {})
    log = open(WORK / f"server-{port}-{int(time.time())}.log", "w")
    proc = subprocess.Popen([str(BIN)], env=env, stdout=log, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
    base = f"http://127.0.0.1:{port}"
    for _ in range(80):
        time.sleep(0.5)
        try:
            if request(base, "GET", "/api/presets")[0] == 200:
                return base, proc
        except Exception:
            pass
    proc.kill()
    raise RuntimeError(f"server không khởi động được trên cổng {port}")


def stop(proc):
    if proc.poll() is None:
        proc.terminate()
        try:
            proc.wait(15)
        except Exception:
            proc.kill()


def request(base, method, path, body=None, headers=None, timeout=60):
    h = dict(headers or {})
    if isinstance(body, (dict, list)):
        body = json.dumps(body).encode()
        h["Content-Type"] = "application/json"
    req = urllib.request.Request(base + path, data=body, method=method, headers=h)
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            payload = resp.read()
            return resp.status, json.loads(payload or b"null")
    except urllib.error.HTTPError as e:
        payload = e.read()
        try:
            return e.code, json.loads(payload or b"null")
        except Exception:
            return e.code, payload.decode("utf-8", "replace")


def multipart(fields, files):
    boundary = "----e2e" + uuid.uuid4().hex
    out = bytearray()
    for name, value in fields:
        out += f'--{boundary}\r\nContent-Disposition: form-data; name="{name}"\r\n\r\n{value}\r\n'.encode()
    for name, path in files:
        out += f'--{boundary}\r\nContent-Disposition: form-data; name="{name}"; filename="{Path(path).name}"\r\n'.encode()
        out += b"Content-Type: application/octet-stream\r\n\r\n"
        out += Path(path).read_bytes() + b"\r\n"
    out += f"--{boundary}--\r\n".encode()
    return bytes(out), f"multipart/form-data; boundary={boundary}"


def create_project(base, name, presets, audio, output_name):
    options = {"presets": [{"id": p} for p in presets], "quality": "fast", "volume": 100, "fade_out": 0,
               "fit_mode": "cover", "encoder": "auto", "output_name": output_name}
    body, ctype = multipart([("name", name), ("options", json.dumps(options, ensure_ascii=False))],
                            [("videos", f"{os.path.dirname(audio)}/v1.mp4"), ("audio", audio)])
    return request(base, "POST", "/api/projects", body, {"Content-Type": ctype}, timeout=300)


def wait_batch(base, bid, limit=240, until_live=False):
    """Poll lô tới khi mọi dự án dừng (hoặc, `until_live`, tới khi có dự án đang chạy)."""
    deadline = time.time() + limit
    view, saw_running = {}, False
    while time.time() < deadline:
        st, view = request(base, "GET", f"/api/batches/{bid}")
        if st != 200:
            time.sleep(0.5)
            continue
        if view.get("running"):
            saw_running = True
        live = view.get("queued", 0) + view.get("running", 0)
        if until_live and view.get("running"):
            return view, True
        if not until_live and live == 0:
            return view, saw_running
        time.sleep(0.5)
    return view, saw_running


def library_files(base):
    st, listing = request(base, "GET", "/api/library")
    assert st == 200, f"GET /api/library → {st} {listing}"
    return [f["file"] for f in listing.get("items", [])], [f.get("display_name") for f in listing.get("items", [])]


def job_children(base, job_id):
    st, job = request(base, "GET", f"/api/jobs/{job_id}")
    assert st == 200, f"GET /api/jobs/{job_id} → {st}"
    return job


def main():
    shutil.rmtree(WORK, ignore_errors=True)
    WORK.mkdir(parents=True)
    media = ensure_media()
    a1, a30 = f"{media}/a1.wav", f"{media}/a30s.wav"
    data = WORK / "data"
    base, proc = start_server(data, {"RVM_MAX_JOBS": "1"})
    procs = [proc]
    try:
        print("\n— 1. Tạo lô từ nhiều dự án, theo dõi tới khi xong —")
        st, pa = create_project(base, "Kênh đêm", ["tiktok_9x16"], a1, "Chương trình A")
        st2, pb = create_project(base, "Kênh sáng", ["tiktok_9x16", "x_16x9"], a1, "Chương trình B")
        if not R.check(st == 201 and st2 == 201 and pa.get("slug") and pb.get("slug"), "tạo 2 dự án (1 preset / 2 preset)",
                       f"HTTP {st}/{st2} {str(pa)[:120]} {str(pb)[:120]}"):
            return False
        sa, sb = pa["slug"], pb["slug"]
        st, view = request(base, "POST", "/api/batches", {"slugs": [sa, sb]})
        R.check(st == 201 and view.get("total") == 2 and view.get("done") == 0, "POST /api/batches → 201 BatchView (total 2)",
                f"HTTP {st} {str(view)[:200]}")
        if st != 201:
            return False
        bid = view["id"]
        proj = {p["slug"]: p for p in view["projects"]}
        R.check(all(p["status"] in LIVE for p in view["projects"]), "mọi dự án chờ/chạy ngay sau khi tạo lô",
                str([(p["slug"], p["status"]) for p in view["projects"]]))
        # Job = biến thể ghép (mỗi dự án 1 video → 1 job); preset là job con trong job đó.
        R.check(len(proj[sa]["job_ids"]) == 1 and len(proj[sb]["job_ids"]) == 1 and all(len(j) >= 32 for j in proj[sa]["job_ids"] + proj[sb]["job_ids"]),
                "job_ids: mỗi dự án 1 job (biến thể ghép), id hợp lệ", f"{proj[sa]['job_ids']} / {proj[sb]['job_ids']}")
        R.check([p["slug"] for p in view["projects"]] == [sa, sb], "giữ thứ tự dự án đã chọn")

        view, saw_running = wait_batch(base, bid)
        R.check(saw_running, "có lúc dự án `running` + tiến độ > 0 khi poll", "")
        R.check(view.get("done") == 2 and view.get("queued", 0) == 0 and view.get("running", 0) == 0 and view.get("progress") == 100,
                "lô xong: done = 2, tiến độ 100%", str({k: view.get(k) for k in ("done", "failed", "queued", "running", "progress")}))
        for p in view["projects"]:
            R.check(p["status"] == "done" and p["progress"] == 100 and p["done_count"] == p["total_count"] and p["total_count"] > 0,
                    f"dự án {p['name']!r} done {p['done_count']}/{p['total_count']} file", str(p)[:160])
            for jid in p["job_ids"]:
                job = job_children(base, jid)
                R.check(job["status"] == "done" and all(c["status"] == "done" and c.get("filename") for c in job["children"]),
                        f"job {jid[:8]} xong, mọi job con có file", job["status"])
        _, displays = library_files(base)
        R.check(any("Chương trình A" in (d or "") for d in displays) and any("Chương trình B" in (d or "") for d in displays),
                "file của cả hai dự án có trong Kho video", str(displays)[:200])

        st, listing = request(base, "GET", "/api/batches")
        rows = listing.get("batches", [])
        R.check(st == 200 and rows and rows[0]["id"] == bid and rows[0]["done"] == 2 and rows[0]["total"] == 2,
                "GET /api/batches: lô ở đầu danh sách kèm tóm tắt done = 2", f"HTTP {st} {str(rows)[:160]}")
        stored = json.loads((data / "batches.json").read_text(encoding="utf-8"))
        R.check(stored.get("version") == 1 and len(stored["batches"]) >= 1 and
                all(p["status"] == "done" for p in stored["batches"][0]["projects"]),
                "batches.json (version 1) ghi trạng thái đã kết thúc", str(stored)[:160])

        print("\n— 2. Request sai → 400/404, không tạo lô mới —")
        n_before = len(rows)
        # Thiếu hẳn trường `slugs` → axum từ chối body (422) trước khi vào handler; các
        # trường hợp khác vào handler → 400 với lý do rõ.
        for label, body, want in [
            ("không có slug", {}, (400, 422)),
            ("slug rỗng", {"slugs": []}, (400,)),
            ("slug lạ", {"slugs": ["khong-co"]}, (400,)),
            ("slug không hợp lệ", {"slugs": ["AB C!"]}, (400,)),
            ("dự án không tồn tại", {"slugs": [sa, "khong-co"]}, (400,)),
            ("preset lạ", {"slugs": [sa], "presets": ["khong-co"]}, (400,)),
            ("preset rỗng", {"slugs": [sa], "presets": ["  "]}, (400,)),
        ]:
            st, resp = request(base, "POST", "/api/batches", body)
            R.check(st in want and "error" in json.dumps(resp, ensure_ascii=False), f"POST {label} → {want}",
                    f"HTTP {st} {str(resp)[:120]}")
        st, resp = request(base, "GET", "/api/batches/khong-co")
        R.check(st == 404, "GET lô không có → 404", f"HTTP {st}")
        st, resp = request(base, "POST", "/api/batches/khong-co/resume")
        R.check(st == 404, "POST resume lô không có → 404", f"HTTP {st}")
        st, resp = request(base, "POST", f"/api/batches/{bid}/resume")
        R.check(st == 400, "resume lô đã xong hết → 400 (không có gì để tiếp tục)", f"HTTP {st} {str(resp)[:100]}")
        st, listing = request(base, "GET", "/api/batches")
        R.check(len(listing["batches"]) == n_before, "sau các request sai số lô không đổi", f"{len(listing['batches'])}")

        print("\n— 3. Huỷ lô đang chạy rồi tiếp tục —")
        st, pc = create_project(base, "Kênh dài", ["tiktok_9x16"], a30, "Chương trình dài")
        sc = pc.get("slug")
        R.check(st == 201 and sc, "tạo dự án dài (30 s)", f"HTTP {st} {str(pc)[:120]}")
        st, view = request(base, "POST", "/api/batches", {"slugs": [sc]})
        R.check(st == 201 and view["total"] == 1, "tạo lô 1 dự án dài", f"HTTP {st}")
        bid2 = view["id"]
        view, _ = wait_batch(base, bid2, until_live=True, limit=60)
        R.check(bool(view.get("running")), "dự án dài đang chạy", str({k: view.get(k) for k in ("queued", "running")}))
        st, resp = request(base, "DELETE", f"/api/batches/{bid2}")
        R.check(st == 409, "DELETE lô còn job chạy → 409", f"HTTP {st} {str(resp)[:100]}")
        st, resp = request(base, "POST", f"/api/batches/{bid2}/cancel")
        R.check(st == 200 and resp.get("cancelled", 0) >= 1, "POST /cancel → 200, huỷ ≥ 1 job", f"HTTP {st} {str(resp)[:120]}")
        view, _ = wait_batch(base, bid2, limit=60)
        p0 = view["projects"][0]
        R.check(p0["status"] in ("cancelled", "error", "done") and view.get("queued", 0) == 0 and view.get("running", 0) == 0,
                "sau huỷ: mọi dự án dừng (không còn chờ/chạy)", str([(p["status"]) for p in view["projects"]]))
        if p0["status"] != "done":
            old_jobs = set(p0["job_ids"])
            # Bấm đúp "Tiếp tục": hai request cùng lúc → đúng MỘT lượt xếp hàng (request sau 400).
            import threading
            outcomes = []
            def fire():
                st_, body_ = request(base, "POST", f"/api/batches/{bid2}/resume", timeout=120)
                outcomes.append((st_, body_))
            threads = [threading.Thread(target=fire) for _ in range(2)]
            for t in threads: t.start()
            for t in threads: t.join()
            oks = [b for st_, b in outcomes if st_ == 200]
            bad = [b for st_, b in outcomes if st_ != 200]
            codes = sorted(st_ for st_, _ in outcomes)
            R.check(codes == [200, 400], "Tiếp tục ×2 cùng lúc → đúng một lượt xếp hàng, request kia 400", f"{codes}")
            if codes != [200, 400]:
                # Thất bại thì vẫn chạy tiếp bằng một request đơn để các bước sau có nghĩa.
                st_, view_ = request(base, "POST", f"/api/batches/{bid2}/resume")
                oks = [view_] if st_ == 200 else oks
            st, view = 200, oks[0]
            R.check(view["projects"][0]["status"] in LIVE, "POST /resume → dự án chưa xong được xếp lại", str(view)[:160])
            R.check(bool(set(view["projects"][0]["job_ids"]) - old_jobs), "resume tạo job mới (không dùng lại job đã huỷ)")
            view, _ = wait_batch(base, bid2)
            R.check(view.get("done") == 1 and view["projects"][0]["progress"] == 100, "dự án dài chạy tiếp tới xong",
                    str({k: view.get(k) for k in ("done", "failed", "queued", "running")}))
        st, view = request(base, "GET", f"/api/batches/{bid}")
        R.check(view.get("done") == 2, "lô trước đó vẫn done = 2 (không bị đụng khi huỷ/tiếp tục lô khác)", str(view.get("done")))
        _, displays = library_files(base)
        R.check(sum(1 for d in displays if "Chương trình dài" in (d or "")) == 1, "dự án dài có đúng 1 file trong Kho (không trùng)", str(displays)[:200])

        print("\n— 4. Tắt app giữa chừng → mở lại → interrupted → tiếp tục —")
        st, pd = create_project(base, "Kênh dài 2", ["tiktok_9x16"], a30, "Chương trình dài 2")
        sd = pd.get("slug")
        R.check(st == 201 and sd, "tạo dự án dài 2", f"HTTP {st} {str(pd)[:120]}")
        st, view = request(base, "POST", "/api/batches", {"slugs": [sd]})
        bid3 = view["id"]
        R.check(st == 201 and view["total"] == 1, "tạo lô 1 dự án dài 2", f"HTTP {st}")
        view, _ = wait_batch(base, bid3, until_live=True, limit=60)
        R.check(bool(view.get("running")), "dự án dài 2 đang chạy", "")
        old_jobs = set(view["projects"][0]["job_ids"])
        proc.kill()  # SIGKILL: mô phỏng cúp điện / app bị tắt đột ngột
        proc.wait(10)
        print("  (đã SIGKILL server; mở lại cùng thư mục dữ liệu)")
        base, proc = start_server(data, {"RVM_MAX_JOBS": "1"})
        procs.append(proc)
        st, queue = request(base, "GET", "/api/queue")
        R.check(st == 200 and not queue.get("jobs"), "sau khi mở lại: hàng đợi rỗng (không tự chạy lại)", str(queue)[:120])
        st, view = request(base, "GET", f"/api/batches/{bid3}")
        p0 = view["projects"][0]
        R.check(st == 200 and p0["status"] == "interrupted" and view.get("interrupted") == 1 and view.get("queued", 0) == 0 and view.get("running", 0) == 0,
                "dự án dở dang hiện `interrupted` sau khi mở lại", str(p0)[:160])
        R.check(set(p0["job_ids"]) == old_jobs, "giữ job_ids của lần chạy trước (để đối chiếu)", str(p0["job_ids"]))
        st, view = request(base, "GET", f"/api/batches/{bid}")
        R.check(view.get("done") == 2, "lô đã xong trước đó vẫn `done` sau khi mở lại", str({k: view.get(k) for k in ("done", "interrupted")}))
        st, listing = request(base, "GET", "/api/batches")
        R.check(any(b["id"] == bid3 and b.get("interrupted") == 1 for b in listing["batches"]), "GET /api/batches: lô dở dang có interrupted = 1",
                str([(b["id"] == bid3, b.get("interrupted")) for b in listing["batches"]]))
        st, view = request(base, "POST", f"/api/batches/{bid3}/resume")
        R.check(st == 200 and view["projects"][0]["status"] in LIVE and bool(set(view["projects"][0]["job_ids"]) - old_jobs),
                "resume sau khi mở lại → xếp lại job mới từ input đã lưu", f"HTTP {st} {str(view)[:160]}")
        view, _ = wait_batch(base, bid3)
        R.check(view.get("done") == 1 and view["projects"][0]["progress"] == 100, "dự án dài 2 chạy tiếp tới xong",
                str({k: view.get(k) for k in ("done", "failed", "queued", "running", "interrupted")}))
        _, displays = library_files(base)
        R.check(sum(1 for d in displays if "Chương trình dài 2" in (d or "")) == 1, "dự án dài 2 có đúng 1 file trong Kho (không trùng sau gián đoạn)",
                str([d for d in displays if "dài 2" in (d or "")]))
        stored = json.loads((data / "batches.json").read_text(encoding="utf-8"))
        R.check(all(b["projects"][0]["status"] == "done" for b in stored["batches"] if len(b["projects"]) == 1 and b["projects"][0]["slug"] in (sc, sd)),
                "batches.json ghi `done` cho các dự án đã xong sau khi tiếp tục", str(stored)[:200])

        print("\n— 5. Xoá lô + tài sản giao diện —")
        st, resp = request(base, "DELETE", f"/api/batches/{bid3}")
        R.check(st == 200 and resp.get("deleted") is True, "DELETE lô đã dừng → 200 {deleted: true}", f"HTTP {st} {str(resp)[:100]}")
        st, resp = request(base, "GET", f"/api/batches/{bid3}")
        R.check(st == 404, "GET lô đã xoá → 404", f"HTTP {st}")
        st, listing = request(base, "GET", "/api/batches")
        R.check(all(b["id"] != bid3 for b in listing["batches"]) and len(listing["batches"]) == 2, "danh sách còn đúng 2 lô", str(len(listing.get("batches", []))))
        _, displays = library_files(base)
        R.check(any("Chương trình dài 2" in (d or "") for d in displays), "xoá lô không đụng file đã xuất trong Kho", str(displays)[:160])
        req = urllib.request.Request(base + "/static/js/batch.js")
        with urllib.request.urlopen(req, timeout=30) as resp:
            js = resp.read().decode("utf-8")
        R.check(resp.status == 200 and "export async function trackBatch" in js and "export async function initBatch" in js, "/static/js/batch.js phục vụ được")
        req = urllib.request.Request(base + "/")
        with urllib.request.urlopen(req, timeout=30) as resp:
            html = resp.read().decode("utf-8")
        R.check(all(s in html for s in ('id="card-batch"', 'id="batch-list"', 'id="batch-resume"', 'id="batch-cancel"', 'id="batch-delete"',
                                       'id="btn-project-batch"', 'id="project-select-all"')), "index.html có thẻ Lô dự án + nút chọn dự án")
        R.check('js/batch.js' not in html and "/static/js/main.js" in html, "batch.js nạp qua main.js (module), không có thẻ script riêng")
        return True
    finally:
        for p in procs:
            stop(p)


if __name__ == "__main__":
    if not BIN.exists():
        print(f"Thiếu {BIN} — build release trước: cargo build --release")
        sys.exit(2)
    ok = False
    try:
        ok = main()
    except Exception as e:  # noqa: BLE001
        R.check(False, "ngoài lệ", repr(e))
    ok = R.summary() and ok
    if ok:
        shutil.rmtree(WORK, ignore_errors=True)
    else:
        print(f"\nGiữ thư mục làm việc để xem lại: {WORK}")
    sys.exit(0 if ok else 1)
