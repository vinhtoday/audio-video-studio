#!/usr/bin/env python3
"""E2E CỰC SÂU đợt 3 — LINH HOẠT ĐẦU VÀO: các 'monster input' thật.

T: VIDEO XOAY metadata (bug B1 — bug lớn nhất của đợt này)
   T1 tạo video 1920x1080 + rotation 90 (như iPhone dọc) → render tiktok
      9x16: output PHẢI dọc hợp lệ (không phải video ngang crop méo).
   T2 rotation 270 → vẫn upright.
   T3 rotation 180 → upright.
   T4 preset original + rotation 90 → output dọc đúng chiều.

V: FORMAT LẠ
   V1 mkv (matroska) → render OK.
   V2 webm (vp9) → render OK.
   V3 mov (qtrle/mjpeg?) → dùng mov h264 chuẩn.
   V4 VFR (testsrc với pts gợn) → render OK, duration chuẩn.
   V5 4K (3840x2160) → preset x_16x9 720p, kiểm downscale.

E: INPUT XẤU (phải fail ĐẸP, không panic, không treo)
   E1 file text đặt tên .mp4 → lỗi rõ "không chứa stream video".
   E2 file 0 byte .mp4 → lỗi rõ.
   E3 zip đặt tên .mp3 → lỗi "không chứa stream audio".
   E4 srt lệch format (thiếu index, timestamp rác) → phụ đề burn vẫn được
      hoặc lỗi rõ (ffmpeg tự bỏ dòng hỏng) — KHÔNG treo.
   E5 logo .jpg (không phải png) → watermark logo vẫn burn.
   E6 audio 1s + clip dài → -t 1s, output 1s.

K: KẾT HỢP
   K1 3 clip: 1 dọc rotation 90 + 1 ngang + 1 vuông → chuỗi chung OK.
   K2 8 preset cùng lúc (max) → tất cả done, đúng số children.
"""
import json, os, subprocess, sys, time, requests
import tempfile

BASE = os.environ.get("RVM_E2E_BASE", "http://127.0.0.1:3000")
D = os.environ.get("RVM_E2E_MEDIA_LEGACY", os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "e2e_media", "legacy"))  # media đợt này

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import e2e_lib as _lib  # noqa: E402

if not _lib.ensure_server(BASE):
    raise SystemExit("server không chạy được — xem e2e_run/server-<cổng>/server.log")

fails = []

def check(name, ok, detail=""):
    print(f"{'✓' if ok else '✗'} {name} {detail}")
    if not ok:
        fails.append(name)

def sh(cmd, **kw):
    return subprocess.run(cmd, capture_output=True, text=True, **kw)

def probe_file(path):
    r = sh(["ffprobe", "-v", "error", "-show_entries",
            "stream=codec_type,width,height:format=duration",
            "-show_entries", "stream_tags=rotate,side_data_list",
            "-of", "json", path])
    if r.returncode != 0:
        return None
    return json.loads(r.stdout)

def base_opts(presets, **over):
    o = {
        "volume": 100, "fade_out": 0, "fast_mode": False, "fit_mode": "cover",
        "xfade_duration": 0, "xfade_transition": "fade",
        "presets": [{"id": p} if isinstance(p, str) else p for p in presets],
        "text": {"enabled": False, "content": "", "font": {"kind": "default"}, "size_px": 42,
                 "color": "#FFFFFF", "border_w": 3, "border_color": "#000000",
                 "position": "bottom", "start_sec": None, "end_sec": None},
        "subtitle": {"enabled": False, "font_size": 28, "color": "#FFFFFF", "font": {"kind": "default"}},
        "watermark": {"enabled": False, "kind": "text", "channel_name": "", "font": {"kind": "default"},
                      "size_px": 36, "color": "#FFFFFF", "border_w": 2, "border_color": "#000000",
                      "shadow": False, "opacity_pct": 70, "margin_px": 24, "position": "bottom_right",
                      "logo_scale_pct": 18, "moving": False, "move_every_sec": 5},
    }
    o.update(over)
    return o

