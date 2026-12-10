#!/usr/bin/env python3
"""E2E CỰC SÂU đợt 2 — đánh vào đúng những chỗ vừa fix + kịch bản tệ nhất.

A. STREAM ĐỦ BYTE (bug B1 — bug thật đã fix):
   A1 render 1 output thật, đo md5 file trên đĩa (output của job).
   A2 stream KHÔNG Range → 200, số byte PHẢI == file size, md5 PHẢI khớp.
   A3 stream với Range 0- → 206 + tổng đủ byte khi ghép các chunk.
   A4 Range giữa file (offset lệch) → byte khớp đoạn đó của file gốc.
   A5 Safari-style Range bytes=0-1 → 206 đủ 2 byte.
   A6 curl stream xuống file → ffprobe được, duration đúng.

B. FILE LỚN: render preset original (không re-encode scale) audio dài →
   file output > 8MB → lặp lại A2 (đây là case bug cũ cắt cụt).

C. SEEK TRONG PLAYER: Range tuỳ ý (cuối file, 1KB cuối) → khớp.

D. LIBRARY CRUD với nhiều file + path traversal attempt (hack thử).

E. ĐA AUDIO 3 file + thứ tự (durations khác nhau để kiểm tra concat đúng thứ tự).

F. UPLOAD GIỚI HẠN: 17 audio → phải bị chặn với thông điệp rõ.

Chạy: python3 scripts/e2e_deep_round2.py
"""
import os
import tempfile
import hashlib, json, subprocess, sys, time, requests

BASE = os.environ.get("RVM_E2E_BASE", "http://127.0.0.1:3000")
M = os.environ.get("RVM_E2E_MEDIA_LEGACY", os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "e2e_media", "legacy"))

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import e2e_lib as _lib  # noqa: E402

_lib.ensure_legacy_media()  # bộ media legacy (clip1.mp4, radio8s.mp3…)
if not _lib.ensure_server(BASE):
    raise SystemExit("server không chạy được — xem e2e_run/server-<cổng>/server.log")

fails = []

def check(name, ok, detail=""):
    print(f"{'✓' if ok else '✗'} {name} {detail}")
    if not ok:
        fails.append(name)

def md5(b):
    return hashlib.md5(b).hexdigest()

def base_opts(presets):
    return {
        "volume": 100, "fade_out": 0, "fast_mode": False, "fit_mode": "cover",
        "xfade_duration": 0, "xfade_transition": "fade",
        "presets": [{"id": p} for p in presets],
        "text": {"enabled": False, "content": "", "font": {"kind": "default"}, "size_px": 42,
                 "color": "#FFFFFF", "border_w": 3, "border_color": "#000000",
                 "position": "bottom", "start_sec": None, "end_sec": None},
        "subtitle": {"enabled": False, "font_size": 28, "color": "#FFFFFF", "font": {"kind": "default"}},
        "watermark": {"enabled": False, "kind": "text", "channel_name": "", "font": {"kind": "default"},
                      "size_px": 36, "color": "#FFFFFF", "border_w": 2, "border_color": "#000000",
                      "shadow": False, "opacity_pct": 70, "margin_px": 24, "position": "bottom_right",
                      "logo_scale_pct": 18, "moving": False, "move_every_sec": 5},
    }

def submit(videos, audios, opts, extra=None):
    files = [("videos", (v.split("/")[-1], open(v, "rb"))) for v in videos]
    files += [("audio", (a.split("/")[-1], open(a, "rb"))) for a in audios]
    if extra:
        files += extra
    r = requests.post(f"{BASE}/api/jobs", files=files,
                      data={"options": json.dumps(opts)}, timeout=120)
    r.raise_for_status()
    return r.json()["job_id"]

def wait_done(job, timeout=300):
    t0 = time.time()
    while time.time() - t0 < timeout:
        d = requests.get(f"{BASE}/api/jobs/{job}", timeout=10).json()
        if d["status"] in ("done", "error", "cancelled"):
            return d
        time.sleep(0.6)
    raise TimeoutError(job)

def stream(job, preset, headers=None):
    return requests.get(f"{BASE}/api/jobs/{job}/stream/{preset}",
                        headers=headers or {}, timeout=120, stream=False)

def disk_bytes(job, preset):
    """Đọc output trên đĩa bằng API download (đường chuẩn)."""
    r = requests.get(f"{BASE}/api/jobs/{job}/download/{preset}", timeout=120)
    return r.content

