#!/usr/bin/env python3
"""E2E B4 — Loop mượt (crossfade điểm nối) + Trim audio.

Server riêng (cổng 3204, CWD e2e_run/b4 có presets_config.json ép giới hạn 10s
cho 2 preset, data dir riêng) rồi kiểm qua HTTP + ffprobe + numpy:

 1. Loop crossfade — clip 4s (hộp trắng chạy trái→phải, 320x240@30) + audio 15s,
    preset custom 320x240:
    - crossfade 0.5s: điểm nối (mỗi D−f = 3.5s) sai khác khung liền trước/sau
      (MAD xám) thấp; crossfade 0 (cắt cứng): điểm nối (mỗi 4s) MAD cao.
      Điều kiện: cross < 0.4 × hard và hard > 10.
    - chữ overlay chỉ hiện 6–9s (vẽ SAU khi lặp → không lặp lại theo chu kỳ 3.5s).
    - chuỗi 2 clip xfade 0.5s + lặp crossfade: dài ≈ audio, điểm nối mượt.
    - chuỗi 0.8s (< 1s): crossfade TẮT + job.notes báo; chuỗi 1.2s: giảm còn 0.35s + notes.
    - chia phần (giới hạn 10s): mỗi phần lặp lại từ đầu (khung đầu bằng nhau),
      điểm nối trong phần 2 cũng mượt.
    - loop_crossfade_sec = 3 → 400; job bình thường không có notes.
 2. Trim audio (preset audio_only → MP3):
    - audio 25s trim [5, 17] → file ra ≈ 12s; tần số đúng đoạn (440Hz 5s, 880Hz 7s);
      fade-in 0.15s / fade-out 0.3s tại điểm trim; trim sát mép file → không fade mép đó.
    - 2 file trim khác nhau → tổng độ dài sau trim, thứ tự nối đúng.
    - POST /api/audio-silence → start/end tự động; job với trim đó ≈ 20.2s.
    - chia phần dùng độ dài SAU trim (25s trim còn 12s / giới hạn 10s → 2 phần).
    - 400 rõ ràng: start ≥ end, < 1s, ngoài file, index sai, index trùng, thiếu file.
"""
import json
import math
import os
import shutil
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid

import numpy as np

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))  # thư mục gốc repo (chứa Cargo.toml)
BIN = f"{ROOT}/target/release/radio-video-merger"
RUN = f"{ROOT}/e2e_run/b4"
os.makedirs(RUN, exist_ok=True)
PORT = int(os.environ.get("RVM_E2E_PORT", "3204"))
BASE = f"http://127.0.0.1:{PORT}"
OUT = f"{RUN}/out"
LIMITED = "x_16x9"  # builtin 1280x720, ép giới hạn 10s qua presets_config.json
CUSTOM = {"id": "custom", "custom_width": 320, "custom_height": 240}


# ---------------------------------------------------------------- server
def start_server():
    shutil.rmtree(f"{RUN}/data", ignore_errors=True)
    shutil.rmtree(OUT, ignore_errors=True)
    os.makedirs(RUN, exist_ok=True)
    os.makedirs(OUT, exist_ok=True)
    with open(f"{RUN}/presets_config.json", "w", encoding="utf-8") as f:
        json.dump({"presets": {LIMITED: {"max_duration_sec": 10}}}, f, ensure_ascii=False, indent=2)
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


def multipart(fields, files):
    b = "----" + uuid.uuid4().hex
    body = b""
    for name, value in fields:
        body += f"--{b}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n".encode() + value + b"\r\n"
    for name, fname, content in files:
        body += f"--{b}\r\nContent-Disposition: form-data; name=\"{name}\"; filename=\"{fname}\"\r\n".encode()
        body += b"Content-Type: application/octet-stream\r\n\r\n" + content + b"\r\n"
    body += f"--{b}--\r\n".encode()
    return body, f"multipart/form-data; boundary={b}"