def submit(videos, audios, opts, extra=None, expect_ok=True):
    files = []
    for v in videos:
        files.append(("videos", (v.split("/")[-1], open(v, "rb"))))
    for a in audios:
        files.append(("audio", (a.split("/")[-1], open(a, "rb"))))
    if extra:
        files += extra
    r = requests.post(f"{BASE}/api/jobs", files=files,
                      data={"options": json.dumps(opts)}, timeout=180)
    if r.status_code != 200:
        return None, r.json().get("error", f"HTTP {r.status_code}")
    return r.json()["job_id"], None

def wait_done(job, timeout=420):
    t0 = time.time()
    while time.time() - t0 < timeout:
        d = requests.get(f"{BASE}/api/jobs/{job}", timeout=10).json()
        if d["status"] in ("done", "error", "cancelled"):
            return d
        time.sleep(0.7)
    return {"status": "timeout"}

def download(job, preset):
    r = requests.get(f"{BASE}/api/jobs/{job}/download/{preset}", timeout=180)
    if r.status_code != 200:
        return None
    path = os.path.join(tempfile.gettempdir(), f"out_{preset}.mp4")
    open(path, "wb").write(r.content)
    return path

def out_dims(path):
    p = probe_file(path)
    if not p:
        return None, None
    for st in p.get("streams", []):
        if st.get("codec_type") == "video":
            return st.get("width"), st.get("height")
    return None, None

def out_dur(path):
    p = probe_file(path)
    return float(p["format"]["duration"]) if p else None

import os
os.makedirs(D, exist_ok=True)

print("=" * 70)
print("Chuẩn bị media dị (xoay/VFR/4K/mkv/webm...)")
print("=" * 70)
FF = "ffmpeg -hide_banner -loglevel error -y".split()

# Video xoay (như iPhone): encode sạch rồi GHI display matrix bằng chính
# ffmpeg (-display_rotation là INPUT option: đặt TRƯỚC -i, copy codec).
sh(FF + ["-f", "lavfi", "-i", "testsrc2=duration=4:size=1920x1080:rate=30",
         "-c:v", "libx264", "-preset", "veryfast", f"{D}/clean_h.mp4"])
for deg, name in [(90, "rot90"), (180, "rot180"), (270, "rot270")]:
    sh(["ffmpeg", "-hide_banner", "-loglevel", "error", "-y",
        "-display_rotation", str(deg), "-i", f"{D}/clean_h.mp4",
        "-c", "copy", f"{D}/{name}.mp4"])
r90 = sh(["ffprobe", "-v", "error", "-select_streams", "v:0",
          "-show_entries", "stream_side_data=rotation", "-of", "json", f"{D}/rot90.mp4"])
has_rot = "rotation" in r90.stdout and '"rotation": 90' in r90.stdout.replace(" ", " ")
print("rot90 rotation check:", r90.stdout.strip().replace("\n", " ")[:100])
# mkv / webm / mov
sh(FF + ["-f", "lavfi", "-i", "testsrc2=duration=3:size=640x360:rate=30",
         "-c:v", "libx264", f"{D}/clip.mkv"])
sh(FF + ["-f", "lavfi", "-i", "testsrc2=duration=3:size=640x360:rate=30",
         "-c:v", "libvpx-vp9", "-b:v", "300k", f"{D}/clip.webm"])
sh(FF + ["-f", "lavfi", "-i", "testsrc2=duration=3:size=640x360:rate=30",
         "-c:v", "libx264", "-f", "mov", f"{D}/clip.mov"])