print("=" * 66)
print("A+B. STREAM ĐỦ BYTE — render thật, so md5 từng byte")
print("=" * 66)

# ---- A: render nhỏ trước (nhanh) — preset original giữ nguyên chất lượng
opts = base_opts(["original"])
job_a = submit([f"{M}/clip1.mp4"], [f"{M}/radio8s.mp3"], opts)
da = wait_done(job_a)
check("A0 render original done", da["status"] == "done", da.get("error") or "")

src = disk_bytes(job_a, "original")
src_md5, src_len = md5(src), len(src)
print(f"   output đĩa: {src_len} bytes md5={src_md5[:10]}")

r = stream(job_a, "original")
check("A1 stream không-Range: 200", r.status_code == 200)
check("A2 stream đủ 100% byte", len(r.content) == src_len,
      f"{len(r.content)}/{src_len}")
check("A3 md5 khớp từng byte", md5(r.content) == src_md5)
check("A4 content-length header đúng",
      int(r.headers.get("Content-Length", -1)) == src_len)
check("A5 accept-ranges: bytes", r.headers.get("Accept-Ranges") == "bytes")

# Safari mở video luôn xin 2 byte đầu
r = stream(job_a, "original", {"Range": "bytes=0-1"})
check("A6 Safari 2-byte: 206 + đúng 2 byte",
      r.status_code == 206 and len(r.content) == 2
      and r.content == src[:2])
check("A7 content-range đúng format",
      r.headers.get("Content-Range") == f"bytes 0-1/{src_len}")

# Range giữa file
r = stream(job_a, "original", {"Range": f"bytes=1000-{src_len + 500}"})
check("A8 range vượt cuối bị kẹp", r.status_code == 206
      and len(r.content) == src_len - 1000
      and r.content == src[1000:], f"len={len(r.content)}")

# Range suffix
r = stream(job_a, "original", {"Range": f"bytes=-{min(500, src_len)}"})
check("A9 suffix range = N byte cuối", r.status_code == 206
      and r.content == src[-500:], f"len={len(r.content)}")

# Ghép nhiều chunk như player thật khi seek
chunks = b""
pos = 0
while pos < src_len:
    r = stream(job_a, "original", {"Range": f"bytes={pos}-{min(pos + 77777, src_len - 1)}"})
    assert r.status_code == 206, r.status_code
    chunks += r.content
    pos += len(r.content)
check("A10 ghép chunk 77KB lặp: đủ & khớp md5", md5(chunks) == src_md5,
      f"{len(chunks)} bytes")

print()
print("=" * 66)
print("B. FILE LỚN >8MB (case bug cũ cắt cụt)")
print("=" * 66)
# audio 60s + 2 clip lặp + preset tiktok (re-encode) → output to
opts = base_opts(["tiktok_9x16"])
job_b = submit([f"{M}/clip1.mp4", f"{M}/clip3.mp4"], [f"{M}/radio60s.mp3"], opts)
db = wait_done(job_b, timeout=420)
check("B0 render tiktok 60s done", db["status"] == "done", db.get("error") or "")

srcb = disk_bytes(job_b, "tiktok_9x16")
lenb = len(srcb)
print(f"   output đĩa: {lenb} bytes ({lenb/1048576:.1f} MB)")
big_ok = lenb > 8 * 1024 * 1024
check("B1 output thật sự >8MB", big_ok, f"{lenb/1048576:.1f} MB")

rb = stream(job_b, "tiktok_9x16")
check("B2 stream không-Range đủ byte (bug cũ!)",
      len(rb.content) == lenb, f"{len(rb.content)}/{lenb}")
check("B3 md5 file lớn khớp", md5(rb.content) == md5(srcb))

# stream=True đọc luồng — đo RAM không quan trọng ở client, chỉ cần đủ byte
rs = requests.get(f"{BASE}/api/jobs/{job_b}/stream/tiktok_9x16",
                  timeout=180, stream=True)
total_streamed = 0
for chunk in rs.iter_content(1024 * 256):
    total_streamed += len(chunk)
check("B4 stream=True (generator) đủ byte", total_streamed == lenb,
      f"{total_streamed}/{lenb}")

