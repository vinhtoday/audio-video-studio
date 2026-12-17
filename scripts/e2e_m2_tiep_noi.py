#!/usr/bin/env python3
"""E2E M2 — video nền nối tiếp giữa các phần (chia phần).

Chạy server RIÊNG (cổng 3215, RVM_PART_PARALLEL=1 để huỷ giữa chừng dễ,
data dir riêng) rồi kiểm bằng khung thật:

 A. Nền video nối tiếp: clip nền 4s CÓ SỐ ĐẾM THỜI GIAN (mỗi khung khác nhau),
    audio 25s, crossfade điểm nối 0.5s → đơn vị lặp U = 3.5s.
    - Bản KHÔNG chia (giới hạn 30s) = tham chiếu: nền lặp liên tục 25s.
    - Bản CHIA (giới hạn 10s → 3 phần gần đều): khung đầu phần 2/3 phải
      khớp khung của bản không chia tại đúng s_2/s_3 (SSIM ≥ 0.9, kể cả lệch
      ±1 khung); 3 khung đầu của 3 phần PHẢI khác nhau (lỗi cũ: đều như nhau
      vì mọi phần dựng nền từ giây 0).
 B. Tắt tuỳ chọn (continuous_background=false) → phần 2 khớp PHẦN 1 ở khung
    đầu (nền lại từ đầu — hành vi cũ), và khác bản không chia tại s_2.
    parts.json của job tắt ghi cờ false, mọi pha 0.
 C. Nhạc nền nối tiếp: bgm là âm quét tần số (chirp) 8s 200→3200 Hz. Tần số
    trội ở đầu phần 2/3 của bản chia khớp bản không chia tại s_2/s_3 (±5%);
    parts.json ghi pha nhạc nền bgm_k = s_k mod 8.
 D. Tiếp tục sau khi huỷ: huỷ sau khi phần 1 xong → parts.json có đủ φ_k/cờ
    (ghi TRƯỚC khi render) → "Tiếp tục" → đủ 3 phần, nội dung GIỐNG HỆT lần
    chạy thẳng (framemd5 video + md5 audio từng phần); vân tay input đổi
    (đổi cờ/tuỳ chọn giữa hai lần) → TỪ CHỐI tiếp tục (400).
 E. Xem thử từ phần N (options.preview.part): render 10 giây đầu phần 2 xong,
    nền khác bản xem thử phần 1 (dịch pha), nhạc nền đúng tần số tại s_2;
    phần không tồn tại → lỗi rõ ràng.
 F. Thanh tiến độ: progress_scope=overall render xong; giá trị lạ → 400.
"""
import itertools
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
RUN = f"{ROOT}/e2e_run/m2"
os.makedirs(RUN, exist_ok=True)
MEDIA = os.environ.get("RVM_E2E_MEDIA", os.path.join(ROOT, "e2e_media"))
PORT = int(os.environ.get("RVM_E2E_PORT", "3215"))
BASE = f"http://127.0.0.1:{PORT}"
DATA = f"{RUN}/data"
OUT = f"{RUN}/out"
BG = f"{RUN}/nen_dem_4s.mp4"       # clip nền 4s có số đếm thời gian
AUDIO_25 = f"{RUN}/radio_25s.wav"   # audio 25s (sine 220 Hz)
BGM_8 = f"{RUN}/bgm_chirp_8s.wav"  # nhạc nền chirp 8s 200→3200 Hz
FONT = "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"
FPS = 30
U = 4.0 - 0.5  # chuỗi 4s − crossfade điểm nối 0.5s

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from e2e_lib import Report  # noqa: E402

rep = Report("M2: video nền nối tiếp giữa các phần")


# ---------------------------------------------------------------- helpers
def start_server():
    shutil.rmtree(DATA, ignore_errors=True)
    shutil.rmtree(OUT, ignore_errors=True)
    os.makedirs(OUT, exist_ok=True)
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
            return resp.status, (body if raw else json.loads(body) if body else {})
    except urllib.error.HTTPError as e:
        body = e.read()
        if raw:
            return e.code, body
        try:
            return e.code, json.loads(body)
        except Exception:
            return e.code, {"error": body[:300].decode("utf-8", "replace")}