# VFR: concat 2 đoạn fps khác nhau
sh(FF + ["-f", "lavfi", "-i", "testsrc2=duration=2:size=640x360:rate=30", "-c:v", "libx264", f"{D}/vfr_a.mp4"])
sh(FF + ["-f", "lavfi", "-i", "testsrc2=duration=2:size=640x360:rate=15", "-c:v", "libx264", f"{D}/vfr_b.mp4"])
sh(["ffmpeg", "-hide_banner", "-loglevel", "error", "-y",
    "-i", f"{D}/vfr_a.mp4", "-i", f"{D}/vfr_b.mp4",
    "-filter_complex", "[0:v][1:v]concat=n=2:v=1:a=0[v]",
    "-map", "[v]", "-c:v", "libx264", f"{D}/vfr.mp4"])
# 4K
sh(FF + ["-f", "lavfi", "-i", "testsrc2=duration=3:size=3840x2160:rate=24",
         "-c:v", "libx264", "-preset", "ultrafast", "-crf", "30", f"{D}/big4k.mp4"])
# audio 8s + 1s
sh(FF + ["-f", "lavfi", "-i", "sine=frequency=440:duration=8", "-c:a", "libmp3lame", f"{D}/tone8s.mp3"])
sh(FF + ["-f", "lavfi", "-i", "sine=frequency=440:duration=1", "-c:a", "libmp3lame", f"{D}/tone1s.mp3"])
# input xấu
open(f"{D}/fake_text.mp4", "w").write("day khong phai video, chi la text thoi\n" * 50)
open(f"{D}/empty.mp4", "wb").write(b"")
with open(f"{D}/fake_zip.mp3", "wb") as f:
    f.write(b"PK\x03\x04" + b"\x00" * 200)
# srt lệch
open(f"{D}/bad.srt", "w").write("""1
00:00:00,000 --> 00:00:02,000
Dòng đầu ổn

không có số thứ tự
00:00:02,000 --> rác
Dòng hỏng timestamp

2
00:00:04,000 --> 00:00:06,000
Dòng cuối vẫn ổn
""")
# logo jpg
sh(FF + ["-f", "lavfi", "-i", "color=red:size=200x200:duration=1",
         "-frames:v", "1", f"{D}/logo.jpg"])

print("Media xong. Bắt đầu test.\n")

# ================================================================ T: XOAY
print("=" * 70)
print("T. VIDEO XOAY (rotation metadata) — bug nghiêm trọng nhất")
print("=" * 70)
if has_rot:
    job, err = submit([f"{D}/rot90.mp4"], [f"{D}/tone8s.mp3"], base_opts(["tiktok_9x16"]))
    d = wait_done(job) if job else {"status": "no", "error": err}
    check("T1 rot90 → tiktok render done", d["status"] == "done", d.get("error") or "")
    if d["status"] == "done":
        p = download(job, "tiktok_9x16")
        w, h = out_dims(p)
        # Source 1920x1080 xoay 90 → hiển thị 1080x1920 (dọc). Preset dọc
        # 1080x1920: crop gần như không cắt gì. Nếu KHÔNG áp rotation,
        # ffmpeg thấy 1920x1080 → cover vào 1080x1920 sẽ crop 2 bên nặng.
        check("T1 output đúng 1080x1920", (w, h) == (1080, 1920), f"{w}x{h}")

    job, err = submit([f"{D}/rot270.mp4"], [f"{D}/tone8s.mp3"], base_opts(["tiktok_9x16"]))
    d = wait_done(job) if job else {"status": "no", "error": err}
    check("T2 rot270 render done", d["status"] == "done", d.get("error") or "")
    if d["status"] == "done":
        p = download(job, "tiktok_9x16")
        w, h = out_dims(p)
        check("T2 output 1080x1920", (w, h) == (1080, 1920), f"{w}x{h}")

    job, err = submit([f"{D}/rot180.mp4"], [f"{D}/tone8s.mp3"], base_opts(["fb_yt_16x9"]))
    d = wait_done(job) if job else {"status": "no", "error": err}
    check("T3 rot180 render done", d["status"] == "done", d.get("error") or "")
    if d["status"] == "done":
        p = download(job, "fb_yt_16x9")
        w, h = out_dims(p)
        check("T3 output 1920x1080", (w, h) == (1920, 1080), f"{w}x{h}")

    job, err = submit([f"{D}/rot90.mp4"], [f"{D}/tone8s.mp3"], base_opts(["original"]))
    d = wait_done(job) if job else {"status": "no", "error": err}
    check("T4 rot90 + original done", d["status"] == "done", d.get("error") or "")
    if d["status"] == "done":
        p = download(job, "original")
        w, h = out_dims(p)
        # 1920x1080 xoay 90 → 1080x1920 sau khi upright.
        check("T4 original upright 1080x1920", (w, h) == (1080, 1920), f"{w}x{h}")