def post_job(opts, videos, audios):
    files = []
    for v in videos:
        with open(v, "rb") as f:
            files.append(("videos", os.path.basename(v), f.read()))
    for a in audios:
        with open(a, "rb") as f:
            files.append(("audio", os.path.basename(a), f.read()))
    body, ctype = multipart([("options", json.dumps(opts, ensure_ascii=False).encode("utf-8"))], files)
    st, _, data = req("POST", "/api/jobs", data=body, headers={"Content-Type": ctype})
    return st, data


def wait_job(jid, timeout=900, record=None):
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


def run(rep, label, opts, videos, audios, key=None):
    """Chạy job tới khi xong; trả (status, dict, [đường dẫn file ra])."""
    st, resp = post_job(opts, videos, audios)
    if st != 200:
        rep.check(False, f"{label}: tạo job 200", json.dumps(resp, ensure_ascii=False)[:300])
        return st, resp, []
    prog = []
    s = wait_job(resp["job_id"], record=prog)
    rep.check(s.get("status") == "done", f"{label}: job done",
              json.dumps(s, ensure_ascii=False)[:300] if s.get("status") != "done" else "")
    rep.check(prog == sorted(prog) and prog[-1] == 100.0, f"{label}: tiến độ không lùi, kết thúc 100",
              f"{len(prog)} mẫu")
    paths = []
    for c in s.get("children", []):
        if c.get("status") != "done":
            continue
        if key and not c["key"].startswith(key):  # "custom" → khoá "custom_320x240"
            continue
        k = urllib.parse.quote(c["key"], safe="")
        code, _, data = req("GET", f"/api/jobs/{resp['job_id']}/download/{k}", raw=True)
        p = f"{OUT}/{label.replace(' ', '_')}__{c['key']}.{ 'mp3' if c.get('preset_id') == 'audio_only' else 'mp4'}"
        if code == 200:
            with open(p, "wb") as f:
                f.write(data)
            paths.append(p)
    if not paths:
        rep.check(False, f"{label}: tải được file ra", json.dumps(s, ensure_ascii=False)[:700])
    return st, s, paths


# ---------------------------------------------------------------- media / kiểm
def make_box(name, dur):
    """Clip hộp trắng 60x60 chạy trái→phải trên nền đen 320x240@30, dài `dur` giây."""
    path = f"{OUT}/{name}.mp4"
    cmd = ["ffmpeg", "-y", "-v", "error",
           "-f", "lavfi", "-i", f"color=black:s=320x240:r=30:d={dur}",
           "-f", "lavfi", "-i", f"color=white:s=60x60:r=30:d={dur}",
           "-filter_complex", f"[0:v][1:v]overlay=x='(W-w)*t/{dur}':y=90:shortest=1,format=yuv420p[v]",
           "-map", "[v]", "-c:v", "libx264", "-preset", "veryfast", "-crf", "16", path]
    subprocess.run(cmd, check=True)
    return path


def make_gray(name, dur):
    path = f"{OUT}/{name}.mp4"
    subprocess.run(["ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", f"color=gray:s=320x240:r=30:d={dur}",
                    "-t", str(dur), "-c:v", "libx264", "-preset", "veryfast", "-crf", "16", "-pix_fmt", "yuv420p", path],
                   check=True)
    return path


def make_audio(name, segments):
    """Ghép các đoạn (giây, Hz | None=im lặng) thành WAV 44.1k stereo."""
    parts, n = [], 0
    for dur, freq in segments:
        src = f"sine=frequency={freq}" if freq else "anullsrc=r=44100:cl=stereo"
        parts += ["-f", "lavfi", "-t", str(dur), "-i", src]
        n += 1
    path = f"{OUT}/{name}.wav"
    filt = "".join(f"[{i}:a]aformat=sample_rates=44100:channel_layouts=stereo[a{i}];" for i in range(n)) + \
        "".join(f"[a{i}]" for i in range(n)) + f"concat=n={n}:v=0:a=1[o]"
    subprocess.run(["ffmpeg", "-y", "-v", "error", *parts, "-filter_complex", filt, "-map", "[o]", "-c:a", "pcm_s16le", path],
                   check=True)
    return path


