#!/usr/bin/env python3
"""E2E SÂU giai đoạn 3 — ma trận chức năng chữ overlay / phụ đề / watermark.

Chạy: python3 scripts/e2e_deep_phase3.py
Kết quả: từng check PASS/FAIL in ra, cuối cùng tóm tắt + exit code.
"""

import io
import json
import subprocess
import sys
import time

import requests
from PIL import Image

import os  # 0.9: thiếu import — script cũ chưa chạy lại từ lâu

BASE = os.environ.get("RVM_E2E_BASE", "http://127.0.0.1:3000")
MEDIA = os.environ.get("RVM_E2E_MEDIA_LEGACY", os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "e2e_media", "legacy"))
OUT = os.path.join(MEDIA, "deep")
RESULTS = []

import os
os.makedirs(OUT, exist_ok=True)

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import e2e_lib as _lib  # noqa: E402

_lib.ensure_legacy_media()  # bộ media legacy (clip1.mp4, radio8s.mp3…)
if not _lib.ensure_server(BASE):
    raise SystemExit("server không chạy được — xem e2e_run/server-<cổng>/server.log")


# ---------------------------------------------------------------- helpers
def check(name, cond, detail=""):
    RESULTS.append((name, bool(cond), detail))
    mark = "PASS" if cond else "FAIL"
    print(f"[{mark}] {name}" + (f" — {detail}" if detail and not cond else ""))


def create_job(opts, videos, audio, subtitle=None, logo=None, fonts=None):
    files = [("videos", (v.split("/")[-1], open(v, "rb"))) for v in videos]
    files.append(("audio", (audio.split("/")[-1], open(audio, "rb"))))
    if subtitle:
        files.append(("subtitle", ("subs.srt", open(subtitle, "rb"))))
    if logo:
        files.append(("logo", ("logo.png", open(logo, "rb"))))
    for fname, fpath in (fonts or []):
        files.append(("font", (fname, open(fpath, "rb"))))
    r = requests.post(f"{BASE}/api/jobs", files=files,
                      data={"options": json.dumps(opts)}, timeout=600)
    for _, (n, fh) in files:
        fh.close()
    return r


def wait_job(job_id, timeout=300):
    t0 = time.time()
    while time.time() - t0 < timeout:
        j = requests.get(f"{BASE}/api/jobs/{job_id}", timeout=10).json()
        if j["status"] in ("done", "error", "cancelled"):
            return j
        time.sleep(1)
    return {"status": "timeout"}


def download(job_id, preset, path):
    r = requests.get(f"{BASE}/api/jobs/{job_id}/download/{preset}", timeout=120)
    if r.status_code != 200:
        return False
    open(path, "wb").write(r.content)
    return True


def frame(path, t):
    r = subprocess.run(
        ["ffmpeg", "-loglevel", "error", "-ss", str(t), "-i", path,
         "-frames:v", "1", "-f", "image2pipe", "-vcodec", "png", "-"],
        capture_output=True)
    return Image.open(io.BytesIO(r.stdout)).convert("RGB")


def count(im, pred):
    return sum(1 for p in im.getdata() if pred(p))


def warm(p):            # màu chữ ấm #FFE082-ish
    r, g, b = p
    return r > 170 and g > 110 and b < 170 and r + g > b + 120


def bright(p):          # pixel sáng (trắng/gần trắng)
    return p[0] > 200 and p[1] > 200 and p[2] > 200


def redish(p):          # logo đỏ
    return p[0] > 150 and p[1] < 110 and p[2] < 110


def greenish(p):        # chữ xanh lá #00FF00
    return p[1] > 170 and p[0] < 120 and p[2] < 120


def yellowish(p):       # phụ đề vàng #FFFF00
    return p[0] > 180 and p[1] > 180 and p[2] < 120


def cleanup(job_id):
    try:
        requests.delete(f"{BASE}/api/jobs/{job_id}", timeout=10)
    except Exception:
        pass