else:
    print("⚠ ffmpeg này không ghi được display matrix — bỏ qua nhóm T")

# ================================================================ V: FORMAT
print()
print("=" * 70)
print("V. FORMAT LẠ")
print("=" * 70)
for name, fname in [("V1 mkv", "clip.mkv"), ("V2 webm(vp9)", "clip.webm"), ("V3 mov", "clip.mov")]:
    job, err = submit([f"{D}/{fname}"], [f"{D}/tone8s.mp3"], base_opts(["x_16x9"]))
    d = wait_done(job) if job else {"status": "no", "error": err}
    check(f"{name} render done", d["status"] == "done", (d.get("error") or "")[:90])
    if d["status"] == "done":
        p = download(job, "x_16x9")
        w, h = out_dims(p)
        check(f"{name} output 1280x720", (w, h) == (1280, 720), f"{w}x{h}")

job, err = submit([f"{D}/vfr.mp4"], [f"{D}/tone8s.mp3"], base_opts(["x_16x9"]))
d = wait_done(job) if job else {"status": "no", "error": err}
check("V4 VFR render done", d["status"] == "done", d.get("error") or "")
if d["status"] == "done":
    p = download(job, "x_16x9")
    dur = out_dur(p)
    check("V4 VFR duration ~8s (lặp 2 lần 4s)", dur and 7.5 <= dur <= 8.5, f"{dur}s")

job, err = submit([f"{D}/big4k.mp4"], [f"{D}/tone8s.mp3"], base_opts(["x_16x9"]))
d = wait_done(job) if job else {"status": "no", "error": err}
check("V5 4K render done", d["status"] == "done", d.get("error") or "")
if d["status"] == "done":
    p = download(job, "x_16x9")
    w, h = out_dims(p)
    check("V5 4K downscale đúng 1280x720", (w, h) == (1280, 720), f"{w}x{h}")

# ================================================================ E: XẤU
print()
print("=" * 70)
print("E. INPUT XẤU — phải fail đẹp, không treo/panic")
print("=" * 70)
job, err = submit([f"{D}/fake_text.mp4"], [f"{D}/tone8s.mp3"], base_opts(["x_16x9"]))
d = wait_done(job) if job else {"status": "no", "error": err}
e1msg = (d.get("error") or err or "").lower()
check("E1 text giả .mp4 → error rõ (fail đẹp)", d["status"] == "error"
      and ("không chứa stream video" in e1msg or "không đọc được file video" in e1msg),
      (d.get("error") or err or "")[:80])

job, err = submit([f"{D}/empty.mp4"], [f"{D}/tone8s.mp3"], base_opts(["x_16x9"]))
d = wait_done(job) if job else {"status": "no", "error": err}
check("E2 file 0 byte → error rõ", d["status"] == "error"
      and ("không đọc được" in (d.get("error") or "").lower()
           or "không chứa stream" in (d.get("error") or "").lower()),
      (d.get("error") or err or "")[:80])

job, err = submit([f"{D}/clip.mkv"], [f"{D}/fake_zip.mp3"], base_opts(["x_16x9"]))
d = wait_done(job) if job else {"status": "no", "error": err}
check("E3 zip giả .mp3 → error rõ", d["status"] == "error"
      and "audio" in (d.get("error") or "").lower(),
      (d.get("error") or err or "")[:80])