def probe(path):
    r = subprocess.run(["ffprobe", "-v", "error", "-show_entries",
                        "stream=codec_type,width,height,r_frame_rate:format=duration", "-of", "json", path],
                       capture_output=True, text=True)
    return json.loads(r.stdout)


def duration(path):
    return float(probe(path)["format"]["duration"])


def frame_mads(path):
    """MAD xám giữa mọi cặp khung liền nhau + fps (mads[i] = |khung i+1 − khung i|)."""
    v = next(s for s in probe(path)["streams"] if s["codec_type"] == "video")
    w, h = v["width"], v["height"]
    num, den = v["r_frame_rate"].split("/")
    fps = float(num) / float(den)
    r = subprocess.run(["ffmpeg", "-v", "error", "-i", path, "-an", "-f", "rawvideo", "-pix_fmt", "gray", "-"],
                       capture_output=True)
    arr = np.frombuffer(r.stdout, np.uint8)
    n = arr.size // (w * h)
    arr = arr[:n * w * h].reshape(n, h, w).astype(np.int16)
    return np.abs(np.diff(arr, axis=0)).mean(axis=(1, 2)), fps


def junction_mad(mads, fps, times, win=0):
    """MAD lớn nhất trong cửa sổ ±win khung quanh mỗi thời điểm điểm nối.
    win=0 = đúng cặp khung liền trước/sau điểm nối (mads[i] = |khung i+1 − khung i|)."""
    out = []
    for t in times:
        n = int(round(t * fps))
        lo, hi = max(0, n - 1 - win), min(len(mads), n + win)
        out.append(float(mads[lo:hi].max()) if hi > lo else 0.0)
    return out


def frame_rgb(path, t):
    r = subprocess.run(["ffmpeg", "-v", "error", "-ss", f"{t:.3f}", "-i", path, "-frames:v", "1",
                        "-f", "rawvideo", "-pix_fmt", "rgb24", "-"], capture_output=True)
    return np.frombuffer(r.stdout, np.uint8).reshape(-1, 3)


def red_count(path, t):
    a = frame_rgb(path, t).astype(np.int16)
    return int(((a[:, 0] > 180) & (a[:, 1] < 80) & (a[:, 2] < 80)).sum())


def audio_seg(path, ss, t):
    r = subprocess.run(["ffmpeg", "-v", "error", "-ss", f"{ss:.3f}", "-t", f"{t:.3f}", "-i", path,
                        "-vn", "-ac", "1", "-ar", "16000", "-f", "f32le", "-"], capture_output=True)
    return np.frombuffer(r.stdout, np.float32)


def rms(path, ss, t):
    a = audio_seg(path, ss, t)
    return float(np.sqrt(np.mean(a * a))) if a.size else 0.0