with open(os.path.join(tempfile.gettempdir(), "big_stream.mp4"), "wb") as f:
    f.write(rb.content)
probe = subprocess.run(["ffprobe", "-v", "error", "-show_entries", "format=duration",
                        "-of", "csv=p=0", os.path.join(tempfile.gettempdir(), "big_stream.mp4")],
                       capture_output=True, text=True)
dur = probe.stdout.strip()
check("B5 stream xuống ffprobe được, ~60s", dur and 55 <= float(dur) <= 65, f"{dur}s")

print()
print("=" * 66)
print("C. SEEK: Range cuối file")
print("=" * 66)
r = stream(job_b, "tiktok_9x16", {"Range": f"bytes={lenb - 2048}-"})
check("C1 seek cuối file 206 đủ 2048 byte",
      r.status_code == 206 and len(r.content) == 2048
      and r.content == srcb[-2048:])
r = stream(job_b, "tiktok_9x16", {"Range": f"bytes={lenb // 2}-{lenb // 2 + 4095}"})
check("C2 seek giữa file khớp byte", r.status_code == 206
      and r.content == srcb[lenb // 2: lenb // 2 + 4096])

print()
print("=" * 66)
print("D. LIBRARY + bảo mật path traversal")
print("=" * 66)
lib = requests.get(f"{BASE}/api/library", timeout=15).json()
items_b = [i for i in lib["items"] if i["job_id"] == job_b]
check("D1 library có output job lớn", len(items_b) == 1)
it = items_b[0]
rs = requests.get(f"{BASE}{it['url_stream']}", timeout=180)
check("D2 library stream đủ byte", len(rs.content) == lenb)

# path traversal: cố mở file ngoài kho
evil = requests.get(f"{BASE}/api/library/{job_b}/tiktok_9x16/stream?file=..%2F..%2F..%2Fetc%2Fpasswd")
check("D3 path traversal bị chặn", evil.status_code in (400, 404),
      f"status={evil.status_code}")
evil2 = requests.get(f"{BASE}/api/library/../../etc/passwd")
check("D4 traversal ở path segment bị chặn", evil2.status_code in (400, 404),
      f"status={evil2.status_code}")

print()
print("=" * 66)
print("E. ĐA AUDIO — 3 file, thứ tự phải đúng")
print("=" * 66)
# 8s + 60s + 8s = 76s; nếu sai thứ tự duration vẫn 76 nhưng clip lặp khác —
# kiểm bằng tổng duration + việc render thành công.
opts = base_opts(["x_16x9"])
job_e = submit([f"{M}/clip1.mp4"],
               [f"{M}/radio8s.mp3", f"{M}/radio60s.mp3", f"{M}/radio8s.mp3"], opts)
de = wait_done(job_e, timeout=420)
check("E0 render 3-audio done", de["status"] == "done", de.get("error") or "")
re_ = stream(job_e, "x_16x9")
with open(os.path.join(tempfile.gettempdir(), "three_a.mp4"), "wb") as f:
    f.write(re_.content)
dur3 = subprocess.run(["ffprobe", "-v", "error", "-show_entries", "format=duration",
                       "-of", "csv=p=0", os.path.join(tempfile.gettempdir(), "three_a.mp4")],
                      capture_output=True, text=True).stdout.strip()
check("E1 duration = 76s (8+60+8)", dur3 and 73 <= float(dur3) <= 79, f"{dur3}s")

print()
print("=" * 66)
print("F. GIỚI HẠN: 17 audio phải bị chặn")
print("=" * 66)
try:
    jf = submit([f"{M}/clip1.mp4"], [f"{M}/radio8s.mp3"] * 17, base_opts(["x_16x9"]))
    df = wait_done(jf, timeout=30)
    check("F1 17 audio bị chặn", False, f"status={df['status']} (không chặn!)")
except requests.HTTPError as e:
    body = e.response.json() if e.response.headers.get("content-type", "").startswith("application/json") else {}
    check("F1 17 audio bị chặn", "16" in str(body.get("error", "")), str(body.get("error", ""))[:80])
except TimeoutError:
    check("F1 17 audio bị chặn", False, "timeout — job vẫn chạy?")

print()
print("=" * 66)
print(f"KẾT QUẢ: {'PASS TẤT CẢ' if not fails else 'FAIL: ' + str(fails)}")
print("=" * 66)
sys.exit(0 if not fails else 1)