# E4: srt lệch — burn-in phải chạy (ffmpeg tự bỏ dòng hỏng) hoặc lỗi rõ.
opts = base_opts(["x_16x9"])
opts["subtitle"] = {"enabled": True, "auto": False, "font_size": 28,
                    "color": "#FFFFFF", "font": {"kind": "default"}}
with open(f"{D}/bad.srt", "rb") as f:
    job, err = submit([f"{D}/clip.mkv"], [f"{D}/tone8s.mp3"], opts,
                      extra=[("subtitle", ("bad.srt", f))])
d = wait_done(job) if job else {"status": "no", "error": err}
check("E4 srt lệch → không treo (done/error đều OK, có thông tin)",
      d["status"] in ("done", "error"), f"status={d['status']} {(d.get('error') or '')[:60]}")

# E5: logo jpg
opts = base_opts(["x_16x9"])
opts["watermark"] = {"enabled": True, "kind": "logo", "channel_name": "", "font": {"kind": "default"},
                     "size_px": 36, "color": "#FFFFFF", "border_w": 2, "border_color": "#000000",
                     "shadow": False, "opacity_pct": 70, "margin_px": 24, "position": "bottom_right",
                     "logo_scale_pct": 18, "moving": False, "move_every_sec": 5}
with open(f"{D}/logo.jpg", "rb") as f:
    job, err = submit([f"{D}/clip.mkv"], [f"{D}/tone8s.mp3"], opts,
                      extra=[("logo", ("logo.jpg", f))])
d = wait_done(job) if job else {"status": "no", "error": err}
check("E5 logo .jpg burn done", d["status"] == "done", (d.get("error") or "")[:80])

# E6: audio 1s + clip 3s
job, err = submit([f"{D}/clip.mkv"], [f"{D}/tone1s.mp3"], base_opts(["x_16x9"]))
d = wait_done(job) if job else {"status": "no", "error": err}
check("E6 audio 1s done", d["status"] == "done", d.get("error") or "")
if d["status"] == "done":
    p = download(job, "x_16x9")
    dur = out_dur(p)
    check("E6 output cắt đúng ~1s", dur and 0.8 <= dur <= 1.3, f"{dur}s")

# ================================================================ K
print()
print("=" * 70)
print("K. KẾT HỢP")
print("=" * 70)
job, err = submit([f"{D}/rot90.mp4", f"{D}/clip.mkv", f"{D}/vfr.mp4"],
                  [f"{D}/tone8s.mp3"], base_opts(["tiktok_9x16"]))
d = wait_done(job) if job else {"status": "no", "error": err}
check("K1 xoay + ngang + VFR chung 1 chuỗi done", d["status"] == "done",
      (d.get("error") or "")[:90])

all8 = ["tiktok_9x16", "fb_feed_4x5", "fb_yt_16x9", "ig_feed_1x1",
        "threads_4x5", "x_16x9", "original"]
job, err = submit([f"{D}/clip.mkv"], [f"{D}/tone8s.mp3"], base_opts(all8))
d = wait_done(job, timeout=560) if job else {"status": "no", "error": err}
n_done = sum(1 for c in d.get("children", []) if c["status"] == "done")
check("K2 7 preset song song → đủ 7 done", d["status"] == "done" and n_done == 7,
      f"status={d['status']} done={n_done}/{d.get('total_count')}")

# Workspace sạch sau khi fail/done (B6): KHÔNG còn file input_* nào —
# thư mục outputs.zip nhỏ giữ lại cho route /download là hợp lệ.
import glob, os
ws = glob.glob(os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "workspace", "*"))
dirty = [d for d in ws if any(f.startswith("input_") for f in os.listdir(d))]
check("B6 workspace sạch (0 thư mục còn input rác)", len(dirty) == 0,
      f"{len(dirty)} thư mục còn input / {len(ws)} thư mục")

print()
print("=" * 70)
print(f"KẾT QUẢ: {'PASS TẤT CẢ' if not fails else 'FAIL: ' + str(fails)}")
print("=" * 70)
sys.exit(0 if not fails else 1)
