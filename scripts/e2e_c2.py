#!/usr/bin/env python3
"""Nghiệm thu C2 (backend) — nhạc nền + ducking + loudnorm, mẫu đặt tên, template kênh.

Server riêng (cổng 3212, data dir riêng).Radio 20s = [chuông 1kHz 2s, im 2s]×5; nhạc nền 8s = sine 440Hz mono 22.05k.

 1. Job A: x_16x9 + bgm 8s + loudnorm chính xác (2 lượt) → 20s, 1 stream audio stereo, ebur128 ≈ -14 LUFS (±1).
 2. Job B: audio_only (MP3) + bgm + ducking + loudnorm 1 lượt → 20s stereo, ≈ -14 LUFS, tên radio_audio_only.mp3.
 3. Job C/D: audio_only + bgm 40%, không loudnorm — D bật ducking: nhạc nền ngay sau chuông (còn bị nén) nhỏ hơn
    hẳn cuối đoạn im (đã hồi phục); C (không ducking) hai cửa sổ ngang nhau.
 4. Mẫu đặt tên: /api/output-names ({ten},{preset},{ngay},{phan}, zip, thẻ lạ → 400) + job thật audio_only với
    {ten}_{ngay}_{preset} → Kem-chong-nang_<ngay>_audio_only.mp3.
 5. Template kênh: PUT multipart (logo + font) → GET list/detail/logo/font → PUT cập nhật (giữ logo/font) →
    version 2 / preset lạ → 400; slug traversal/lỗi → không 200; file hỏng trong thư mục → warning; DELETE.

Chạy: python3 scripts/e2e_c2.py
"""
import datetime
import json
import os
import re
import shutil
import subprocess
import sys
import time
import urllib.error
import urllib.request
import uuid

import numpy as np

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))  # thư mục gốc repo (chứa Cargo.toml)
BIN = f"{ROOT}/target/release/radio-video-merger"
RUN = f"{ROOT}/e2e_run/c2"
os.makedirs(RUN, exist_ok=True)
PORT = int(os.environ.get("RVM_E2E_C2_PORT", "3212"))
BASE = f"http://127.0.0.1:{PORT}"
DATA, OUT = f"{RUN}/data", f"{RUN}/out"
MEDIA = os.environ.get("RVM_E2E_MEDIA", os.path.join(ROOT, "e2e_media"))
if not os.path.exists(f"{MEDIA}/v1.mp4"):  # tự sinh media test khi thiếu (cần ffmpeg)
    import sys as _sys
    _sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    from e2e_lib import ensure_media as _ensure_media
    _ensure_media()
LOGO, FONT, BG = f"{MEDIA}/logo.png", f"{MEDIA}/font.ttf", f"{MEDIA}/bg.mp4"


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


def ffmpeg(args):
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", *args], check=True)


def probe(path):
    return json.loads(subprocess.check_output(["ffprobe", "-v", "error", "-show_streams", "-show_format", "-of", "json", path]))


def audio_streams(info):
    return [s for s in info["streams"] if s["codec_type"] == "audio"]


def lufs(path):
    err = subprocess.run(["ffmpeg", "-nostats", "-i", path, "-af", "ebur128", "-f", "null", "-"],
                         capture_output=True, text=True).stderr
    m = re.findall(r"I:\s+(-?[\d.]+) LUFS", err)
    return float(m[-1]) if m else float("nan")


def band_db(path, ss, t, f=440.0):
    """Cường độ (dB) của tần số f trong cửa sổ [ss, ss+t] — FFT trên PCM mono 8k."""
    raw = subprocess.check_output(["ffmpeg", "-v", "error", "-ss", str(ss), "-t", str(t), "-i", path,
                                   "-ac", "1", "-ar", "8000", "-f", "s16le", "-"])
    x = np.frombuffer(raw, dtype=np.int16).astype(float) / 32768.0
    if len(x) < 800:
        return -120.0
    spec = np.abs(np.fft.rfft(x * np.hanning(len(x))))
    freqs = np.fft.rfftfreq(len(x), 1 / 8000)
    i = int(np.argmin(np.abs(freqs - f)))
    return round(20 * np.log10(spec[max(0, i - 1):i + 2].max() / len(x) * 2 + 1e-12), 1)


