#!/usr/bin/env python3
"""E2E K5 (mục 5) — đo RAM cực đại, số file mở và dung lượng đĩa khi xuất
NHIỀU PHẦN video (mặc định 40 phần; đặt RVM_E2E_PARTS=100 để đo "hàng trăm
phần" — lâu hơn nhưng cùng một phép đo).

Cách đo: chạy server riêng với preset tiktok_9x16 giới hạn 2 s
(presets_config.json) + audio dài đúng 2·N giây → chia tự động thành N phần
(Chỉ chia khi audio vượt giới hạn preset), rồi POST /api/jobs và lấy mẫu
/proc/<pid> của TIẾN TRÌNH SERVER cứ 100 ms trong lúc render + nén zip:
  • VmHWM (đỉnh RSS của server) và tổng RSS của cả cây (server + ffmpeg con);
  • số fd đang mở của server (xuất từng file LẦN LƯỢT khi nén zip → có trần,
    không mở đồng thời N file);
  • dung lượng thư mục workspace (đĩa tạm) lúc cao nhất và sau khi dọn.
Lấy mẫu một job 1 phần TRƯỚC làm mốc: RAM/fd của job nhiều phần không được
phình theo số phần.

Chạy: python3 scripts/e2e_resources.py
Cần: target/release/radio-video-merger (đã build release) và ffmpeg trong PATH.
"""
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.request
import uuid
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from e2e_lib import Report, ensure_media  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/radio-video-merger"
WORK = Path(tempfile.gettempdir()) / f"rvm-e2e-res-{os.getpid()}"
PARTS = int(os.environ.get("RVM_E2E_PARTS", "40"))
PART_SEC = 2.0  # preset bị hạ giới hạn xuống 2 s → mỗi phần đúng 2 s
MB = 1024 * 1024
R = Report(f"K5/5 — Tài nguyên khi xuất {PARTS} phần")
PROC = None
STOP = threading.Event()
SAMPLES = {"fds": [], "rss": [], "tree": []}
PEAKS = {"workspace": 0, "lib_during": 0, "saved": 0}


def free_port():
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    port = s.getsockname()[1]
    s.close()
    return port


def clean_env():
    env = dict(os.environ)
    for key in ("RVM_DATA_DIR", "RVM_PORT", "RVM_HOST", "RVM_PROJECTS_MAX_GB", "RUST_LOG", "RVM_MAX_JOBS", "RVM_PART_PARALLEL"):
        env.pop(key, None)
    return env


def request(base, method, path, body=None, headers=None, timeout=120, raw=False):
    h = dict(headers or {})
    if isinstance(body, (dict, list)):
        body = json.dumps(body).encode()
        h["Content-Type"] = "application/json"
    req = urllib.request.Request(base + path, data=body, method=method, headers=h)
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            payload = resp.read()
            return resp.status, (payload if raw else json.loads(payload or b"null"))
    except urllib.error.HTTPError as e:
        payload = e.read()
        if raw:
            return e.code, payload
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


# ---------------------------------------------------------------- /proc
def proc_rss(pid):
    try:
        with open(f"/proc/{pid}/statm") as f:
            return int(f.read().split()[1]) * os.sysconf("SC_PAGE_SIZE")
    except OSError:
        return 0


def proc_status(pid, key):
    try:
        with open(f"/proc/{pid}/status") as f:
            for line in f:
                if line.startswith(key):
                    return int(line.split()[1]) * 1024
    except OSError:
        pass
    return 0


def open_fds(pid):
    try:
        return len(os.listdir(f"/proc/{pid}/fd"))
    except OSError:
        return 0


def children_rss(pid):
    """Tổng RSS của mọi tiến trình con TRỰC TIẾP (ffmpeg) của server."""
    total = 0
    for p in Path("/proc").iterdir():
        if not p.name.isdigit():
            continue
        try:
            after = (p / "stat").read_text().rsplit(") ", 1)[1].split()
            if int(after[1]) == pid:  # ppid
                total += proc_rss(int(p.name))
        except (OSError, IndexError, ValueError):
            continue
    return total