# ---------------------------------------------------------------- trường hợp
print("=" * 62)
print("A. VỊ TRÍ CHỮ OVERLAY (3 band) — nền xám, chữ #00FF00")
print("=" * 62)
for pos, band in [("top", (0, 0.25)), ("middle", (0.375, 0.625)), ("bottom", (0.75, 1.0))]:
    opts = {"volume": 100, "fade_out": 0, "fast_mode": False, "fit_mode": "cover",
            "xfade_duration": 0, "presets": [{"id": "ig_feed_1x1"}],
            "text": {"enabled": True, "content": "ĐẬM CHẤT", "size_px": 72,
                     "color": "#00FF00", "border_w": 0, "position": pos}}
    r = create_job(opts, [f"{MEDIA}/gray.mp4"], f"{MEDIA}/radio8s.mp3")
    jid = r.json()["job_id"]
    j = wait_job(jid)
    ok = j["status"] == "done"
    if ok:
        p = f"{OUT}/a_{pos}.mp4"
        ok = download(jid, "ig_feed_1x1", p)
        if ok:
            im = frame(p, 2.0)
            w, h = im.size
            y0, y1 = int(band[0] * h), int(band[1] * h)
            band_im = im.crop((0, y0, w, y1))
            n_band = count(band_im, greenish)
            # kiểm band KHÔNG phải vị trí chữ phải gần như không có pixel xanh
            others = [(a, b) for a, b in [(0, 0.25), (0.375, 0.625), (0.75, 1.0)] if (a, b) != band]
            n_other = 0
            for a, b in others:
                oi = im.crop((0, int(a * h), w, int(b * h)))
                n_other += count(oi, greenish)
            check(f"A vị trí chữ {pos}: band có chữ ({n_band}px) + band khác sạch ({n_other}px)",
                  n_band > 300 and n_other < n_band * 0.15,
                  f"band={n_band}, others={n_other}")
    else:
        check(f"A vị trí chữ {pos}", False, f"status={j['status']}")
    cleanup(jid)

print()
print("=" * 62)
print("B. THỜI GIAN HIỆN CHỮ (chỉ start / chỉ end)")
print("=" * 62)
opts = {"volume": 100, "fade_out": 0, "fast_mode": False, "fit_mode": "cover",
        "xfade_duration": 0, "presets": [{"id": "ig_feed_1x1"}],
        "text": {"enabled": True, "content": "SAU 5S", "size_px": 72,
                 "color": "#00FF00", "border_w": 0, "position": "middle",
                 "start_sec": 5}}
r = create_job(opts, [f"{MEDIA}/gray.mp4"], f"{MEDIA}/radio8s.mp3")
jid = r.json()["job_id"]
j = wait_job(jid)
if j["status"] == "done":
    p = f"{OUT}/b_start.mp4"
    download(jid, "ig_feed_1x1", p)
    n_early = count(frame(p, 2.0), greenish)
    n_late = count(frame(p, 6.5), greenish)
    check(f"B chỉ start_sec=5: @2s không chữ ({n_early}), @6.5s có chữ ({n_late})",
          n_early < 30 and n_late > 300)
else:
    check("B chỉ start_sec", False, j["status"])
cleanup(jid)

opts["text"] = {"enabled": True, "content": "TRƯỚC 3S", "size_px": 72,
                "color": "#00FF00", "border_w": 0, "position": "middle",
                "end_sec": 3}
r = create_job(opts, [f"{MEDIA}/gray.mp4"], f"{MEDIA}/radio8s.mp3")
jid = r.json()["job_id"]
j = wait_job(jid)
if j["status"] == "done":
    p = f"{OUT}/b_end.mp4"
    download(jid, "ig_feed_1x1", p)
    n_early = count(frame(p, 2.0), greenish)
    n_late = count(frame(p, 6.5), greenish)
    check(f"B chỉ end_sec=3: @2s có chữ ({n_early}), @6.5s không ({n_late})",
          n_early > 300 and n_late < 30)
else:
    check("B chỉ end_sec", False, j["status"])
cleanup(jid)