def multipart(fields, files):
    b = uuid.uuid4().hex
    body = b""
    for k, v in fields.items():
        body += f"--{b}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n".encode()
    for name, fn, path, mime in files:
        body += f"--{b}\r\nContent-Disposition: form-data; name=\"{name}\"; filename=\"{fn}\"\r\nContent-Type: {mime}\r\n\r\n".encode()
        body += open(path, "rb").read() + b"\r\n"
    body += f"--{b}--\r\n".encode()
    return body, f"multipart/form-data; boundary={b}"


def req(method, path, data=None, headers=None):
    r = urllib.request.Request(BASE + path, data=data, method=method, headers=headers or {})
    try:
        resp = urllib.request.urlopen(r, timeout=300)
        return resp.status, resp.read(), dict(resp.headers)
    except urllib.error.HTTPError as e:
        return e.code, e.read(), dict(e.headers)


def jreq(method, path, obj):
    st, b, _ = req(method, path, json.dumps(obj).encode(), {"Content-Type": "application/json"})
    return st, json.loads(b or b"{}")


def start_server():
    shutil.rmtree(RUN, ignore_errors=True)
    os.makedirs(DATA)
    os.makedirs(OUT)
    env = dict(os.environ, RVM_DATA_DIR=DATA, RVM_PORT=str(PORT))
    p = subprocess.Popen([BIN], env=env, stdout=open(f"{RUN}/server.log", "w"), stderr=subprocess.STDOUT)
    for _ in range(150):
        try:
            urllib.request.urlopen(BASE + "/api/presets", timeout=2)
            return p
        except Exception:
            time.sleep(0.3)
    raise SystemExit("server không lên — xem " + f"{RUN}/server.log")


def post_job(opts, files):
    body, ct = multipart({"options": json.dumps(opts)}, files)
    st, b, _ = req("POST", "/api/jobs", body, {"Content-Type": ct})
    assert st == 200, (st, b[:300])
    return json.loads(b)["job_id"]


def wait_job(jid, timeout=600):
    t0 = time.time()
    while time.time() - t0 < timeout:
        st, b, _ = req("GET", f"/api/jobs/{jid}")
        d = json.loads(b)
        if d.get("status") in ("done", "error", "failed", "cancelled"):
            return d
        time.sleep(1)
    raise SystemExit(f"job {jid} quá hạn")


def fetch_output(jid, child, name):
    key = child.get("key") or child["preset_id"]
    st, b, h = req("GET", f"/api/jobs/{jid}/download/{key}")
    cd = next((v for k, v in h.items() if k.lower() == "content-disposition"), "")
    m = re.search(r"filename\*=UTF-8''([^;]+)", cd) or re.search(r'filename="([^"]+)"', cd)
    fname = urllib.parse.unquote(m.group(1)) if m else ""
    path = f"{OUT}/{name}"
    open(path, "wb").write(b)
    return st, fname, path, b