def dir_bytes(path):
    total = 0
    for root, _, files in os.walk(path):
        for f in files:
            try:
                total += os.lstat(os.path.join(root, f)).st_size
            except OSError:
                pass
    return total


def du_bytes(*paths):
    """Dung lượng đĩa thật (du đếm hard-link chung inode MỘT lần); thư mục
    không có thì bỏ qua."""
    paths = [str(p) for p in paths if Path(p).exists()]
    if not paths:
        return 0
    r = subprocess.run(["du", "-sb", *paths], capture_output=True, text=True)
    try:
        return int(r.stdout.split()[0])
    except (IndexError, ValueError):
        return -1


def sampler(data_dir):
    """Lấy mẫu tài nguyên của server tới khi STOP."""
    ws = data_dir / "workspace"
    lib = data_dir / "library"
    last_ws = 0.0
    while not STOP.is_set():
        pid = PROC.pid
        SAMPLES["fds"].append(open_fds(pid))
        rss, hwm = proc_status(pid, "VmRSS:"), proc_status(pid, "VmHWM:")
        SAMPLES["rss"].append((rss, hwm))
        SAMPLES["tree"].append(rss + children_rss(pid))
        if time.time() - last_ws >= 1.5:
            last_ws = time.time()
            ws_b, lib_b = dir_bytes(ws), dir_bytes(lib)
            PEAKS["workspace"] = max(PEAKS["workspace"], ws_b)
            PEAKS["lib_during"] = max(PEAKS["lib_during"], lib_b)
            # Byte "được tiết kiệm" nhờ hard link: tổng kích thước file − đĩa thật (du).
            PEAKS["saved"] = max(PEAKS["saved"], ws_b + lib_b - du_bytes(ws, lib))
        time.sleep(0.1)


def sample_run(fn):
    """Chạy fn (job) dưới máy lấy mẫu → trả kết quả của fn."""
    SAMPLES.update({"fds": [], "rss": [], "tree": []})
    STOP.clear()
    t = threading.Thread(target=sampler, args=(DATA,), daemon=True)
    t.start()
    try:
        return fn()
    finally:
        STOP.set()
        t.join(2)


def wait_job(base, job_id, limit=1800):
    deadline = time.time() + limit
    status = {}
    while time.time() < deadline:
        _, status = request(base, "GET", f"/api/jobs/{job_id}")
        if status.get("status") in ("done", "error", "cancelled"):
            return status
        time.sleep(0.5)
    return status