print()
print("=" * 62)
print("C. WATERMARK TEXT — 4 góc + giữa (quadrant analysis)")
print("=" * 62)
def quadrant_counts(im, pred):
    w, h = im.size
    q = {
        "TL": im.crop((0, 0, w // 2, h // 2)),
        "TR": im.crop((w // 2, 0, w, h // 2)),
        "BL": im.crop((0, h // 2, w // 2, h)),
        "BR": im.crop((w // 2, h // 2, w, h)),
    }
    return {k: count(v, pred) for k, v in q.items()}, count(im.crop((w // 4, h // 4, 3 * w // 4, 3 * h // 4)), pred)

for pos, expect_q in [("top_left", "TL"), ("top_right", "TR"),
                      ("bottom_left", "BL"), ("bottom_right", "BR")]:
    opts = {"volume": 100, "fade_out": 0, "fast_mode": False, "fit_mode": "cover",
            "xfade_duration": 0, "presets": [{"id": "x_16x9"}],
            "watermark": {"enabled": True, "kind": "text", "channel_name": "WM.TK",
                          "size_px": 60, "color": "#FFFFFF", "border_w": 0,
                          "opacity_pct": 100, "margin_px": 16, "position": pos}}
    r = create_job(opts, [f"{MEDIA}/gray.mp4"], f"{MEDIA}/radio8s.mp3")
    jid = r.json()["job_id"]
    j = wait_job(jid)
    if j["status"] == "done":
        p = f"{OUT}/c_{pos}.mp4"
        download(jid, "x_16x9", p)
        qc, center = quadrant_counts(frame(p, 2.0), bright)
        best = max(qc, key=qc.get)
        check(f"C wm text {pos}: quadrant đúng ({expect_q}, {qc[expect_q]}px, center={center})",
              best == expect_q and qc[expect_q] > 100 and center < qc[expect_q] * 0.2,
              f"{qc} center={center}")
    else:
        check(f"C wm text {pos}", False, j["status"])
    cleanup(jid)

# center
opts["watermark"]["position"] = "center"
r = create_job(opts, [f"{MEDIA}/gray.mp4"], f"{MEDIA}/radio8s.mp3")
jid = r.json()["job_id"]
j = wait_job(jid)
if j["status"] == "done":
    p = f"{OUT}/c_center.mp4"
    download(jid, "x_16x9", p)
    qc, center = quadrant_counts(frame(p, 2.0), bright)
    check(f"C wm text center: giữa nhiều px ({center}), góc ít (max góc={max(qc.values())})",
          center > 100 and center > max(qc.values()) * 2, f"{qc} center={center}")
else:
    check("C wm text center", False, j["status"])
cleanup(jid)

print()
print("=" * 62)
print("D. OPACITY + MARGIN watermark text")
print("=" * 62)
for op in (100, 20):
    opts = {"volume": 100, "fade_out": 0, "fast_mode": False, "fit_mode": "cover",
            "xfade_duration": 0, "presets": [{"id": "x_16x9"}],
            "watermark": {"enabled": True, "kind": "text", "channel_name": "OPA",
                          "size_px": 60, "color": "#FFFFFF", "border_w": 0,
                          "opacity_pct": op, "margin_px": 16, "position": "top_left"}}
    r = create_job(opts, [f"{MEDIA}/gray.mp4"], f"{MEDIA}/radio8s.mp3")
    jid = r.json()["job_id"]
    j = wait_job(jid)
    if j["status"] == "done":
        p = f"{OUT}/d_op{op}.mp4"
        download(jid, "x_16x9", p)
        im = frame(p, 2.0).crop((0, 0, 400, 200))
        mx = max(sum(px) for px in im.getdata())
        check(f"D opacity {op}%: max brightness={mx} ({'sáng' if op == 100 else 'mờ'})",
              (op == 100 and mx > 700) or (op == 20 and mx < 400))
    else:
        check(f"D opacity {op}", False, j["status"])
    cleanup(jid)

print()
print("=" * 62)
print("E. WATERMARK LOGO — vị trí tĩnh TR + scale + moving center check")
print("=" * 62)
opts = {"volume": 100, "fade_out": 0, "fast_mode": False, "fit_mode": "cover",
        "xfade_duration": 0, "presets": [{"id": "x_16x9"}],
        "watermark": {"enabled": True, "kind": "logo", "opacity_pct": 100,
                      "logo_scale_pct": 20, "position": "top_right",
                      "margin_px": 16}}
r = create_job(opts, [f"{MEDIA}/gray.mp4"], f"{MEDIA}/radio8s.mp3", logo=f"{MEDIA}/logo.png")
jid = r.json()["job_id"]
j = wait_job(jid)
if j["status"] == "done":
    p = f"{OUT}/e_logo_tr.mp4"
    download(jid, "x_16x9", p)
    qc, _ = quadrant_counts(frame(p, 2.0), redish)
    check(f"E logo static top_right: quadrant TR nhiều đỏ ({qc['TR']}px)",
          qc["TR"] > 100 and max(qc["TL"], qc["BL"], qc["BR"]) < qc["TR"] * 0.2, str(qc))
else:
    check("E logo static", False, j["status"])
cleanup(jid)

# scale 50% vs 10% — số pixel đỏ khác biệt lớn
sizes = {}
for sc in (50, 10):
    opts["watermark"].update({"logo_scale_pct": sc, "position": "center"})
    r = create_job(opts, [f"{MEDIA}/gray.mp4"], f"{MEDIA}/radio8s.mp3", logo=f"{MEDIA}/logo.png")
    jid = r.json()["job_id"]
    j = wait_job(jid)
    if j["status"] == "done":
        p = f"{OUT}/e_scale{sc}.mp4"
        download(jid, "x_16x9", p)
        sizes[sc] = count(frame(p, 2.0), redish)
    else:
        check(f"E logo scale {sc}", False, j["status"])
    cleanup(jid)
if 50 in sizes and 10 in sizes:
    check(f"E logo scale: 50%={sizes[50]}px vs 10%={sizes[10]}px (tỉ lệ ~25x)",
          sizes[50] > sizes[10] * 8, f"{sizes}")

print()
print("=" * 62)
print("F. CỠ CHỮ SCALE THEO PRESET (cùng size_px=72, 2 preset khác nhau)")
print("=" * 62)
opts = {"volume": 100, "fade_out": 0, "fast_mode": False, "fit_mode": "cover",
        "xfade_duration": 0,
        "presets": [{"id": "tiktok_9x16"}, {"id": "x_16x9"}],
        "text": {"enabled": True, "content": "SCALE", "size_px": 72,
                 "color": "#00FF00", "border_w": 0, "position": "middle"}}
r = create_job(opts, [f"{MEDIA}/gray.mp4"], f"{MEDIA}/radio8s.mp3")
jid = r.json()["job_id"]
j = wait_job(jid)
if j["status"] == "done":
    p1, p2 = f"{OUT}/f_tiktok.mp4", f"{OUT}/f_x.mp4"
    ok1 = download(jid, "tiktok_9x16", p1)
    ok2 = download(jid, "x_16x9", p2)
    if ok1 and ok2:
        n_tik = count(frame(p1, 2.0), greenish)
        n_x = count(frame(p2, 2.0), greenish)
        # tiktok factor 1.0 → fontsize 72; x_16x9 factor 0.667 → 48. Diện tích ~ (72/48)^2 = 2.25x
        check(f"F scale theo preset: tiktok={n_tik}px vs x={n_x}px (kỳ vọng ~2.2x)",
              n_tik > n_x * 1.5 and n_x > 100, f"{n_tik} vs {n_x}")
    else:
        check("F scale theo preset", False, "download fail")
else:
    check("F scale theo preset", False, j["status"])
cleanup(jid)

print()
print("=" * 62)
print("G. TỔNG HỢP: xfade + blur + text(middle) + phụ đề + logo moving, 2 preset")
print("=" * 62)
opts = {"volume": 100, "fade_out": 0, "fast_mode": False, "fit_mode": "blur",
        "xfade_duration": 0.5, "xfade_transition": "fade",
        "presets": [{"id": "tiktok_9x16"}, {"id": "x_16x9"}],
        "text": {"enabled": True, "content": "Tổng hợp: 100% xịn!", "size_px": 56,
                 "color": "#FFE082", "border_w": 3, "border_color": "#000000",
                 "position": "middle", "start_sec": 1},
        "subtitle": {"enabled": True, "font_size": 32, "color": "#FFFF00"},
        "watermark": {"enabled": True, "kind": "logo", "opacity_pct": 90,
                      "logo_scale_pct": 15, "moving": True, "move_every_sec": 2,
                      "margin_px": 24, "position": "bottom_right"}}
r = create_job(opts, [f"{MEDIA}/clip1.mp4", f"{MEDIA}/clip2.mp4"],
               f"{MEDIA}/radio8s.mp3", subtitle=f"{MEDIA}/subs.srt",
               logo=f"{MEDIA}/logo.png")
jid = r.json()["job_id"]
j = wait_job(jid)
if j["status"] == "done":
    for preset, path in [("tiktok_9x16", f"{OUT}/g_tiktok.mp4"), ("x_16x9", f"{OUT}/g_x.mp4")]:
        ok = download(jid, preset, path)
        if not ok:
            check(f"G tổng hợp {preset}", False, "download fail")
            continue
        probe = subprocess.run(["ffprobe", "-v", "error", "-select_streams", "v:0",
                                "-show_entries", "stream=width,height",
                                "-show_entries", "format=duration", "-of", "csv", path],
                               capture_output=True, text=True).stdout.strip()
        dims = [l for l in probe.splitlines() if "stream" in l][0].split(",")
        dur = [l for l in probe.splitlines() if "format" in l][0].split(",")[1]
        expect = "1080,1920" if preset == "tiktok_9x16" else "1280,720"
        im = frame(path, 4.2)  # sau xfade, clip 2, phụ đề cue 2 đang hiện, logo góc 3
        w, h = im.size
        n_text = count(im.crop((0, int(h * 0.3), w, int(h * 0.7))), warm)
        n_sub = count(im.crop((int(w * 0.15), int(h * 0.75), int(w * 0.85), int(h * 0.98))), yellowish)
        # moving (thuật toán C4): t=4.2s logo ở góc TRÊN-PHẢI (đo empirically,
        # bản 0.4 cũ kỳ vọng góc dưới-phải theo chu kỳ mod khác).
        n_logo = count(im.crop((int(w * 0.55), 0, w, int(h * 0.35))), redish)
        check(f"G tổng hợp {preset}: dims {dims[1]},{dims[2]} == {expect}, dur≈{dur}",
              f"{dims[1]},{dims[2]}" == expect and 7.9 < float(dur) < 8.3, probe)
        check(f"G tổng hợp {preset}: text {n_text}px + phụ đề {n_sub}px + logo góc 3 {n_logo}px",
              n_text > 150 and n_sub > 80 and n_logo > 50,
              f"text={n_text}, sub={n_sub}, logo={n_logo}")
else:
    check("G tổng hợp", False, j["status"])
cleanup(jid)

print()
print("=" * 62)
print("H. EDGE CASES ký tự đặc biệt / dài / emoji")
print("=" * 62)
special = r"100% \ ' : [%{n}],; [đậm] #tag 🎙️" + "x" * 150
opts = {"volume": 100, "fade_out": 0, "fast_mode": False, "fit_mode": "pad",
        "xfade_duration": 0, "presets": [{"id": "ig_feed_1x1"}],
        "text": {"enabled": True, "content": special, "size_px": 40,
                 "color": "#FFFFFF", "border_w": 2, "position": "middle"}}
r = create_job(opts, [f"{MEDIA}/gray.mp4"], f"{MEDIA}/radio8s.mp3")
jid = r.json()["job_id"]
j = wait_job(jid)
check("H ký tự đặc biệt + 150 ký tự + emoji + %{n}: render thành công", j["status"] == "done",
      str(j.get("children", ""))[:200])
if j["status"] == "done":
    p = f"{OUT}/h_special.mp4"
    download(jid, "ig_feed_1x1", p)
    probe = subprocess.run(["ffprobe", "-v", "error", "-show_entries", "format=duration",
                            "-of", "csv=p=0", p], capture_output=True, text=True).stdout.strip()
    check("H output đọc được, duration đúng", 7.9 < float(probe) < 8.3, probe)
cleanup(jid)

print()
print("=" * 62)
print("I. LỖI RÕ RÀNG (validate)")
print("=" * 62)
base_err = {"volume": 100, "fade_out": 0, "fast_mode": False, "fit_mode": "cover",
            "xfade_duration": 0, "presets": [{"id": "x_16x9"}]}
# phụ đề bật mà không file
o = dict(base_err, subtitle={"enabled": True})
r = create_job(o, [f"{MEDIA}/gray.mp4"], f"{MEDIA}/radio8s.mp3")
check("I phụ đề không file → 400 rõ ràng", r.status_code == 400 and "srt" in r.text.lower(), r.text[:120])
# logo không file
o = dict(base_err, watermark={"enabled": True, "kind": "logo"})
r = create_job(o, [f"{MEDIA}/gray.mp4"], f"{MEDIA}/radio8s.mp3")
check("I logo không file → 400 rõ ràng", r.status_code == 400 and "logo" in r.text.lower(), r.text[:120])
# font upload không khớp
o = dict(base_err, text={"enabled": True, "content": "X", "font": {"kind": "upload", "id": "nope.ttf"}})
r = create_job(o, [f"{MEDIA}/gray.mp4"], f"{MEDIA}/radio8s.mp3")
check("I font upload thiếu file → 400 rõ ràng", r.status_code == 400 and "font" in r.text.lower(), r.text[:120])
# màu sai (không hex, không tên ffmpeg)
o = dict(base_err, text={"enabled": True, "content": "X", "color": "mau-sai-123"})
r = create_job(o, [f"{MEDIA}/gray.mp4"], f"{MEDIA}/radio8s.mp3")
jid = r.json().get("job_id", "")
j = wait_job(jid) if jid else {"status": "?"}
# backend không validate màu — ffmpeg sẽ lỗi preset đó; job phải error, server không crash
check("I màu sai → job lỗi có kiểm soát (server không crash)",
      j["status"] == "error" or (j["status"] == "done" and any(c.get("status") == "error" for c in j.get("children", []))),
      f"status={j['status']}")
cleanup(jid)
# server còn sống?
r = requests.get(f"{BASE}/api/presets", timeout=5)
check("I server còn sống sau mọi lỗi", r.status_code == 200)

print()
print("=" * 62)
print("J. CANCEL job có overlay giữa chừng")
print("=" * 62)
opts = {"volume": 100, "fade_out": 0, "fast_mode": False, "fit_mode": "cover",
        "xfade_duration": 0.5, "presets": [{"id": "tiktok_9x16"}, {"id": "fb_feed_4x5"},
                                            {"id": "fb_yt_16x9"}, {"id": "ig_feed_1x1"}],
        "text": {"enabled": True, "content": "SẼ BỊ HUỶ", "size_px": 60, "position": "middle"}}
r = create_job(opts, [f"{MEDIA}/clip1.mp4", f"{MEDIA}/clip2.mp4"], f"{MEDIA}/radio60s.mp3")
jid = r.json()["job_id"]
time.sleep(3)
requests.post(f"{BASE}/api/jobs/{jid}/cancel", timeout=10)
j = wait_job(jid, timeout=60)
check("J cancel job overlay → cancelled", j["status"] == "cancelled", j["status"])
time.sleep(3)
zz = subprocess.run(["pgrep", "-f", "ffmpeg"], capture_output=True, text=True).stdout.strip()
check("J không ffmpeg zombie sau cancel", zz == "", f"ffmpeg còn: {zz}")
cleanup(jid)

print()
print("=" * 62)
print("K. ZIP ĐA PRESET + overlay")
print("=" * 62)
opts = {"volume": 100, "fade_out": 0, "fast_mode": False, "fit_mode": "cover",
        "xfade_duration": 0, "presets": [{"id": "tiktok_9x16"}, {"id": "x_16x9"},
                                          {"id": "ig_feed_1x1"}],
        "watermark": {"enabled": True, "kind": "text", "channel_name": "@zip.test",
                      "opacity_pct": 80, "position": "bottom_right"}}
r = create_job(opts, [f"{MEDIA}/gray.mp4"], f"{MEDIA}/radio8s.mp3")
jid = r.json()["job_id"]
j = wait_job(jid)
if j["status"] == "done":
    rz = requests.get(f"{BASE}/api/jobs/{jid}/download", timeout=120)
    import zipfile
    zf = zipfile.ZipFile(io.BytesIO(rz.content))
    names = zf.namelist()
    mp4s = [n for n in names if n.endswith(".mp4")]
    # Từ B2: entry zip đặt thẳng tên file output (tên đã chứa preset khi nhiều
    # preset), không còn thư mục preset/ như zip 0.4.
    check(f"K zip có 3 mp4, tên chứa preset: {mp4s}", len(mp4s) == 3 and
          all(any(p in n for n in mp4s) for p in ("tiktok_9x16", "x_16x9", "ig_feed_1x1"))
          and not any("/" in n for n in mp4s))
    # mỗi file zip mở được bằng ffprobe (nguyên vẹn)
    all_ok = True
    for n in mp4s:
        tmp = f"{OUT}/k_{n.replace('/', '_')}"
        open(tmp, "wb").write(zf.read(n))
        pr = subprocess.run(["ffprobe", "-v", "error", tmp], capture_output=True)
        all_ok = all_ok and pr.returncode == 0
    check("K cả 3 file trong zip đọc được bằng ffprobe", all_ok)
else:
    check("K zip đa preset", False, j["status"])
cleanup(jid)

# ---------------------------------------------------------------- tổng kết
print()
print("=" * 62)
fails = [n for n, ok, _ in RESULTS if not ok]
print(f"KẾT QUẢ: {len(RESULTS) - len(fails)}/{len(RESULTS)} PASS")
if fails:
    print("Các case FAIL:")
    for n in fails:
        print(f"  - {n}")
sys.exit(1 if fails else 0)
