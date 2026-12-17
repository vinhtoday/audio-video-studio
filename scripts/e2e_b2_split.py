#!/usr/bin/env python3
"""E2E B2 — "Tự chia phần" khi audio dài hơn max_duration_sec của preset.

Chạy server RIÊNG (cổng 3202, CWD = e2e_run/b2 có presets_config.json ép
giới hạn 10s cho 2 preset, data dir riêng) rồi kiểm qua HTTP + ffprobe:

 A. Audio 25s (tone) + preset giới hạn 10s, mode split → 3 file, tổng ≈ 25s,
    mỗi file ≤ 10s (ffprobe); fade ở điểm cắt; video lặp từ đầu cho mỗi phần;
    tiến độ cha không lùi; zip (1 preset → entry phẳng).
 B. Audio có im lặng gần mốc → cắt tại im lặng (biến children.part).
 C. Mode cut (hành vi cũ) → 1 file 10s.
 D. 2 preset → 6 file, zip gom thư mục <preset>/.
 E. Nhãn "Phần i/n" bật → có thêm chữ trắng trên khung so với bản không nhãn.
 F. Điểm kéo tay: dùng đúng; tay không hợp lệ → về tự động + job.error.
 G. Huỷ job đang chia phần → cancelled, không còn ffmpeg.
 H. Validate: mode lạ / điểm cắt âm → 400.
 I. Audio ngắn hơn giới hạn → không chia.
 J. Phụ đề dời theo phần (frame trong phần 3 có câu phụ đề).
 K. API tải theo khoá phần + Kho liệt kê đúng.
"""
import array
import io
import json
import os
import shutil
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid
import zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))  # thư mục gốc repo (chứa Cargo.toml)
BIN = f"{ROOT}/target/release/radio-video-merger"
RUN = f"{ROOT}/e2e_run/b2"
os.makedirs(RUN, exist_ok=True)
MEDIA = os.environ.get("RVM_E2E_MEDIA", os.path.join(ROOT, "e2e_media"))
if not os.path.exists(f"{MEDIA}/v1.mp4"):  # tự sinh media test khi thiếu (cần ffmpeg)
    import sys as _sys
    _sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    from e2e_lib import ensure_media as _ensure_media
    _ensure_media()
PORT = int(os.environ.get("RVM_E2E_PORT", "3202"))
BASE = f"http://127.0.0.1:{PORT}"
OUT = f"{RUN}/out"
VIDEO = f"{MEDIA}/v1.mp4"


# ---------------------------------------------------------------- server
def start_server():
    # Kho sạch mỗi lần chạy: output cũ trùng tên sẽ bị đổi thành " (2).mp4".
    shutil.rmtree(f"{RUN}/data", ignore_errors=True)
    shutil.rmtree(OUT, ignore_errors=True)
    os.makedirs(RUN, exist_ok=True)
    os.makedirs(OUT, exist_ok=True)
    with open(f"{RUN}/presets_config.json", "w", encoding="utf-8") as f:
        json.dump({"presets": {
            "tiktok_9x16": {"max_duration_sec": 10},
            "fb_feed_4x5": {"max_duration_sec": 10},
        }}, f, ensure_ascii=False, indent=2)
    env = dict(os.environ, RVM_PORT=str(PORT), RVM_HOST="127.0.0.1", RVM_DATA_DIR=f"{RUN}/data")
    env.pop("RVM_WORKSPACE", None)
    log = open(f"{RUN}/server.log", "w")
    proc = subprocess.Popen([BIN], cwd=RUN, env=env, stdout=log, stderr=subprocess.STDOUT, start_new_session=True)
    for _ in range(40):
        time.sleep(0.25)
        try:
            with urllib.request.urlopen(f"{BASE}/api/presets", timeout=2) as r:
                if r.status == 200:
                    return proc
        except Exception:
            pass
    proc.kill()
    raise SystemExit("server không khởi động được; xem server.log")