def main():
    import urllib.parse  # noqa: F401 — dùng trong fetch_output
    globals()["urllib"].parse = urllib.parse
    R = Report("C2 E2E")
    proc = start_server()
    try:
        radio, bgm = f"{RUN}/radio20.wav", f"{RUN}/bgm8.wav"
        ffmpeg(["-f", "lavfi", "-i", "aevalsrc=if(lt(mod(t\\,4)\\,2)\\,0.25*sin(2*PI*1000*t)\\,0):s=44100:d=20",
                "-ac", "1", "-c:a", "pcm_s16le", radio])
        ffmpeg(["-f", "lavfi", "-i", "sine=frequency=440:duration=8:sample_rate=22050", "-ac", "1", "-c:a", "pcm_s16le", bgm])
        today = datetime.date.today().isoformat()

        # ---------------------------------------------------------- 1. Job A: video + loudnorm chính xác
        print("\n[1] x_16x9 + bgm 8s + loudnorm chính xác")
        jid = post_job({"presets": [{"id": "x_16x9"}], "volume": 100, "mix": {"bgm_volume": 15, "loudnorm": True, "loudnorm_precise": True}},
                       [("videos", "bg.mp4", BG, "video/mp4"), ("audio", "radio20.wav", radio, "audio/wav"), ("bgm", "bgm8.wav", bgm, "audio/wav")])
        d = wait_job(jid)
        R.check(d["status"] == "done" and not d.get("error"), "job A done, không lỗi", str(d.get("error")))
        R.check(not any("không đo được" in n for n in d.get("notes", [])), "lượt đo loudnorm chạy được (không rơi về 1 lượt)", str(d.get("notes")))
        ch = [c for c in d["children"] if c["status"] == "done"]
        st, fname, path, _ = fetch_output(jid, ch[0], "a.mp4")
        info = probe(path)
        auds = audio_streams(info)
        dur = float(info["format"]["duration"])
        l = lufs(path)
        R.check(st == 200 and fname == "radio_x_16x9_1280x720.mp4", "tên mặc định giữ nguyên (không có mẫu)", f"{fname}")
        R.check(len(auds) == 1 and auds[0]["channels"] == 2, "1 stream audio stereo", str([(a["channels"], a["codec_name"]) for a in auds]))
        R.check(abs(dur - 20) <= 0.5, "độ dài đúng 20s (bgm 8s lặp, không kéo dài)", f"{dur:.2f}s")
        R.check(abs(l + 14) <= 1.0, "ebur128 ≈ -14 LUFS (±1)", f"{l:.2f} LUFS")

        # ---------------------------------------------------------- 2. Job B: MP3 + ducking + loudnorm 1 lượt
        print("\n[2] audio_only + bgm + ducking + loudnorm 1 lượt")
        jid = post_job({"presets": [{"id": "audio_only"}], "mix": {"bgm_volume": 15, "ducking": True, "loudnorm": True}},
                       [("audio", "radio20.wav", radio, "audio/wav"), ("bgm", "bgm8.wav", bgm, "audio/wav")])
        d = wait_job(jid)
        st, fname, path, _ = fetch_output(jid, d["children"][0], "b.mp3")
        auds = audio_streams(probe(path))
        dur = float(probe(path)["format"]["duration"])
        l = lufs(path)
        R.check(d["status"] == "done" and fname == "radio_audio_only.mp3", "MP3 giữ tên mặc định", f"{fname}")
        R.check(len(auds) == 1 and auds[0]["channels"] == 2 and abs(dur - 20) <= 0.5, "MP3 stereo, 20s", f"{[(a['channels']) for a in auds]} {dur:.2f}s")
        R.check(abs(l + 14) <= 1.0, "MP3 ebur128 ≈ -14 LUFS (±1)", f"{l:.2f} LUFS")

        # ---------------------------------------------------------- 3. Job C/D: ducking
        print("\n[3] ducking bật vs tắt")
        res = {}
        for tag, duck in (("c", False), ("d", True)):
            jid = post_job({"presets": [{"id": "audio_only"}], "mix": {"bgm_volume": 40, "ducking": duck, "duck_release_ms": 2000}},
                           [("audio", "radio20.wav", radio, "audio/wav"), ("bgm", "bgm8.wav", bgm, "audio/wav")])
            d = wait_job(jid)
            _, _, path, _ = fetch_output(jid, d["children"][0], f"{tag}.mp3")
            early = band_db(path, 2.02, 0.15)   # ngay sau chuông: còn bị nén (release 2000ms)
            late = band_db(path, 3.6, 0.3)     # cuối đoạn im: đã hồi phục
            res[tag] = (early, late, early - late)
        R.check(res["c"][1] > -70, "nhạc nền có trong bản trộn (440Hz ở đoạn im)", str(res["c"]))
        R.check(abs(res["c"][2]) <= 4, "không ducking: nhạc nền đều ở đầu/cuối đoạn im", str(res["c"]))
        R.check(res["d"][2] <= -6, "ducking (release 2000ms): nhạc nền nhỏ hơn ≥6dB ngay sau chuông", str(res["d"]))

        # ---------------------------------------------------------- 4. Mẫu đặt tên
        print("\n[4] mẫu đặt tên")
        st, d = jreq("POST", "/api/output-names", {"output_name": "Kem chống nắng", "strip": True, "presets": ["tiktok_9x16", "fb_feed_4x5"], "pattern": "{ten}_{ngay}_{preset}"})
        R.check(st == 200 and [f["name"] for f in d["files"]] == [f"Kem-chong-nang_{today}_tiktok_9x16.mp4", f"Kem-chong-nang_{today}_fb_feed_4x5.mp4"],
               "xem trước {ten}_{ngay}_{preset} nhiều preset", str([f["name"] for f in d["files"]]))
        R.check(d.get("zip") == f"Kem-chong-nang_{today}.zip", "tên zip bỏ thẻ preset", str(d.get("zip")))
        st, d = jreq("POST", "/api/output-names", {"output_name": "Kem chống nắng", "strip": True, "presets": ["tiktok_9x16"], "pattern": "{ten}_{phan}", "parts": 3})
        R.check(st == 200 and d["files"][0]["parts"] == [f"Kem-chong-nang_{i}.mp4" for i in (1, 2, 3)], "xem trước {phan} khi chia 3 phần (thẻ = số phần)", str(d["files"][0]["parts"]))
        st, d = jreq("POST", "/api/output-names", {"output_name": "", "strip": False, "presets": ["tiktok_9x16"], "pattern": "{ngay}"})
        R.check(st == 200 and d["files"][0]["name"] == f"{today}.mp4", "{ngay} không tên → <ngày>.mp4", str(d["files"][0]["name"]))
        # F2: lỗi API có dạng {error: {code, message}}.
        st, d = jreq("POST", "/api/output-names", {"output_name": "X", "strip": False, "presets": ["tiktok_9x16"], "pattern": "{ten}/{khac}"})
        err = d.get("error")
        msg = err.get("message", "") if isinstance(err, dict) else str(err)
        R.check(st == 400 and isinstance(err, dict) and err.get("code") == "bad_request" and "{khac}" in msg, "thẻ lạ → 400", str(d))
        st, d = jreq("POST", "/api/output-names", {"output_name": "", "strip": False, "presets": ["tiktok_9x16"]})
        R.check(st == 200 and d.get("fallback") is True, "mẫu mặc định + tên rỗng → fallback", str(d))
        st, d = jreq("GET", "/api/name-tokens", None)
        # {stt} = số thứ tự bộ file, chỉ xuất hiện khi xuất nhiều bộ (có từ trước F2).
        R.check(st == 200 and [t["token"] for t in d["tokens"]] == ["{ten}", "{preset}", "{ngay}", "{phan}", "{stt}"] and d["default"] == "{ten}", "GET /api/name-tokens", str(d))
        jid = post_job({"presets": [{"id": "audio_only"}], "output_name": "Kem chống nắng", "output_name_strip": True, "output_pattern": "{ten}_{ngay}_{preset}"},
                       [("audio", "radio20.wav", radio, "audio/wav")])
        d = wait_job(jid)
        _, fname, _, _ = fetch_output(jid, d["children"][0], "e.mp3")
        R.check(fname == f"Kem-chong-nang_{today}_audio_only.mp3", "job thật: file theo mẫu {ten}_{ngay}_{preset}", fname)
        jid = post_job({"presets": [{"id": "audio_only"}], "output_name": "../../etc/passwd", "output_pattern": "{ten}"},
                       [("audio", "radio20.wav", radio, "audio/wav")])
        d = wait_job(jid)
        _, fname, _, _ = fetch_output(jid, d["children"][0], "f.mp3")
        R.check(fname == "etcpasswd.mp3", "tên có path traversal vẫn qua sanitize_filename (mất dấu /)", fname)

        # ---------------------------------------------------------- 5. Template kênh
        print("\n[5] template kênh")
        slug = "kenh-thu-c2"
        opts = {"presets": [{"id": "tiktok_9x16"}], "volume": 120, "fade_out": 1.5, "fit_mode": "pad",
                "mix": {"bgm_volume": 30, "ducking": True, "duck_threshold_db": -30},
                "output_pattern": "{ten}_{ngay}", "watermark": {"enabled": True, "kind": "logo"},
                "text": {"font": {"kind": "upload", "id": "font.ttf"}}}
        body, ct = multipart({"template": json.dumps({"version": 1, "name": "Kênh thử C2", "options": opts, "slug": slug})},
                             [("logo", "logo.png", LOGO, "image/png"), ("font", "font.ttf", FONT, "font/ttf")])
        st, b, _ = req("PUT", f"/api/templates/{slug}", body, {"Content-Type": ct})
        d = json.loads(b)
        R.check(st == 200 and d.get("slug") == slug and d.get("version") == 1, "PUT tạo template", f"{st} {b[:200]}")
        R.check(d.get("has_logo") is True and d.get("has_font") is True and d.get("font_name") == "font.ttf", "logo + font lưu kèm", str((d.get("has_logo"), d.get("has_font"), d.get("font_name"))))
        R.check(d.get("options", {}).get("audio", {}).get("volume") == 120 and d["options"].get("output_pattern") == "{ten}_{ngay}", "options chuẩn hoá (audio lồng, mẫu giữ)", str(d.get("options", {}).get("audio")))
        st, b, h = req("GET", f"/api/templates/{slug}/logo")
        R.check(st == 200 and b[:4] == b"\x89PNG" and "image/png" in str(h).lower(), "GET logo (inline, png)", f"{st} {h.get('Content-Type')}{h.get('content-type')}")
        st, b, h = req("GET", f"/api/templates/{slug}/font")
        R.check(st == 200 and len(b) > 1000 and "font.ttf" in str(h), "GET font (attachment)", f"{st} {list(h.items())[:6]}")
        st, b, _ = req("GET", "/api/templates")
        d = json.loads(b)
        R.check(st == 200 and any(t["slug"] == slug and t["name"] == "Kênh thử C2" and t["has_logo"] and t["has_font"] for t in d["templates"]) and not d["warnings"], "GET list", str(d)[:200])
        body, ct = multipart({"template": json.dumps({"version": 1, "name": "Kênh C2 (sửa)", "options": {"presets": [{"id": "tiktok_9x16"}], "volume": 80}})}, [])
        st, b, _ = req("PUT", f"/api/templates/{slug}", body, {"Content-Type": ct})
        d = json.loads(b)
        R.check(st == 200 and d["name"] == "Kênh C2 (sửa)" and d["options"]["audio"]["volume"] == 80, "PUT cập nhật tên + volume", f"{st} {b[:200]}")
        R.check(d["has_logo"] is True and d["has_font"] is True, "cập nhật không gửi lại logo/font → giữ nguyên", str((d["has_logo"], d["has_font"])))
        R.check(d["updated_at"] >= d["created_at"], "updated_at ≥ created_at", f"{d['created_at']} → {d['updated_at']}")
        for label, payload in [("version 2", {"version": 2, "name": "X", "options": {"presets": [{"id": "tiktok_9x16"}]}}),
                               ("preset lạ", {"version": 1, "name": "X", "options": {"presets": [{"id": "khong_co"}]}}),
                               ("tên rỗng", {"version": 1, "name": "  ", "options": {"presets": [{"id": "tiktok_9x16"}]}}),
                               ("mix ngoài khoảng", {"version": 1, "name": "X", "options": {"presets": [{"id": "tiktok_9x16"}], "mix": {"duck_ratio": 99}}})]:
            body, ct = multipart({"template": json.dumps(payload)}, [])
            st, b, _ = req("PUT", "/api/templates/{slug}".format(slug=slug), body, {"Content-Type": ct})
            # F2: lỗi API có dạng {error: {code, message}}.
            err = json.loads(b).get("error")
            R.check(st == 400 and isinstance(err, dict) and err.get("code") == "bad_request" and err.get("message"),
                    f"PUT {label} → 400", f"{st} {b[:120]}")
        for path in ("/api/templates/..%2F..%2Fetc%2Fpasswd", "/api/templates/A", "/api/templates/a%2Fb"):
            st, _, _ = req("GET", path)
            R.check(st in (400, 404), f"slug lạ bị từ chối: {path}", str(st))
        body, ct = multipart({"template": json.dumps({"version": 1, "name": "X", "options": {"presets": [{"id": "tiktok_9x16"}]}})}, [])
        st, b, _ = req("PUT", "/api/templates/..%2Fetc", body, {"Content-Type": ct})
        d = json.loads(b) if st == 200 else {}
        R.check(st == 200 and re.fullmatch(r"[a-z0-9-]+", d.get("slug", "")) and not os.path.exists(f"{DATA}/../etc") and not os.path.exists(f"{DATA}/etc"),
               "PUT slug dạng traversal bị làm sạch thành slug an toàn (không ghi ra ngoài templates/)", f"{st} {d.get('slug')}")
        req("DELETE", "/api/templates/etc")
        # File hỏng trong thư mục template → list báo warning và bỏ qua
        for s, text in (("ver2", json.dumps({"version": 2, "name": "Cũ", "options": {"presets": [{"id": "tiktok_9x16"}]}})), ("bad", "{")):
            os.makedirs(f"{DATA}/templates/{s}", exist_ok=True)
            open(f"{DATA}/templates/{s}/template.json", "w").write(text)
        st, b, _ = req("GET", "/api/templates")
        d = json.loads(b)
        R.check(all(t["slug"] not in ("ver2", "bad") for t in d["templates"]) and any("ver2" in w and "phiên bản 2" in w for w in d["warnings"]) and any("bad" in w for w in d["warnings"]),
               "file version 2 / JSON hỏng → bỏ qua + warning", str(d["warnings"]))
        st, b, _ = req("GET", f"/api/templates/{slug}")
        d = json.loads(b)
        R.check(st == 200 and d["name"] == "Kênh C2 (sửa)" and [p["id"] for p in d["options"]["presets"]] == ["tiktok_9x16"], "GET detail", f"{st}")
        st, b, _ = req("DELETE", f"/api/templates/{slug}")
        R.check(st == 200 and json.loads(b) == {"ok": True, "slug": slug}, "DELETE", b[:80])
        st, _, _ = req("GET", f"/api/templates/{slug}")
        st2, _, _ = req("DELETE", f"/api/templates/{slug}")
        R.check(st == 404 and st2 == 404, "GET/DELETE sau khi xoá → 404", f"{st} {st2}")
        R.check(not os.path.exists(f"{DATA}/templates/{slug}"), "thư mục template đã xoá khỏi đĩa")
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=10)
        except Exception:
            proc.kill()
    ok = R.summary()
    open(f"{RUN}/report.txt", "w").write("\n".join(("✓ " if r[0] else "✗ ") + r[1] + (f" — {r[2]}" if r[2] else "") for r in R.rows) + f"\n=== {R.title}: {sum(r[0] for r in R.rows)}/{len(R.rows)} PASS ===\n")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