def post_multipart(path, files, fields):
    b = "----" + uuid.uuid4().hex
    body = b""
    for name, fname, content in files:
        body += f"--{b}\r\nContent-Disposition: form-data; name=\"{name}\"; filename=\"{fname}\"\r\n".encode()
        body += b"Content-Type: application/octet-stream\r\n\r\n" + content + b"\r\n"
    for name, value in fields:
        if isinstance(value, str):
            value = value.encode("utf-8")
        body += f"--{b}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n".encode() + value + b"\r\n"
    body += f"--{b}--\r\n".encode()
    r = urllib.request.Request(BASE + path, data=body, method="POST")
    r.add_header("Content-Type", f"multipart/form-data; boundary={b}")
    try:
        with urllib.request.urlopen(r, timeout=300) as resp:
            return resp.status, json.loads(resp.read())
    except urllib.error.HTTPError as e:
        try:
            return e.code, json.loads(e.read() or b"{}")
        except Exception:
            return e.code, {}


def opts(limit, split=True, continuous=True, bgm=False, scope=None, preview_part=None):
    """Options chuẩn: custom 640×360, crossfade điểm nối 0.5s, chất lượng fast."""
    o = {
        "quality": "fast",
        "fit_mode": "cover",
        "loop_crossfade_sec": 0.5,
        "presets": [{"id": "custom", "custom_width": 640, "custom_height": 360,
                     "max_duration_sec": limit}],
        "split": {"mode": "split" if split else "cut",
                  "continuous_background": continuous},
    }
    if bgm:
        o["mix"] = {"bgm_volume": 80, "loudnorm": False}
    if scope:
        o["visuals"] = {"progress_bar": True, "progress_scope": scope, "progress_color": "#39FF14"}
    if preview_part is not None:
        o["preview"] = {"part": preview_part}
    return o


def post_job(o, audio, bgm=None):
    files = [("videos", os.path.basename(BG), open(BG, "rb").read()),
             ("audio", os.path.basename(audio), open(audio, "rb").read())]
    if bgm:
        files.append(("bgm", os.path.basename(bgm), open(bgm, "rb").read()))
    return post_multipart("/api/jobs", files, [("options", json.dumps(o, ensure_ascii=False))])


def wait_job(jid, timeout=600):
    deadline = time.time() + timeout
    status = {}
    while time.time() < deadline:
        _, status = req("GET", f"/api/jobs/{jid}", timeout=30)
        if status.get("status") in ("done", "error", "cancelled"):
            return status
        time.sleep(0.3)
    return status


def download(key, jid, path):
    from urllib.parse import quote
    st, data = req("GET", f"/api/jobs/{jid}/download/{quote(key, safe='')}", raw=True)
    if st == 200:
        with open(path, "wb") as f:
            f.write(data)
    return st


def children_of(jid):
    _, s = req("GET", f"/api/jobs/{jid}")
    return s.get("children") or []


def part_kids(jid):
    return sorted([c for c in children_of(jid) if c.get("part")],
                  key=lambda c: c["part"]["index"])


def frame(path, out_png, at=None, n=0):
    """Trích 1 khung: tại giây `at` (chính xác) hoặc khung thứ `n`."""
    if at is not None:
        cmd = ["ffmpeg", "-v", "error", "-ss", f"{at:.3f}", "-i", path,
               "-frames:v", "1", "-y", out_png]
    else:
        cmd = ["ffmpeg", "-v", "error", "-i", path, "-vf", f"select=eq(n\\,{n})",
               "-vsync", "0", "-frames:v", "1", "-y", out_png]
    subprocess.run(cmd, check=True)
    return out_png


def ssim(a, b):
    """SSIM giữa hai ảnh PNG (0..1); lỗi → -1. (ssim in ra stderr ở mức info.)"""
    r = subprocess.run(["ffmpeg", "-i", a, "-i", b, "-lavfi", "ssim", "-f", "null", "-"],
                       capture_output=True, text=True)
    import re
    m = re.search(r"SSIM.*All:([0-9.]+)", r.stderr)
    return float(m.group(1)) if m else -1.0