def freq(path, ss, t):
    a = audio_seg(path, ss, t)
    if a.size < 1600:
        return 0.0
    spec = np.abs(np.fft.rfft(a * np.hanning(a.size)))
    return float(np.argmax(spec) * 16000.0 / a.size)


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
    rep = Report("E2E B4 loop crossfade + trim audio")
    proc = start_server()
    base = {"quality": "fast", "volume": 100, "fade_out": 0}
    try:
        # ---------- media ----------
        box4, box08, box12 = make_box("box4", 4), make_box("box08", 0.8), make_box("box12", 1.2)
        gray2 = make_gray("gray2", 2)
        a15 = make_audio("a15", [(15.0, 440)])
        a25 = make_audio("a25", [(10.0, 440), (15.0, 880)])
        a30 = make_audio("a30", [(30.0, 220)])
        asil = make_audio("asil", [(0.8, None), (20.0, 440), (4.0, None)])
        rep.check(abs(duration(box4) - 4) < 0.05 and abs(duration(box08) - 0.8) < 0.05 and abs(duration(box12) - 1.2) < 0.05,
                  "media: clip hộp 4s / 0.8s / 1.2s", f"{duration(box4):.2f}/{duration(box08):.2f}/{duration(box12):.2f}")
        rep.check(abs(duration(a25) - 25) < 0.05 and abs(duration(asil) - 24.8) < 0.05,
                  "media: audio 25s (440→880Hz) + 24.8s (im lặng đầu/cuối)", f"{duration(a25):.2f}/{duration(asil):.2f}")
        _, _, presets = req("GET", "/api/presets")
        plist = presets if isinstance(presets, list) else presets.get("presets", [])
        lim = next((p for p in plist if p.get("id") == LIMITED), {})
        rep.check(lim.get("max_duration_sec") == 10, f"preset {LIMITED} bị ép giới hạn 10s", str(lim.get("max_duration_sec")))

        # ---------- 1. Loop crossfade: so khung ở điểm nối ----------
        print("\n[1] Loop crossfade — clip 4s + audio 15s, preset custom 320x240")
        opts_cross = {**base, "presets": [CUSTOM], "loop_crossfade_sec": 0.5}
        opts_hard = {**base, "presets": [CUSTOM], "loop_crossfade_sec": 0}
        text = {"enabled": True, "content": "LOOP", "start_sec": 6, "end_sec": 9, "position": "middle",
                "color": "#ff0000", "size_px": 300}
        _, s_c, (f_c,) = run(rep, "1a crossfade 0.5s", {**opts_cross, "text": text}, [box4], [a15], "custom")
        _, s_h, (f_h,) = run(rep, "1b cắt cứng", opts_hard, [box4], [a15], "custom")
        d_c, d_h = duration(f_c), duration(f_h)
        rep.check(abs(d_c - 15) < 0.3 and abs(d_h - 15) < 0.3, "cả 2 bản dài ≈ 15s (hết audio)", f"{d_c:.2f} / {d_h:.2f}")
        mads_c, fps_c = frame_mads(f_c)
        mads_h, fps_h = frame_mads(f_h)
        base_c = float(np.median(mads_c))
        # Đơn vị lặp U dài D−f = 3.5s → điểm nối tại 3.5/7/10.5/14s; cắt cứng: mỗi 4s.
        jc = junction_mad(mads_c, fps_c, [3.5, 7.0, 10.5, 14.0])
        jh = junction_mad(mads_h, fps_h, [4.0, 8.0, 12.0])
        rep.check(max(jh) > 10, "cắt cứng: điểm nối có bước nhảy rõ (MAD > 10)", f"MAD={'/'.join(f'{x:.2f}' for x in jh)}")
        jh = junction_mad(mads_h, fps_h, [4.0, 8.0, 12.0], win=2)
        rep.check(max(jh) > 10, "cắt cứng: điểm nối có bước nhảy rõ (MAD > 10)", f"MAD={'/'.join(f'{x:.2f}' for x in jh)}")
        rep.check(max(jc) < 0.4 * max(jh), "crossfade: MAD ở điểm nối < 0.4 × cắt cứng",
                  f"cross={'/'.join(f'{x:.2f}' for x in jc)} hard={'/'.join(f'{x:.2f}' for x in jh)}")
        rep.check(max(jc) < 3 * max(base_c, 0.5) and float(mads_c.max()) < 0.4 * float(mads_h.max()),
                  "crossfade: điểm nối ≈ chuyển động bình thường; không có bước nhảy nào trong cả video (max < 0.4 × cắt cứng)",
                  f"điểm nối max={max(jc):.2f}, trung vị={base_c:.2f}, max toàn video={float(mads_c.max()):.2f} / cắt cứng={float(mads_h.max()):.2f}")
        # Overlay vẽ SAU khi lặp: chữ đỏ chỉ có ở 6–9s, không lặp lại ở 2.5s / 11s.
        red = [red_count(f_c, t) for t in (2.5, 7.5, 11.0)]
        rep.check(red[1] > 50 and red[0] == 0 and red[2] == 0, "chữ overlay chỉ hiện 6–9s (vẽ sau khi lặp, không lặp theo chu kỳ)",
                  f"pixel đỏ @2.5/7.5/11s = {red}")
        rep.check("notes" not in s_c, "job crossfade đủ điều kiện: không có notes", str(s_c.get("notes")))

        # Chuỗi 2 clip có xfade 0.5s → D = 5.5s → đơn vị lặp dài 5.0s.
        print("\n[1c] Chuỗi 2 clip xfade 0.5s + lặp crossfade 0.5s, audio 15s")
        _, _, (f_2,) = run(rep, "1c 2clip", {**opts_cross, "xfade_duration": 0.5, "xfade_transition": "fade"}, [box4, gray2], [a15], "custom")
        mads_2, fps_2 = frame_mads(f_2)
        j2 = junction_mad(mads_2, fps_2, [5.0, 10.0])
        # Cắt cứng xám→đen sẽ nhảy MAD ≈ 120; với crossfade cặp khung điểm nối chỉ còn ~chuyển động hộp,
        # và mức đổi lớn nhất toàn video là bước fade xám→đen (≈128/15 mỗi khung) chứ không phải nhảy.
        rep.check(abs(duration(f_2) - 15) < 0.3 and max(j2) < 3.0 and float(mads_2.max()) < 40,
                  "2 clip: dài ≈ 15s, điểm nối (mỗi 5.0s) liền mạch, không nhảy",
                  f"d={duration(f_2):.2f} điểm nối MAD={'/'.join(f'{x:.2f}' for x in j2)} max toàn video={float(mads_2.max()):.2f}")

        # Chuỗi quá ngắn: 0.8s → tắt crossfade + notes; 1.2s → giảm f còn (1.2−0.5)/2 = 0.35s + notes.
        print("\n[1d] Chuỗi 0.8s (tắt) và 1.2s (giảm f)")
        _, s_08, (f_08,) = run(rep, "1d 0.8s", opts_cross, [box08], [a15], "custom")
        notes08 = s_08.get("notes") or []
        rep.check(abs(duration(f_08) - 15) < 0.3 and any("TẮT" in n for n in notes08) and "1s" in " ".join(notes08),
                  "chuỗi 0.8s: crossfade TẮT, vẫn lặp hết 15s, notes báo", f"d={duration(f_08):.2f} notes={notes08}")
        _, s_12, (f_12,) = run(rep, "1d 1.2s", opts_cross, [box12], [a15], "custom")
        notes12 = s_12.get("notes") or []
        _, _, (f_12h,) = run(rep, "1d 1.2s cắt cứng", opts_hard, [box12], [a15], "custom")
        # f = 0.35s làm tròn xuống 10 khung @30fps → U = 1.2 − 10/30 = 0.8667s (26 khung nguyên).
        f_eff = math.floor(0.35 * 30) / 30
        u = 1.2 - f_eff
        mads_12, fps_12 = frame_mads(f_12)
        j12 = junction_mad(mads_12, fps_12, [u * k for k in range(1, 17)])
        mads_12h, _ = frame_mads(f_12h)
        rep.check(abs(duration(f_12) - 15) < 0.3 and any("0.35" in n and "giảm" in n for n in notes12),
                  "chuỗi 1.2s: crossfade giảm còn 0.35s, notes báo", f"d={duration(f_12):.2f} notes={notes12}")
        # Hộp chạy nhanh trong clip 1.2s nên chuyển động thường ≈ 5.7/frame; cặp khung điểm nối phải ≈ bằng
        # chuyển động thường, và mức đổi lớn nhất toàn video (bước fade + chuyển động) < 0.6 × cắt cứng.
        rep.check(max(j12) < 7.5 and float(mads_12.max()) < 0.6 * float(mads_12h.max()), "chuỗi 1.2s: điểm nối (mỗi 0.867s) liền mạch",
                  f"điểm nối MAD max={max(j12):.2f} (thường {float(np.median(mads_12)):.2f}) max toàn video={float(mads_12.max()):.2f} / cắt cứng={float(mads_12h.max()):.2f}")

        # Chia phần: audio 15s / giới hạn 10s → 2 phần chia đều (7.5 + 7.5), mỗi phần lặp từ đầu, phần 2 cũng mượt.
        print("\n[1e] Chia phần + crossfade (giới hạn 10s → 2 phần 7.5s)")
        _, s_sp, parts = run(rep, "1e split", {**opts_cross, "presets": [{"id": LIMITED}], "split": {"mode": "split"}}, [box4], [a15])
        parts = sorted(parts, key=lambda p: p)
        kids = sorted([c for c in s_sp.get("children", []) if c.get("part")], key=lambda c: c["part"]["index"])
        rep.check(len(parts) == 2 and [round(c["part"]["end"] - c["part"]["start"], 1) for c in kids] == [7.5, 7.5],
                  "2 phần 7.5s + 7.5s", str([(c["part"]["start"], c["part"]["end"]) for c in kids]))
        if len(parts) == 2:
            # M2: nền nối tiếp (mặc định BẬT) — phần 2 bắt đầu tại pha 7.5 mod 3.5
            # = 0.5s trong chu kỳ lặp: khung đầu phần 2 = khung bản KHÔNG chia
            # (f_c) tại s_2 = 7.5s, và khác khung đầu phần 1 (φ = 0). Điểm nối
            # lặp trong phần 2 nằm tại 3.0s và 6.5s (0.5 + k×3.5).
            f0a, f0b = frame_rgb(parts[0], 0.0).astype(np.int16), frame_rgb(parts[1], 0.0).astype(np.int16)
            # Pha của phần 2 = 7.5 mod 3.5 = 0.5s → khung đầu phần 2 phải bằng
            # khung của chính phần 1 tại 0.5s (cùng chuỗi lặp, không lệch preset).
            fref = frame_rgb(parts[0], 0.5).astype(np.int16)
            same0 = float(np.abs(f0a - f0b).mean()) if f0a.shape == f0b.shape else 99.0
            match_ref = float(np.abs(fref - f0b).mean()) if fref.shape == f0b.shape else 99.0
            mads_p2, fps_p2 = frame_mads(parts[1])
            jp2 = junction_mad(mads_p2, fps_p2, [3.0, 6.5])
            rep.check(same0 > 5, "nền nối tiếp: khung đầu phần 2 ≠ phần 1 (nối đúng chỗ phần trước)",
                      f"MAD={same0:.3f}")
            rep.check(match_ref < 2.0, "khung đầu phần 2 = khung phần 1 tại pha 0.5s (7.5 mod 3.5)",
                      f"MAD={match_ref:.3f}")
            rep.check(abs(duration(parts[1]) - 7.5) < 0.3 and max(jp2) < 4 * max(float(np.median(mads_p2)), 0.5),
                      "phần 2 dài 7.5s, điểm nối lặp (3.0s/6.5s) liền mạch", f"d={duration(parts[1]):.2f} MAD={max(jp2):.2f}")
        # Tắt "nền nối tiếp" → hành vi cũ: mỗi phần nền lại từ đầu.
        _, _s_off, parts_off = run(rep, "1e split tắt nền nối tiếp",
                                    {**opts_cross, "presets": [{"id": LIMITED}],
                                     "split": {"mode": "split", "continuous_background": False}},
                                    [box4], [a15])
        parts_off = sorted(parts_off, key=lambda p: p)
        if len(parts_off) == 2:
            g0a = frame_rgb(parts_off[0], 0.0).astype(np.int16)
            g0b = frame_rgb(parts_off[1], 0.0).astype(np.int16)
            same_off = float(np.abs(g0a - g0b).mean()) if g0a.shape == g0b.shape else 99.0
            rep.check(same_off < 1.0, "tắt continuous_background → mỗi phần lặp lại từ đầu (hành vi cũ)",
                      f"MAD={same_off:.3f}")
        st, resp = post_job({**opts_cross, "loop_crossfade_sec": 3}, [box4], [a15])
        rep.check(st == 400 and "Crossfade điểm nối" in str(resp.get("error", "")), "loop_crossfade_sec = 3 → 400",
                  f"{st} {str(resp.get('error', ''))[:80]}")

        # ---------- 2. Trim audio ----------
        print("\n[2] Trim audio — 25s trim [5, 17] → ≈ 12s (audio_only)")
        ao = {**base, "presets": [{"id": "audio_only"}]}
        trim = lambda i, s, e: {"audio_trim": [{"index": i, "start": s, "end": e}]}
        _, _, (t1,) = run(rep, "2a trim 5-17", {**ao, **trim(0, 5, 17)}, [], [a25])
        d1 = duration(t1)
        rep.check(abs(d1 - 12) < 0.3, "audio 25s trim còn 12s → file ra ≈ 12s", f"{d1:.3f}s")
        fq = [freq(t1, 1.0, 1.0), freq(t1, 8.0, 1.0)]
        rep.check(abs(fq[0] - 440) < 10 and abs(fq[1] - 880) < 10, "tần số đúng đoạn: 440Hz ở 1s, 880Hz ở 8s", str([round(x) for x in fq]))
        ri, rm, ro = rms(t1, 0.02, 0.08), rms(t1, 0.6, 0.1), rms(t1, d1 - 0.08, 0.06)
        rep.check(ri < 0.6 * rm and ro < 0.4 * rm, "fade-in 0.15s ở đầu, fade-out 0.3s ở cuối điểm trim",
                  f"rms đầu={ri:.3f} giữa={rm:.3f} cuối={ro:.3f}")
        _, _, (t2,) = run(rep, "2b trim 0-12", {**ao, **trim(0, 0, 12)}, [], [a25])
        d2 = duration(t2)
        ri2, rm2, ro2 = rms(t2, 0.02, 0.08), rms(t2, 0.6, 0.1), rms(t2, d2 - 0.08, 0.06)
        rep.check(abs(d2 - 12) < 0.3 and ri2 > 0.8 * rm2 and ro2 < 0.4 * rm2,
                  "trim sát đầu file: KHÔNG fade-in ở đầu, vẫn fade-out ở cuối", f"d={d2:.2f} rms đầu={ri2:.3f} giữa={rm2:.3f} cuối={ro2:.3f}")

        print("\n[2c] 2 file trim khác nhau (25s→12s, 30s→10s) → 22s, đúng thứ tự")
        _, _, (t3,) = run(rep, "2c 2 file", {**ao, "audio_trim": [{"index": 0, "start": 5, "end": 17}, {"index": 1, "start": 0, "end": 10}]},
                         [], [a25, a30])
        fq3 = [freq(t3, 1.0, 1.0), freq(t3, 8.0, 1.0), freq(t3, 16.0, 1.0)]
        rep.check(abs(duration(t3) - 22) < 0.4 and abs(fq3[0] - 440) < 10 and abs(fq3[1] - 880) < 10 and abs(fq3[2] - 220) < 10,
                  "tổng 22s; 440Hz@1s, 880Hz@8s, 220Hz@16s (file 2 sau file 1)", f"d={duration(t3):.2f} {[round(x) for x in fq3]}")
        # Trim của file đã bỏ: chỉ gửi trim index 0 khi còn 1 file.
        _, _, (t4,) = run(rep, "2c 1 file", {**ao, **trim(0, 5, 17)}, [], [a25])
        rep.check(abs(duration(t4) - 12) < 0.3, "1 file với trim index 0 → 12s", f"{duration(t4):.2f}")

        print("\n[2d] POST /api/audio-silence (0.8s im | 20s tiếng | 4s im)")
        with open(asil, "rb") as f:
            body, ctype = multipart([], [("audio", os.path.basename(asil), f.read())])
        st, _, sil = req("POST", "/api/audio-silence", data=body, headers={"Content-Type": ctype})
        ok_sil = st == 200 and abs(sil.get("start", -1) - 0.7) < 0.05 and abs(sil.get("end", -1) - 20.9) < 0.06
        rep.check(ok_sil and abs(sil.get("duration", 0) - 24.8) < 0.1 and len(sil.get("silences", [])) == 2,
                  "start ≈ 0.7s, end ≈ 20.9s, duration 24.8, 2 đoạn im lặng",
                  f"{st} start={sil.get('start')} end={sil.get('end')} dur={sil.get('duration')} n={len(sil.get('silences', []))}")
        _, _, (t5,) = run(rep, "2d job silence", {**ao, "audio_trim": [{"index": 0, "start": sil.get("start", 0.7), "end": sil.get("end", 20.9)}]},
                         [], [asil])
        rep.check(abs(duration(t5) - 20.2) < 0.3, "job với trim tự động → ≈ 20.2s", f"{duration(t5):.2f}")
        rep.check(rms(t5, 0.2, 0.1) > 0.5 * rms(t5, 1.0, 0.1), "0.2s vào file ra đã có tiếng (im lặng đầu 0.8s đã bỏ)",
                  f"rms@0.2={rms(t5, 0.2, 0.1):.4f} rms@1.0={rms(t5, 1.0, 0.1):.4f}")

        print("\n[2e] Chia phần dùng độ dài SAU trim: 25s trim còn 12s / giới hạn 10s → 2 phần 6s")
        _, s_t, tparts = run(rep, "2e split trim", {**base, "presets": [{"id": LIMITED}], "split": {"mode": "split"}, **trim(0, 5, 17)},
                            [box4], [a25])
        lens = sorted([round(c["part"]["end"] - c["part"]["start"], 1) for c in s_t.get("children", []) if c.get("part")])
        rep.check(len(tparts) == 2 and lens == [6.0, 6.0], "2 phần 6s + 6s (không phải 3 phần của 25s)", str(lens))
        rep.check(abs(duration(tparts[0]) - 6) < 0.3 if tparts else False, "phần 1 dài 6s", f"{duration(tparts[0]) if tparts else 0:.2f}")

        print("\n[2f] Lỗi 400 rõ ràng")
        cases = [
            ("start ≥ end", trim(0, 12, 5), "phải nhỏ hơn end"),
            ("đoạn < 1s", trim(0, 5, 5.5), "tối thiểu 1 giây"),
            ("end ngoài file", trim(0, 5, 30), "nằm ngoài file"),
            ("start âm", trim(0, -1, 5), "nằm ngoài file"),
            ("index không có", trim(3, 0, 5), "không có file audio thứ 4"),
            ("index trùng", {"audio_trim": [{"index": 0, "start": 1, "end": 5}, {"index": 0, "start": 6, "end": 9}]}, "trim 2 lần"),
        ]
        for label, extra, want in cases:
            st, resp = post_job({**ao, **extra}, [], [a25])
            rep.check(st == 400 and want in str(resp.get("error", "")), f"400: {label}", f"{st} {str(resp.get('error', ''))[:90]}")
        # Không trim → hành vi cũ: audio 25s nguyên vẹn.
        _, _, (t0,) = run(rep, "2g không trim", ao, [], [a25])
        rep.check(abs(duration(t0) - 25) < 0.3, "không trim → 25s (hành vi cũ)", f"{duration(t0):.2f}")
    finally:
        try:
            os.killpg(os.getpgid(proc.pid), 15)
        except Exception:
            proc.kill()
    return rep.summary()


if __name__ == "__main__":
    sys.exit(0 if main() else 1)