# ---------------------------------------------------------------- HTTP
def req(method, path, data=None, headers=None, raw=False):
    r = urllib.request.Request(BASE + path, data=data, method=method)
    for k, v in (headers or {}).items():
        r.add_header(k, v)
    try:
        with urllib.request.urlopen(r, timeout=300) as resp:
            body = resp.read()
            return resp.status, resp.headers, (body if raw else json.loads(body) if body else {})
    except urllib.error.HTTPError as e:
        body = e.read()
        try:
            return e.code, e.headers, (body if raw else json.loads(body))
        except Exception:
            return e.code, e.headers, body


def post_job(opts, audio, srt=None):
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
    if srt:
        with open(srt, "rb") as f:
            file("subtitle", "sub.srt", f.read())
    field("options", json.dumps(opts, ensure_ascii=False).encode("utf-8"))
    body += f"--{b}--\r\n".encode()
    r = urllib.request.Request(BASE + "/api/jobs", data=body, method="POST")
    r.add_header("Content-Type", f"multipart/form-data; boundary={b}")
    try:
        with urllib.request.urlopen(r, timeout=300) as resp:
            return resp.status, json.loads(resp.read())
    except urllib.error.HTTPError as e:
        try:
            return e.code, json.loads(e.read())
        except Exception:
            return e.code, {"error": "?"}


def wait_job(jid, timeout=600, record=None):
    """Chờ job kết thúc; ghi lại chuỗi progress (để kiểm không lùi)."""
    deadline = time.time() + timeout
    status = {}
    while time.time() < deadline:
        _, _, status = req("GET", f"/api/jobs/{jid}")
        if record is not None:
            record.append(status.get("progress", 0))
        if status.get("status") in ("done", "error", "cancelled"):
            return status
        time.sleep(0.4)
    raise SystemExit(f"job {jid} timeout")


def download(key, jid, path):
    q = urllib.parse.quote(key, safe="")
    st, hdr, data = req("GET", f"/api/jobs/{jid}/download/{q}", raw=True)
    if st == 200:
        with open(path, "wb") as f:
            f.write(data)
    return st, hdr


# ---------------------------------------------------------------- media / kiểm
def make_audio(name, segments):
    """Ghép các đoạn (giây, tần số Hz | None=im lặng) thành WAV 44.1k stereo."""
    parts, filt, n = [], [], 0
    for dur, freq in segments:
        if freq:
            parts.append(f"-f lavfi -t {dur} -i sine=frequency={freq}")
        else:
            parts.append(f"-f lavfi -t {dur} -i anullsrc=r=44100:cl=stereo")
        n += 1
    path = f"{OUT}/{name}.wav"
    cmd = f"ffmpeg -y -v error {' '.join(parts)} -filter_complex '" + \
          "".join(f"[{i}:a]aformat=sample_rates=44100:channel_layouts=stereo[a{i}];" for i in range(n)) + \
          "".join(f"[a{i}]" for i in range(n)) + f"concat=n={n}:v=0:a=1[o]' -map [o] -c:a pcm_s16le {path}"
    subprocess.run(cmd, shell=True, check=True)
    return path


def duration(path):
    r = subprocess.run(["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", path],
                       capture_output=True, text=True)
    return float(r.stdout.strip())


def rms(path, ss, t):
    """RMS (0..1) của đoạn [ss, ss+t] trong file (mono 16k)."""
    r = subprocess.run(["ffmpeg", "-v", "error", "-ss", f"{ss:.3f}", "-t", f"{t:.3f}", "-i", path,
                        "-vn", "-ac", "1", "-ar", "16000", "-f", "s16le", "-"], capture_output=True)
    a = array.array("h")
    a.frombytes(r.stdout)
    if not len(a):
        return 0.0
    return (sum(x * x for x in a) / len(a)) ** 0.5 / 32768.0


def frame_gray(path, t, w=270):
    r = subprocess.run(["ffmpeg", "-v", "error", "-ss", f"{t:.3f}", "-i", path, "-frames:v", "1",
                        "-vf", f"scale={w}:-2", "-f", "rawvideo", "-pix_fmt", "gray", "-"], capture_output=True)
    return r.stdout