def ssim_best(a, path_b, at_b, jitter=(1.0 / FPS,)):
    """SSIM tốt nhất giữa ảnh `a` và khung của path_b tại at_b (chấp nhận lệch ±1 khung)."""
    best = -1.0
    for d in (0.0, *jitter, *(-j for j in jitter)):
        try:
            f = f"{OUT}/tmp_ref.png"
            frame(path_b, f, at=at_b + d)
            best = max(best, ssim(a, f))
        except Exception:
            pass
    return best


def peak_freq(path, at, win=0.2):
    """Tần số trội (Hz) trong cửa sổ `win` giây bắt đầu tại `at`."""
    r = subprocess.run(
        ["ffmpeg", "-v", "error", "-ss", f"{at:.3f}", "-t", f"{win:.3f}", "-i", path,
         "-vn", "-ac", "1", "-ar", "8000", "-f", "f32le", "-"],
        capture_output=True, check=True)
    import numpy as np
    x = np.frombuffer(r.stdout, dtype=np.float32)
    if x.size < 256:
        return 0.0
    sp = np.abs(np.fft.rfft(x * np.hanning(x.size)))
    return float(np.fft.rfftfreq(x.size, 1.0 / 8000)[int(sp.argmax())])


def make_media():
    """Clip nền 4s có số đếm thời gian (mỗi khung khác nhau) + audio."""
    if not os.path.exists(BG):
        subprocess.run(
            ["ffmpeg", "-y", "-v", "error", "-f", "lavfi",
             "-i", f"color=c=0x182848:s=640x360:r={FPS}:d=4",
             "-vf", (f"drawtext=fontfile={FONT}:text='t=%{{pts}}':fontsize=132:"
                     "fontcolor=white:borderw=6:bordercolor=black:x=(w-text_w)/2:y=(h-text_h)/2"),
             "-c:v", "libx264", "-preset", "veryfast", "-crf", "20",
             "-pix_fmt", "yuv420p", BG], check=True)
    if not os.path.exists(AUDIO_25):
        subprocess.run(["ffmpeg", "-y", "-v", "error", "-f", "lavfi",
                        "-i", "sine=frequency=220:duration=25:sample_rate=8000",
                        "-ac", "1", "-c:a", "pcm_s16le", AUDIO_25], check=True)
    if not os.path.exists(BGM_8):
        # chirp 8s, tần số tức thời f(t) = 200 + 375·t (200 → 3200 Hz).
        subprocess.run(["ffmpeg", "-y", "-v", "error", "-f", "lavfi",
                        "-i", "aevalsrc='sin(2*PI*(200*t+187.5*t*t))':d=8:s=8000",
                        "-ac", "1", "-c:a", "pcm_s16le", BGM_8], check=True)


def parts_json_of(jid):
    for root, _dirs, files in os.walk(DATA):
        for f in files:
            if f == "parts.json" and jid in root:
                with open(os.path.join(root, f), encoding="utf-8") as fh:
                    return json.load(fh)
    return None


def parts_json_path(jid):
    for root, _dirs, files in os.walk(DATA):
        for f in files:
            if f == "parts.json" and jid in root:
                return os.path.join(root, f)
    return None


def cancel_after_first_part(jid, timeout=150):
    """Đợi phần 1 xong rồi huỷ ngay (RVM_PART_PARALLEL=1 → phần 2 còn đang chạy)."""
    deadline = time.time() + timeout
    while time.time() < deadline:
        kids = part_kids(jid)
        if kids and kids[0].get("status") == "done" and kids[1].get("status") != "done":
            req("POST", f"/api/jobs/{jid}/cancel")
            return True
        _st, s = req("GET", f"/api/jobs/{jid}")
        if s.get("status") in ("done", "error", "cancelled"):
            return False
        time.sleep(0.15)
    return False