def main():
    global PROC, DATA
    shutil.rmtree(WORK, ignore_errors=True)
    WORK.mkdir(parents=True)
    media = ensure_media()
    audio_big = WORK / "a_long.mp3"
    total_sec = PARTS * PART_SEC  # n = ceil((D − 0.5)/2 s) = N phần, mỗi phần đúng 2 s
    subprocess.run(["ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i",
                    f"sine=frequency=440:duration={total_sec:g}", "-ac", "2", "-ar", "44100",
                    "-c:a", "libmp3lame", "-b:a", "128k", str(audio_big)], check=True)
    DATA = WORK / "data"
    DATA.mkdir(parents=True)
    # Hạ giới hạn preset xuống 2 s: chia phần chỉ xảy ra khi audio vượt giới hạn.
    cfg = WORK / "cfg"
    cfg.mkdir()
    (cfg / "presets_config.json").write_text(json.dumps({"presets": {"tiktok_9x16": {"max_duration_sec": int(PART_SEC)}}}), encoding="utf-8")
    port = free_port()
    env = clean_env()
    env.update({"RVM_DATA_DIR": str(DATA), "RVM_PORT": str(port), "RVM_HOST": "127.0.0.1", "RVM_MAX_JOBS": "1"})
    log = open(WORK / "server.log", "w")
    PROC = subprocess.Popen([str(BIN)], cwd=str(cfg), env=env, stdout=log, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
    base = f"http://127.0.0.1:{port}"
    for _ in range(80):
        time.sleep(0.5)
        try:
            if request(base, "GET", "/api/presets")[0] == 200:
                break
        except Exception:
            pass
    else:
        PROC.kill()
        raise RuntimeError("server không khởi động được")
    try:
        hard_links = True
        try:
            os.link(audio_big, DATA / "link-probe")
            os.unlink(DATA / "link-probe")
        except OSError:
            hard_links = False

        def post_job(opts, audio):
            body, ctype = multipart([("options", json.dumps(opts, ensure_ascii=False))],
                                     [("videos", f"{media}/v1.mp4"), ("audio", str(audio))])
            return request(base, "POST", "/api/jobs", body, {"Content-Type": ctype}, timeout=300)

        # Giới hạn 2 s của preset → dùng strategy "none" để job mốc chỉ ra 1 file.
        def small():
            st, resp = post_job({"presets": [{"id": "tiktok_9x16"}], "quality": "fast", "volume": 100, "fade_out": 0,
                                 "fit_mode": "cover", "encoder": "auto", "output_name": "Mốc 1 phần",
                                 "split": {"mode": "split", "strategy": "none"}}, f"{media}/a6.wav")
            assert st == 200, f"POST job nhỏ → {st} {str(resp)[:200]}"
            return wait_job(base, resp["job_ids"][0], limit=180)

        s0 = sample_run(small)
        if not R.check(s0.get("status") == "done", "job mốc (1 phần) xong", str(s0.get("status"))):
            return False
        hwm_small = max(h for _, h in SAMPLES["rss"])
        fds_small = max(SAMPLES["fds"])
        tree_small = max(SAMPLES["tree"])
        print(f"  mốc 1 phần: VmHWM {hwm_small / MB:.1f} MB · đỉnh RSS cả cây {tree_small / MB:.1f} MB · fd tối đa {fds_small}")

        def big():
            st, resp = post_job({"presets": [{"id": "tiktok_9x16"}], "quality": "fast", "volume": 100, "fade_out": 0,
                                 "fit_mode": "cover", "encoder": "auto", "output_name": f"{PARTS} phần",
                                 "split": {"mode": "split"}}, audio_big)
            assert st == 200, f"POST job {PARTS} phần → {st} {str(resp)[:200]}"
            t0 = time.time()
            done = wait_job(base, resp["job_ids"][0], limit=3600)
            done["_secs"] = time.time() - t0
            return done

        t0 = time.time()
        s1 = sample_run(big)
        secs = s1.get("_secs", time.time() - t0)
        ok = R.check(s1.get("status") == "done", f"job {PARTS} phần xong ({secs:.0f} s, {secs / PARTS:.1f} s/ phần)",
                     f"{s1.get('status')} {s1.get('error') or ''} notes={s1.get('notes')}")
        kids = s1.get("children", [])
        ok &= R.check(len(kids) == PARTS and all(c["status"] == "done" and c.get("filename") for c in kids),
                      f"đúng {PARTS} job con, mọi phần có file", f"{len(kids)} phần")
        ok &= R.check(bool(s1.get("has_zip")), "có zip để tải")

        hwm_big = max(h for _, h in SAMPLES["rss"])
        fds_big = max(SAMPLES["fds"])
        tree_big = max(SAMPLES["tree"])
        growth = hwm_big - hwm_small
        print(f"  {PARTS} phần: VmHWM {hwm_big / MB:.1f} MB (+{growth / MB:.1f} MB so với mốc) · đỉnh RSS cả cây "
              f"{tree_big / MB:.1f} MB · fd tối đa {fds_big} (mốc {fds_small})")
        ok &= R.check(growth <= 48 * MB, f"RAM server không phình theo số phần: VmHWM tăng ≤ 48 MB (+{growth / MB:.1f} MB)")
        ok &= R.check(fds_big <= fds_small + 24, f"số file mở có trần: ≤ mốc + 24 fd ({fds_big})", f"{fds_big} vs {fds_small}")

        # Zip tải về: đủ N entry, CRC đúng — nén từng file một lúc nên RAM không phình.
        jid = s1["id"]
        st, blob = request(base, "GET", f"/api/jobs/{jid}/download", raw=True, timeout=300)
        zpath = WORK / "out.zip"
        zpath.write_bytes(blob)
        with zipfile.ZipFile(zpath) as z:
            names = z.namelist()
            bad = z.testzip()
        ok &= R.check(st == 200 and len(names) == PARTS and bad is None, "zip tải về: đủ phần, CRC từng entry đúng",
                      f"HTTP {st} {len(names)} entry, hỏng: {bad}")
        # File đầu của job trong Kho.
        st, lib = request(base, "GET", "/api/library")
        mine = [f for f in lib.get("items", []) if f.get("job_id") == jid]
        ok &= R.check(len(mine) == PARTS, f"Kho có đúng {PARTS} file của job", f"{len(mine)}")

        # ---- Đĩa: workspace lúc cao nhất / sau khi dọn; kho của đúng job này.
        ws = DATA / "workspace"
        lib_dir = DATA / "library"
        job_ws, job_lib = ws / jid, lib_dir / jid
        after_ws = dir_bytes(job_ws)
        job_lib_bytes = dir_bytes(job_lib)
        outputs_total = sum(f["size"] for f in mine)
        zip_bytes = zpath.stat().st_size
        disk_both = du_bytes(job_ws, job_lib)
        print(f"  đĩa: workspace đỉnh {PEAKS['workspace'] / MB:.1f} MB → sau dọn {after_ws / MB:.1f} MB (output + zip) · "
              f"output {outputs_total / MB:.1f} MB · zip {zip_bytes / MB:.1f} MB · workspace+kho của job trên đĩa {disk_both / MB:.1f} MB "
              f"(tổng kích thước file {(after_ws + job_lib_bytes) / MB:.1f} MB) · hard-link: {'có' if hard_links else 'không'}")
        ok &= R.check(PEAKS["workspace"] >= outputs_total, "đo được workspace lúc render (có file phần)", f"{PEAKS['workspace'] / MB:.1f} MB")
        ok &= R.check(after_ws <= zip_bytes + outputs_total + MB, "sau khi xong workspace chỉ còn output + zip (đã dọn trung gian)",
                      f"{after_ws / MB:.1f} MB vs {(zip_bytes + outputs_total) / MB:.1f} MB")
        ok &= R.check(job_lib_bytes == outputs_total, "Kho của job đúng bằng tổng output (không thừa file)", f"{job_lib_bytes / MB:.2f} vs {outputs_total / MB:.2f} MB")
        if hard_links:
            ok &= R.check(PEAKS["lib_during"] > 0 and PEAKS["saved"] >= 0.8 * PEAKS["lib_during"],
                          "lúc render: bản lưu vào Kho là hard-link của output còn trong workspace (đĩa không tăng gấp đôi)",
                          f"tiết kiệm {PEAKS['saved'] / MB:.1f} MB trong khi kho có tới {PEAKS['lib_during'] / MB:.1f} MB")
            ok &= R.check(disk_both <= after_ws + job_lib_bytes // 2,
                          "sau khi xong: workspace + kho của job không chiếm đĩa hai lần (du ≤ output + zip + nửa kho)",
                          f"du {disk_both / MB:.1f} MB vs workspace {after_ws / MB:.1f} MB + kho {job_lib_bytes / MB:.1f} MB")
        # Dọn: xoá job → workspace trống, Kho vẫn còn.
        st, _ = request(base, "DELETE", f"/api/jobs/{jid}")
        after_del = dir_bytes(ws)
        ok &= R.check(st == 200 and after_del <= MB, "xoá job → workspace trống", f"HTTP {st} {after_del / MB:.2f} MB")
        st, lib = request(base, "GET", "/api/library")
        ok &= R.check(sum(1 for f in lib.get("items", []) if f.get("job_id") == jid) == PARTS, "xoá job không đụng file trong Kho")
        return ok
    finally:
        if PROC.poll() is None:
            PROC.terminate()
            try:
                PROC.wait(15)
            except Exception:
                PROC.kill()


DATA = None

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