def mad(a, b):
    return sum(abs(x - y) for x, y in zip(a, b)) / max(1, min(len(a), len(b)))


def white_count(path, t, y0, y1, w=540):
    """Số pixel gần trắng trong dải hàng [y0%, y1%) của frame tại t."""
    r = subprocess.run(["ffmpeg", "-v", "error", "-ss", f"{t:.3f}", "-i", path, "-frames:v", "1",
                        "-vf", f"scale={w}:-2", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"], capture_output=True)
    h = len(r.stdout) // (w * 3)
    n = 0
    for y in range(int(h * y0 / 100), int(h * y1 / 100)):
        row = r.stdout[y * w * 3:(y + 1) * w * 3]
        n += sum(1 for x in range(w) if row[x * 3] > 225 and row[x * 3 + 1] > 225 and row[x * 3 + 2] > 225)
    return n


class Report:
    def __init__(self, title):
        self.title, self.rows = title, []

    def check(self, ok, label, detail=""):
        self.rows.append((bool(ok), label, detail))
        print(("  ✓ " if ok else "  ✗ ") + label + (f" — {detail}" if detail else ""))
        return bool(ok)

    def summary(self):
        bad = [r for r in self.rows if not r[0]]
        print(f"\n=== {self.title}: {len(self.rows) - len(bad)}/{len(self.rows)} PASS ===")
        for _, label, detail in bad:
            print("  ✗", label, "—", detail)
        return len(bad) == 0


def main():
    rep = Report("E2E B2 chia phần")
    proc = start_server()
    base_opts = {"presets": [{"id": "tiktok_9x16"}], "quality": "fast", "volume": 100, "fade_out": 0}
    try:
        # ---------- media ----------
        tone25 = make_audio("tone25", [(25.0, 440)])
        # Im lặng 0.6s nằm GẦN mốc chia đều (8.33 / 16.67) nhưng không chứa mốc:
        # 8.6 tiếng | 0.6 im (8.6–9.2) | 6.8 tiếng | 0.6 im (16.0–16.6) | 8.4 tiếng.
        sil25 = make_audio("sil25", [(8.6, 440), (0.6, None), (6.8, 660), (0.6, None), (8.4, 880)])
        short6 = make_audio("short6", [(6.0, 440)])
        long60 = make_audio("long60", [(60.0, 440)])
        rep.check(abs(duration(tone25) - 25.0) < 0.05 and abs(duration(sil25) - 25.0) < 0.05,
                  "media: 2 audio 25s + 1 audio 6s", f"{duration(tone25):.2f}/{duration(sil25):.2f}/{duration(short6):.2f}")

        # ---------- A. chia tự động 25s / 10s ----------
        print("\n[A] 25s / giới hạn 10s → 3 phần")
        st, resp = post_job({**base_opts, "output_name": "Kem chong nang", "split": {"mode": "split"}}, tone25)
        assert st == 200, resp
        prog = []
        s = wait_job(resp["job_id"], record=prog)
        jid = resp["job_id"]
        kids = s.get("children", [])
        rep.check(s.get("status") == "done", "job done", json.dumps(s, ensure_ascii=False)[:300])
        rep.check([c["key"] for c in kids] == ["tiktok_9x16.phan1", "tiktok_9x16.phan2", "tiktok_9x16.phan3"],
                  "3 job con, khoá <preset>.phanN", str([c["key"] for c in kids]))
        rep.check(s.get("total_count") == 3 and all(c["status"] == "done" for c in kids), "total_count = 3, mọi phần done")
        parts = [(c["part"]["start"], c["part"]["end"]) for c in kids if c.get("part")]
        exp = [(0.0, 25 / 3), (25 / 3, 50 / 3), (50 / 3, 25.0)]
        rep.check(all(abs(a[0] - b[0]) < 0.01 and abs(a[1] - b[1]) < 0.01 for a, b in zip(parts, exp)),
                  "kế hoạch chia đều 8.33/8.33/8.33", str([(round(a, 2), round(b, 2)) for a, b in parts]))
        rep.check(all(c["preset_id"] == "tiktok_9x16" and "Phần" in c["label"] for c in kids), "preset_id thật giữ nguyên, label có 'Phần i/n'",
                  str([c["label"] for c in kids]))
        rep.check(prog == sorted(prog) and prog[-1] == 100.0, "tiến độ cha không lùi, kết thúc 100",
                  f"{len(prog)} mẫu, min={min(prog):.0f} max={max(prog):.0f}")
        rep.check(len([p for p in prog if 0 < p < 100]) >= 3, "có mẫu tiến độ trung gian", str(prog[:12]))
        files = []
        for c in kids:
            p = f"{OUT}/A_{c['part']['index']}.mp4"
            code, hdr = download(c["key"], jid, p)
            files.append(p)
            rep.check(code == 200, f"tải /download/{c['key']} → 200")
            rep.check((hdr.get("Content-Disposition") or "").find(f"Kem chong nang_phan{c['part']['index']}.mp4") >= 0,
                      f"tên file _phan{c['part']['index']}", hdr.get("Content-Disposition"))
        durs = [duration(p) for p in files]
        rep.check(len(durs) == 3 and abs(sum(durs) - 25.0) <= 0.2, "tổng thời lượng 3 file ≈ 25s", f"{[round(d, 3) for d in durs]} tổng {sum(durs):.3f}")
        rep.check(all(d <= 10.0 + 0.001 for d in durs), "mỗi file ≤ 10s", str([round(d, 3) for d in durs]))
        rep.check(all(abs(d - 25 / 3) < 0.15 for d in durs), "3 file đều nhau ≈ 8.33s", str([round(d, 3) for d in durs]))
        # fade: cuối phần 1 / đầu phần 2 nhỏ hơn giữa phần; đầu phần 1 KHÔNG fade-in.
        mid1, end1 = rms(files[0], 4.0, 0.1), rms(files[0], 8.333 - 0.06, 0.05)
        beg2, mid2 = rms(files[1], 0.0, 0.05), rms(files[1], 4.0, 0.1)
        beg1 = rms(files[0], 0.0, 0.05)
        rep.check(end1 < mid1 * 0.35, "fade-out 0.3s ở điểm cắt (cuối phần 1)", f"giữa {mid1:.3f} / cuối {end1:.3f}")
        rep.check(beg2 < mid2 * 0.6, "fade-in 0.15s ở đầu phần 2", f"đầu {beg2:.3f} / giữa {mid2:.3f}")
        rep.check(beg1 > mid1 * 0.7, "phần đầu không fade-in (lấy đúng từ 0)", f"đầu {beg1:.3f} / giữa {mid1:.3f}")
        # M2: nền nối tiếp (mặc định BẬT từ 0.9.2) — mỗi phần bắt đầu đúng chỗ
        # phần trước kết thúc trong chu kỳ lặp nên frame cùng thời điểm của các
        # phần KHÁC nhau từng đôi (trước 0.9.2 chúng giống hệt nhau).
        f1, f2, f3, fx = frame_gray(files[0], 0.5), frame_gray(files[1], 0.5), frame_gray(files[2], 0.5), frame_gray(files[0], 2.5)
        rep.check(mad(f1, f2) > 3 and mad(f1, f3) > 3 and mad(f2, f3) > 3 and mad(f1, fx) > 3,
                  "nền nối tiếp: frame đầu mỗi phần khác nhau (phần k nối đúng chỗ phần k-1)",
                  f"mad(1,2)={mad(f1, f2):.1f} mad(1,3)={mad(f1, f3):.1f} mad(2,3)={mad(f2, f3):.1f}")
        # Tắt tuỳ chọn → hành vi cũ: mỗi phần nền lại từ đầu (frame giống nhau).
        st, resp = post_job({**base_opts, "split": {"mode": "split", "continuous_background": False}}, tone25)
        assert st == 200, resp
        s_off = wait_job(resp["job_id"])
        kids_off = [c for c in s_off.get("children", []) if c.get("part")]
        files_off = []
        for c in kids_off:
            p = f"{OUT}/A_off_phan{c['part']['index']}.mp4"
            code, _hdr = download(c["key"], resp["job_id"], p)
            if code == 200:
                files_off.append(p)
        if len(files_off) == 3:
            g1, g2 = frame_gray(files_off[0], 0.5), frame_gray(files_off[1], 0.5)
            rep.check(mad(g1, g2) < 2 and mad(g1, frame_gray(files_off[2], 0.5)) < 2,
                      "tắt continuous_background → mỗi phần nền lại từ đầu (hành vi cũ)",
                      f"mad(1,2)={mad(g1, g2):.1f}")
        else:
            rep.check(False, "tắt continuous_background: đủ 3 phần để so", f"{len(files_off)} file")
        # zip 1 preset → entry phẳng. Job chỉ báo "done" SAU khi zip đã có.
        rep.check(s.get("has_zip") is True, "status done ⇒ zip đã sẵn sàng (không báo xong sớm)")
        st, hdr, zdata = req("GET", f"/api/jobs/{jid}/download", raw=True)
        names = zipfile.ZipFile(io.BytesIO(zdata)).namelist()
        rep.check(st == 200 and sorted(names) == sorted(f"Kem chong nang_phan{i}.mp4" for i in (1, 2, 3)), "zip 1 preset: entry phẳng _phanN", str(names))
        rep.check((hdr.get("Content-Disposition") or "").find('filename="Kem chong nang.zip"') >= 0, "tên zip = <Tên sản phẩm>.zip", hdr.get("Content-Disposition"))
        # Kho: liệt kê đủ 3 phần, đủ url tải theo đúng preset
        _, _, lib = req("GET", "/api/library")
        items = [it for it in lib.get("items", []) if it.get("job_id") == jid]
        lib_names = sorted(it.get("display_name") for it in items)
        rep.check(lib_names == sorted(f"Kem chong nang_phan{i}.mp4" for i in (1, 2, 3)) and all(it["preset_id"] == "tiktok_9x16" for it in items),
                  "Kho video liệt kê đủ 3 phần theo preset", str(lib_names))
        st, _, kdata = req("GET", items[0]["url_download"], raw=True)
        rep.check(st == 200 and len(kdata) == items[0]["size"], "tải từ kho được bản phần 1", f"{st} {len(kdata)} / {items[0]['size']}")

        # ---------- B. im lặng gần mốc ----------
        print("\n[B] cắt tại im lặng")
        st, resp = post_job({**base_opts, "split": {"mode": "split"}}, sil25)
        s = wait_job(resp["job_id"])
        parts = [(round(c["part"]["start"], 2), round(c["part"]["end"], 2)) for c in s["children"] if c.get("part")]
        cuts = [round(c["part"]["start"], 2) for c in s["children"][1:] if c.get("part")]
        rep.check(s["status"] == "done" and abs(cuts[0] - 8.9) <= 0.1 and abs(cuts[1] - 16.3) <= 0.1,
                  "cắt tại GIỮA đoạn im lặng gần mốc (8.9 / 16.3 thay vì 8.33 / 16.67)", f"cuts={cuts} parts={parts}")
        rep.check(all(c["part"]["end"] - c["part"]["start"] <= 10.0 for c in s["children"] if c.get("part")), "mỗi phần ≤ 10s", str(parts))
        p = f"{OUT}/B_1.mp4"
        download(s["children"][0]["key"], resp["job_id"], p)
        rep.check(abs(duration(p) - 8.9) < 0.15, "file phần 1 dài ≈ 8.9s", f"{duration(p):.3f}")

        # ---------- C. cắt cụt ----------
        print("\n[C] chế độ cắt cụt (hành vi cũ)")
        st, resp = post_job({**base_opts}, tone25)
        s = wait_job(resp["job_id"])
        rep.check(s["status"] == "done" and len(s["children"]) == 1 and s["children"][0]["key"] == "tiktok_9x16"
                  and not s["children"][0].get("part"), "1 job con, không chia")
        p = f"{OUT}/C.mp4"
        download("tiktok_9x16", resp["job_id"], p)
        rep.check(abs(duration(p) - 10.0) < 0.15, "bản xuất cắt còn 10s", f"{duration(p):.3f}")

        # ---------- D. 2 preset + zip thư mục ----------
        print("\n[D] 2 preset → zip theo thư mục")
        st, resp = post_job({**base_opts, "presets": [{"id": "tiktok_9x16"}, {"id": "fb_feed_4x5"}],
                             "output_name": "Kem chong nang", "split": {"mode": "split"}}, tone25)
        s = wait_job(resp["job_id"])
        keys = sorted(c["key"] for c in s["children"])
        rep.check(len(keys) == 6 and all(c["status"] == "done" for c in s["children"]), "6 job con (2 preset × 3 phần)", str(keys))
        rep.check(s.get("has_zip") is True and s.get("progress") == 100.0, "done + có zip + tiến độ 100", f"has_zip={s.get('has_zip')} p={s.get('progress')}")
        rep.check(all(c["preset_id"] == c["key"].split(".phan")[0] for c in s["children"]), "preset_id thật của mỗi phần", str([(c["key"], c["preset_id"]) for c in s["children"]]))
        code, hdr = download("fb_feed_4x5.phan2", resp["job_id"], f"{OUT}/D_fb2.mp4")
        rep.check(code == 200 and (hdr.get("Content-Disposition") or "").find("Kem chong nang_fb_feed_4x5_phan2.mp4") >= 0, "tải phần theo khoá <preset>.phanN", hdr.get("Content-Disposition"))
        _, _, zdata = req("GET", f"/api/jobs/{resp['job_id']}/download", raw=True)
        names = sorted(zipfile.ZipFile(io.BytesIO(zdata)).namelist())
        expd = sorted([f"tiktok_9x16/Kem chong nang_tiktok_9x16_phan{i}.mp4" for i in (1, 2, 3)] +
                      [f"fb_feed_4x5/Kem chong nang_fb_feed_4x5_phan{i}.mp4" for i in (1, 2, 3)])
        rep.check(names == expd, "zip gom thư mục con <preset>/<tên>_<preset>_phanN.mp4", str(names))

        # ---------- E. nhãn Phần i/n ----------
        print("\n[E] nhãn 'Phần i/n'")
        st, resp = post_job({**base_opts, "split": {"mode": "split", "label_enabled": True, "label_position": "top", "label_size_px": 60}}, tone25)
        s = wait_job(resp["job_id"])
        p = f"{OUT}/E_2.mp4"
        download("tiktok_9x16.phan2", resp["job_id"], p)
        # "top"/"bottom" của chữ overlay tính theo vùng an toàn (lùi mép trên/dưới), nên dải đo 0–20% / 64–84%.
        w_lab = white_count(p, 1.0, 0, 20)
        w_no = white_count(f"{OUT}/A_2.mp4", 1.0, 0, 20)
        rep.check(s["status"] == "done" and w_lab > w_no + 150, "có nhãn ở VỊ TRÍ trên (pixel trắng tăng)", f"nhãn {w_lab} / không {w_no}")
        w_bot_lab = white_count(p, 1.0, 64, 84)
        w_bot_no = white_count(f"{OUT}/A_2.mp4", 1.0, 64, 84)
        rep.check(w_bot_lab == 0 and w_bot_no == 0, "nhãn 'top' không xuất hiện ở đáy", f"{w_bot_lab} / {w_bot_no}")
        st, resp = post_job({**base_opts, "split": {"mode": "split", "label_enabled": True, "label_position": "bottom", "label_size_px": 80}}, tone25)
        s = wait_job(resp["job_id"])
        p = f"{OUT}/E_2b.mp4"
        download("tiktok_9x16.phan2", resp["job_id"], p)
        rep.check(s["status"] == "done" and white_count(p, 1.0, 64, 84) > white_count(f"{OUT}/A_2.mp4", 1.0, 64, 84) + 150,
                  "đổi vị trí xuống đáy → nhãn ở đáy", f"{white_count(p, 1.0, 64, 84)} / {white_count(f'{OUT}/A_2.mp4', 1.0, 64, 84)}")
        rep.check(white_count(p, 1.0, 0, 20) == 0, "nhãn 'bottom' không còn ở trên")

        # ---------- F. điểm kéo tay ----------
        print("\n[F] điểm cắt tay")
        st, resp = post_job({**base_opts, "split": {"mode": "split", "cuts": {"tiktok_9x16": [18.0, 7.0, 12.0]}}}, tone25)
        s = wait_job(resp["job_id"])
        parts = [(round(c["part"]["start"], 2), round(c["part"]["end"], 2)) for c in s["children"] if c.get("part")]
        rep.check(parts == [(0.0, 7.0), (7.0, 12.0), (12.0, 18.0), (18.0, 25.0)], "dùng đúng điểm tay (sắp xếp, 4 phần)", str(parts))
        st, resp = post_job({**base_opts, "split": {"mode": "split", "cuts": {"tiktok_9x16": [12.0, 22.0]}}}, tone25)
        s = wait_job(resp["job_id"])
        parts = [(round(c["part"]["start"], 2), round(c["part"]["end"], 2)) for c in s["children"] if c.get("part")]
        # K3: cảnh báo đi vào `notes` (job vẫn done) — không phải `error` (dành cho job thất bại).
        rep.check(len(parts) == 3 and s["status"] == "done"
                  and any("không hợp lệ" in n for n in (s.get("notes") or [])),
                  "điểm tay tạo phần > giới hạn → về chia tự động + báo lỗi (ghi chú)",
                  f"{parts} notes={s.get('notes')}")
        st, resp = post_job({**base_opts, "split": {"mode": "split", "cuts": {"tiktok_9x16": [8.0, 16.5, 21.5]}}}, tone25)
        s = wait_job(resp["job_id"])
        parts = [(round(c["part"]["start"], 2), round(c["part"]["end"], 2)) for c in s["children"] if c.get("part")]
        rep.check(parts == [(0.0, 8.0), (8.0, 16.5), (16.5, 25.0)], "phần cuối 3.5s quá ngắn → gộp vào phần trước", str(parts))

        # ---------- G. huỷ ----------
        print("\n[G] huỷ job đang chia phần")
        st, resp = post_job({**base_opts, "presets": [{"id": "tiktok_9x16"}], "quality": "balanced", "split": {"mode": "split"}}, long60)
        jid = resp["job_id"]
        t0 = time.time()
        while time.time() - t0 < 60:
            _, _, s = req("GET", f"/api/jobs/{jid}")
            if s.get("progress", 0) > 5:
                break
            time.sleep(0.2)
        _, _, _ = req("POST", f"/api/jobs/{jid}/cancel")
        s = wait_job(jid, 60)
        rep.check(s["status"] == "cancelled", "trạng thái cancelled", str(s.get("status")))
        rep.check(all(c["status"] in ("done", "cancelled", "error") for c in s["children"]), "mọi phần dừng (không còn chạy)",
                  str([(c["key"], c["status"]) for c in s["children"]]))
        # Poll tới 10s: cancel đã SIGKILL ffmpeg (sidecar start_kill) nhưng tiến
        # trình có thể còn trong bảng tiến trình vài giây (zombie chờ reap) khi
        # máy đang tải — sleep cứng 1s dễ sai.
        n_ff = "1"
        for _ in range(20):
            n_ff = subprocess.run("pgrep -f 'ffmpeg.*e2e_run/b2' | wc -l", shell=True,
                                  capture_output=True, text=True).stdout.strip()
            if n_ff == "0":
                break
            time.sleep(0.5)
        rep.check(n_ff == "0", "không còn ffmpeg của job (≤ 10s sau huỷ)", n_ff)

        # ---------- H. validate ----------
        print("\n[H] validate")
        st, resp = post_job({**base_opts, "split": {"mode": "chop"}}, tone25)
        rep.check(st == 400, "mode lạ → 400", f"{st} {str(resp)[:100]}")
        st, resp = post_job({**base_opts, "split": {"mode": "split", "cuts": {"tiktok_9x16": [-5]}}}, tone25)
        rep.check(st == 400, "điểm cắt âm → 400", f"{st} {str(resp)[:100]}")

        # ---------- I. audio ngắn hơn giới hạn ----------
        print("\n[I] không cần chia")
        st, resp = post_job({**base_opts, "split": {"mode": "split"}}, short6)
        s = wait_job(resp["job_id"])
        rep.check(s["status"] == "done" and len(s["children"]) == 1 and not s["children"][0].get("part"), "audio 6s < 10s → 1 file, không chia")

        # ---------- J. phụ đề dời theo phần ----------
        print("\n[J] phụ đề dời theo phần")
        srt = f"{OUT}/sub.srt"
        with open(srt, "w", encoding="utf-8") as f:
            f.write("1\n00:00:00,000 --> 00:00:03,000\nCAU MOT O DAU\n\n2\n00:00:09,000 --> 00:00:12,000\nCAU HAI QUA DIEM CAT\n\n3\n00:00:21,000 --> 00:00:24,000\nCAU BA O PHAN BA\n\n")
        st, resp = post_job({**base_opts, "subtitle": {"enabled": True, "font_size": 64}, "split": {"mode": "split"}}, tone25, srt=srt)
        s = wait_job(resp["job_id"])
        p = f"{OUT}/J_3.mp4"
        download("tiktok_9x16.phan3", resp["job_id"], p)
        rep.check(s["status"] == "done" and len(s["children"]) == 3, "job phụ đề + chia phần xong")
        # Phần 3 = 16.67–25: câu 3 (21–24) → t = 4.3–7.3 trong phần; t = 0.5 không có câu.
        w_on, w_off = white_count(p, 5.5, 64, 84), white_count(p, 0.5, 64, 84)
        rep.check(w_on > w_off + 100, "câu phụ đề của phần 3 hiện đúng thời điểm", f"{w_on} / {w_off}")
        p1 = f"{OUT}/J_1.mp4"
        download("tiktok_9x16.phan1", resp["job_id"], p1)
        rep.check(white_count(p1, 1.5, 64, 84) > white_count(p1, 5.0, 64, 84) + 100, "câu 1 (0–3s) hiện trong phần 1")
        p2 = f"{OUT}/J_2.mp4"
        download("tiktok_9x16.phan2", resp["job_id"], p2)
        # Phần 2 = 8.33–16.67: câu 2 (9–12) → t = 0.67–3.67; câu 1 (0–3) nằm ngoài phần → không hiện.
        rep.check(white_count(p2, 2.0, 64, 84) > white_count(p2, 0.2, 64, 84) + 100, "câu 2 (9–12s) hiện trong phần 2, câu 1 không lấn sang", 
                  f"{white_count(p2, 2.0, 64, 84)} / {white_count(p2, 0.2, 64, 84)}")

        ok = rep.summary()
        print(f"\nserver.log tail:")
        subprocess.run(f"grep -E 'Chia phần|im lặng|hoan tat|WARN|ERROR' {RUN}/server.log | tail -12", shell=True)
        return 0 if ok else 1
    finally:
        try:
            os.killpg(os.getpgid(proc.pid), 15)
        except Exception:
            proc.kill()


if __name__ == "__main__":
    sys.exit(main())