def video_md5(path):
    r = subprocess.run(["ffmpeg", "-v", "error", "-i", path, "-map", "0:v",
                        "-f", "framemd5", "-"], capture_output=True, text=True, check=True)
    import hashlib
    return hashlib.md5("\n".join(
        l for l in r.stdout.splitlines() if not l.startswith("#")).encode()).hexdigest()


def audio_md5(path):
    r = subprocess.run(["ffmpeg", "-v", "error", "-i", path, "-map", "0:a",
                        "-f", "md5", "-"], capture_output=True, text=True, check=True)
    return r.stdout.strip()


def main():
    make_media()
    proc = start_server()
    try:
        # ----------------------------------------------------------------
        # A. Nền video nối tiếp giữa các phần
        # ----------------------------------------------------------------
        print("\n[A] Video nền: khung đầu phần k khớp bản KHÔNG chia tại s_k")
        st, a = post_job(opts(limit=30), AUDIO_25)  # bản không chia (25s ≤ 30s)
        rep.check(st in (200, 201) and a.get("job_id"), "tạo job bản không chia", str(a)[:120])
        sa = wait_job(a["job_id"])
        rep.check(sa.get("status") == "done", "bản không chia xong", str(sa.get("error"))[:120])
        pa = f"{OUT}/khong_chia.mp4"
        rep.check(download(children_of(a["job_id"])[0]["key"], a["job_id"], pa) == 200,
                  "tải bản không chia")

        st, b = post_job(opts(limit=10), AUDIO_25)  # chia 3 phần gần đều
        rep.check(st in (200, 201) and b.get("job_id"), "tạo job chia 3 phần", str(b)[:120])
        sb = wait_job(b["job_id"])
        rep.check(sb.get("status") == "done", "job chia 3 phần xong", str(sb.get("error"))[:120])
        kids = part_kids(b["job_id"])
        rep.check(len(kids) == 3, "đúng 3 phần", f"{len(kids)} phần")

        starts = [c["part"]["start"] for c in kids]
        rep.check(all(abs(s - 25.0 / 3 * (i + 1)) < 0.6 for i, s in enumerate(starts[1:])),
                  "điểm cắt gần đều (25s/3)", f"s = {starts}")
        pfiles = []
        for i, c in enumerate(kids):
            p = f"{OUT}/phan{i + 1}.mp4"
            rep.check(download(c["key"], b["job_id"], p) == 200, f"tải phần {i + 1}", c["key"])
            pfiles.append(p)

        f0 = [frame(p, f"{OUT}/f_phan{i + 1}.png", n=0) for i, p in enumerate(pfiles)]
        s1 = ssim_best(f0[0], pa, 0.0)
        rep.check(s1 >= 0.9, "khung đầu phần 1 khớp bản không chia tại s_1=0", f"SSIM={s1:.3f}")
        for i in (1, 2):
            s = ssim_best(f0[i], pa, starts[i])
            rep.check(s >= 0.9, f"khung đầu phần {i + 1} khớp bản không chia tại s_{i + 1}={starts[i]:.2f}s",
                      f"SSIM={s:.3f}")
        for i, j in itertools.combinations(range(3), 2):
            s = ssim(f0[i], f0[j])
            rep.check(s < 0.9, f"khung đầu phần {i + 1} ≠ phần {j + 1} (nền đã dịch pha)", f"SSIM={s:.3f}")

        # ----------------------------------------------------------------
        # B. Tắt tuỳ chọn → hành vi cũ + manifest cờ false, pha 0
        # ----------------------------------------------------------------
        print("\n[B] Tắt continuous_background → nền lại từ đầu (hành vi cũ)")
        st, c = post_job(opts(limit=10, continuous=False), AUDIO_25)
        jid_c = c["job_id"]
        rep.check(cancel_after_first_part(jid_c), "huỷ job (tắt tuỳ chọn) sau phần 1",
                  f"status={wait_job(jid_c).get('status')}")
        mc = parts_json_of(jid_c)
        rep.check(bool(mc and mc.get("continuous_background") is False),
                  "parts.json (job tắt) ghi cờ continuous_background=false")
        if mc:
            rep.check(all(p.get("video_phase", -1) == 0.0 for p in mc.get("parts", [])),
                      "parts.json (job tắt): mọi φ = 0",
                      str([p.get("video_phase") for p in mc.get("parts", [])]))
        st, _ = req("POST", f"/api/jobs/{jid_c}/resume")
        sc = wait_job(jid_c)
        rep.check(st == 200 and sc.get("status") == "done", "job (tắt tuỳ chọn) xong",
                  str(sc.get("error"))[:120])
        kids_c = part_kids(jid_c)
        p1c, p2c = f"{OUT}/cu_phan1.mp4", f"{OUT}/cu_phan2.mp4"
        download(kids_c[0]["key"], jid_c, p1c)
        download(kids_c[1]["key"], jid_c, p2c)
        g1 = frame(p1c, f"{OUT}/cu_f1.png", n=0)
        g2 = frame(p2c, f"{OUT}/cu_f2.png", n=0)
        s_same = ssim(g1, g2)
        rep.check(s_same >= 0.9, "phần 2 bắt đầu như phần 1 (nền từ 0 — hành vi cũ)",
                  f"SSIM={s_same:.3f}")
        s_ref = ssim_best(g2, pa, starts[1])
        rep.check(s_ref < 0.9, "phần 2 (tắt) KHÔNG khớp bản không chia tại s_2", f"SSIM={s_ref:.3f}")

        # ----------------------------------------------------------------
        # C. Nhạc nền nối tiếp (chirp 8s: f(t) = 200 + 375·t)
        # ----------------------------------------------------------------
        print("\n[C] Nhạc nền: tần số trội đầu phần k khớp bản không chia tại s_k")
        st, ab = post_job(opts(limit=30, bgm=True), AUDIO_25, bgm=BGM_8)
        sab = wait_job(ab["job_id"])
        rep.check(sab.get("status") == "done", "job (bản không chia + bgm) xong",
                  str(sab.get("error"))[:120])
        fab = f"{OUT}/khong_chia_bgm.mp4"
        download(children_of(ab["job_id"])[0]["key"], ab["job_id"], fab)

        st, bb = post_job(opts(limit=10, bgm=True), AUDIO_25, bgm=BGM_8)
        jid_bb = bb["job_id"]
        rep.check(cancel_after_first_part(jid_bb), "huỷ job (chia + bgm) sau phần 1",
                  f"status={wait_job(jid_bb).get('status')}")
        mb = parts_json_of(jid_bb)
        rep.check(bool(mb and mb.get("continuous_background")), "parts.json (chia + bgm) cờ true")
        if mb:
            by_key = {p["key"]: p for p in mb.get("parts", [])}
            for i, k in enumerate(part_kids(jid_bb)):
                want = starts[i] % 8.0
                got = by_key.get(k["key"], {}).get("bgm_phase", -1)
                rep.check(abs(got - want) < 0.05,
                          f"parts.json pha nhạc nền phần {i + 1} = {want:.3f}s", f"ghi {got:.3f}")
        st, _ = req("POST", f"/api/jobs/{jid_bb}/resume")
        sbb = wait_job(jid_bb)
        rep.check(st == 200 and sbb.get("status") == "done", "job (chia + bgm) xong",
                  str(sbb.get("error"))[:120])
        kids_b = part_kids(jid_bb)
        for i in (1, 2):
            s = kids_b[i]["part"]["start"]
            pf = f"{OUT}/bgm_phan{i + 1}.mp4"
            download(kids_b[i]["key"], jid_bb, pf)
            ref = peak_freq(fab, s)
            got = peak_freq(pf, 0.0)
            rep.check(ref > 0 and abs(got - ref) / ref <= 0.05,
                      f"tần số trội đầu phần {i + 1} khớp bản không chia tại s={s:.2f}s",
                      f"bản chia {got:.0f}Hz vs không chia {ref:.0f}Hz")

        # ----------------------------------------------------------------
        # D. Tiếp tục sau khi huỷ → giống hệt lần chạy thẳng
        # ----------------------------------------------------------------
        print("\n[D] Huỷ sau phần 1 → Tiếp tục → nội dung giống lần chạy thẳng")
        st, d = post_job(opts(limit=10), AUDIO_25)
        jid = d["job_id"]
        rep.check(cancel_after_first_part(jid), "huỷ ngay sau khi phần 1 xong",
                  f"status={wait_job(jid).get('status')}")
        sd = wait_job(jid)
        rep.check(sd.get("status") == "cancelled", "job bị huỷ đúng", sd.get("status"))
        md = parts_json_of(jid)
        rep.check(bool(md), "parts.json còn sau huỷ (để Tiếp tục)")
        if md:
            rep.check(md.get("continuous_background") is True,
                      "parts.json (job huỷ) ghi cờ continuous_background=true")
            by_key = {p["key"]: p for p in md.get("parts", [])}
            for i, k in enumerate(part_kids(jid)):
                want = starts[i] % U
                got = by_key.get(k["key"], {}).get("video_phase", -1.0)
                rep.check(abs(got - want) < 0.05,
                          f"parts.json pha phần {i + 1}: φ={want:.3f}", f"ghi {got:.3f}")
        done_parts = [p for p in (md or {}).get("parts", []) if p.get("done")]
        rep.check(len(done_parts) >= 1, "parts.json giữ phần đã xong", f"{len(done_parts)} phần done")

        st, rd = req("POST", f"/api/jobs/{jid}/resume")
        rep.check(st == 200, "POST /api/jobs/{id}/resume nhận", str(rd)[:120])
        sd2 = wait_job(jid, timeout=300)
        rep.check(sd2.get("status") == "done", "tiếp tục xong đủ phần", str(sd2.get("error"))[:120])
        kids_d = part_kids(jid)
        rep.check(len(kids_d) == 3, "đủ 3 phần sau tiếp tục", f"{len(kids_d)}")
        for i, k in enumerate(kids_d):
            pf = f"{OUT}/resume_phan{i + 1}.mp4"
            download(k["key"], jid, pf)
            ok = video_md5(pf) == video_md5(pfiles[i]) and audio_md5(pf) == audio_md5(pfiles[i])
            rep.check(ok, f"phần {i + 1} sau tiếp tục GIỐNG lần chạy thẳng (nội dung)",
                      f"v={video_md5(pf)[:10]} vs {video_md5(pfiles[i])[:10]}")

        # Đổi options giữa hai lần chạy (vd: đổi cờ) → vân tay input đổi →
        # TỪ CHỐI tiếp tục. API không cho đổi options job cũ nên mô phỏng bằng
        # cách ghi vân tay khác vào parts.json — đúng điều guard này bắt.
        st2, g = post_job(opts(limit=10), AUDIO_25)
        gid = g["job_id"]
        rep.check(cancel_after_first_part(gid), "huỷ job phụ (kiểm vân tay)")
        wait_job(gid)
        mpath = parts_json_path(gid)
        rep.check(mpath is not None, "job phụ có parts.json để kiểm vân tay")
        if mpath:
            with open(mpath, encoding="utf-8") as fh:
                saved = fh.read()
            tampered = json.loads(saved)
            tampered["input_fingerprint"] = "0000deadbeef"  # = options/file đã đổi
            with open(mpath, "w", encoding="utf-8") as fh:
                json.dump(tampered, fh)
            stt, er = req("POST", f"/api/jobs/{gid}/resume")
            rep.check(stt == 400 and "Input đã đổi" in str(er),
                      "vân tay đổi (đổi cờ/tuỳ chọn) → TỪ CHỐI tiếp tục", str(er)[:120])
            with open(mpath, "w", encoding="utf-8") as fh:
                fh.write(saved)  # trả lại vân tay thật
            stt2, _ = req("POST", f"/api/jobs/{gid}/resume")
            rep.check(stt2 == 200, "trả lại vân tay gốc → tiếp tục được", f"HTTP {stt2}")
            sg2 = wait_job(gid, timeout=300)
            rep.check(sg2.get("status") == "done", "job phụ tiếp tục xong đủ phần",
                      str(sg2.get("error"))[:120])

        # ----------------------------------------------------------------
        # E. Xem thử từ phần N (options.preview.part)
        # ----------------------------------------------------------------
        print("\n[E] options.preview.part — xem thử 10s đầu phần 2 (đúng pha, bgm)")
        pv = opts(limit=10, bgm=True, preview_part=2)
        st, ev = post_multipart(
            "/api/preview",
            [("videos", os.path.basename(BG), open(BG, "rb").read()),
             ("audio", os.path.basename(AUDIO_25), open(AUDIO_25, "rb").read()),
             ("bgm", os.path.basename(BGM_8), open(BGM_8, "rb").read())],
            [("options", json.dumps(pv, ensure_ascii=False)),
             ("preset", "custom"), ("start_sec", "0")])
        rep.check(st in (200, 201) and ev.get("job_id"), "tạo bản xem thử phần 2", str(ev)[:120])
        se = wait_job(ev["job_id"])
        rep.check(se.get("status") == "done", "bản xem thử phần 2 xong", str(se.get("error"))[:120])
        pe = f"{OUT}/xem_thu_phan2.mp4"
        rep.check(download(children_of(ev["job_id"])[0]["key"], ev["job_id"], pe) == 200,
                  "tải bản xem thử phần 2")
        ref = peak_freq(fab, starts[1])
        got = peak_freq(pe, 0.0)
        rep.check(ref > 0 and abs(got - ref) / ref <= 0.05,
                  "xem thử phần 2: tần số trội đúng như bản xuất tại s_2",
                  f"{got:.0f}Hz vs {ref:.0f}Hz")

        pv1 = opts(limit=10, preview_part=1)
        st, ev1 = post_multipart(
            "/api/preview",
            [("videos", os.path.basename(BG), open(BG, "rb").read()),
             ("audio", os.path.basename(AUDIO_25), open(AUDIO_25, "rb").read())],
            [("options", json.dumps(pv1, ensure_ascii=False)),
             ("preset", "custom"), ("start_sec", "0")])
        se1 = wait_job(ev1["job_id"])
        rep.check(se1.get("status") == "done", "bản xem thử phần 1 xong",
                  str(se1.get("error"))[:120])
        pe1 = f"{OUT}/xem_thu_phan1.mp4"
        download(children_of(ev1["job_id"])[0]["key"], ev1["job_id"], pe1)
        s = ssim(frame(pe1, f"{OUT}/pv1.png", n=0), frame(pe, f"{OUT}/pv2.png", n=0))
        rep.check(s < 0.9, "xem thử phần 2 ≠ phần 1 (nền dịch pha)", f"SSIM={s:.3f}")

        st, e3 = post_multipart(
            "/api/preview",
            [("videos", os.path.basename(BG), open(BG, "rb").read()),
             ("audio", os.path.basename(AUDIO_25), open(AUDIO_25, "rb").read())],
            [("options", json.dumps(opts(limit=30, preview_part=9), ensure_ascii=False)),
             ("preset", "custom"), ("start_sec", "0")])
        rep.check(st in (200, 201), "tạo bản xem thử phần 9 (không có)", str(e3)[:80])
        se9 = wait_job(e3.get("job_id", ""))
        rep.check(se9.get("status") == "error" and "không chia phần" in (se9.get("error") or ""),
                  "phần không tồn tại → lỗi rõ", str(se9.get("error"))[:100])

        # ----------------------------------------------------------------
        # F. progress_scope: giá trị hợp lệ / lạ
        # ----------------------------------------------------------------
        print("\n[F] visuals.progress_scope")
        st, f1 = post_job(opts(limit=30, scope="overall"), AUDIO_25)
        sf1 = wait_job(f1["job_id"])
        rep.check(sf1.get("status") == "done", "progress_scope=overall render xong",
                  str(sf1.get("error"))[:120])
        bad = opts(limit=30)
        bad["visuals"] = {"progress_bar": True, "progress_scope": "toan-bo"}
        st, _ = post_job(bad, AUDIO_25)
        rep.check(st == 400, "progress_scope lạ → 400", f"HTTP {st}")
    finally:
        stop_server(proc)
    ok = rep.summary()
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
