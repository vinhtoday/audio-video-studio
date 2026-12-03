#!/usr/bin/env python3
"""Thư viện dùng chung cho các script E2E của Radio Video Studio.

Chứa: sinh media test, POST job multipart, chờ job, tải output, trích frame,
đếm pixel theo điều kiện màu. Mọi script E2E import từ đây.
"""
import json
import os
import subprocess
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid

BASE = os.environ.get("RVM_BASE", "http://127.0.0.1:3000")
MEDIA = os.environ.get("RVM_E2E_MEDIA", os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "e2e_media"))
# Font mẫu cho font.ttf: ứng viên theo hệ điều hành (Debian/Ubuntu, Arch,
# macOS) — dùng cái đầu tiên tồn tại; không có cái nào → bỏ qua với cảnh báo
# (font.ttf chỉ cần cho bộ C2, không cần cho bộ E2E chạy trong CI).
FONT_CANDIDATES = [
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
    "/System/Library/Fonts/Supplemental/Arial.ttf",
    "/System/Library/Fonts/Helvetica.ttc",
]


def font_src():
    """Đường dẫn font mẫu đầu tiên tồn tại (None nếu máy không có)."""
    for p in FONT_CANDIDATES:
        if os.path.exists(p):
            return p
    return None


# ---------------------------------------------------------------- media
def ensure_media():
    """Sinh bộ media test nếu chưa có (sandbox /tmp hay bị xoá)."""
    os.makedirs(MEDIA, exist_ok=True)
    m = MEDIA

    def ff(cmd):
        subprocess.run(cmd, shell=True, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    if not os.path.exists(f"{m}/v1.mp4"):
        ff(f"ffmpeg -y -f lavfi -i testsrc2=size=640x360:rate=24:duration=3 "
           f"-f lavfi -i sine=frequency=300:duration=3 -shortest "
           f"-c:v libx264 -preset ultrafast -c:a aac {m}/v1.mp4")
    if not os.path.exists(f"{m}/v2.mp4"):
        ff(f"ffmpeg -y -f lavfi -i smptebars=size=640x360:rate=24:duration=4 "
           f"-c:v libx264 -preset ultrafast {m}/v2.mp4")
    if not os.path.exists(f"{m}/v3.mp4"):
        ff(f"ffmpeg -y -f lavfi -i mandelbrot=size=640x360:rate=24 -t 3 "
           f"-c:v libx264 -preset ultrafast {m}/v3.mp4")
    if not os.path.exists(f"{m}/a1.wav"):
        ff(f"ffmpeg -y -f lavfi -i sine=frequency=440:duration=8 {m}/a1.wav")
    if not os.path.exists(f"{m}/a2.wav"):
        ff(f"ffmpeg -y -f lavfi -i sine=frequency=660:duration=6 {m}/a2.wav")
    if not os.path.exists(f"{m}/a30s.wav"):
        # Nhạc "giả" có nhịp (amodulate) để visualizer có tín hiệu đổi theo thời gian.
        ff(f"ffmpeg -y -f lavfi -i \"sine=frequency=220:duration=30,"
           f"tremolo=f=4:d=0.9,volume=0.9\" {m}/a30s.wav")
    if not os.path.exists(f"{m}/a6.wav"):
        # Audio 6s (C3/C4 dùng làm audio ngắn).
        ff(f"ffmpeg -y -f lavfi -i sine=frequency=440:duration=6 {m}/a6.wav")
    if not os.path.exists(f"{m}/bg.mp4"):
        # Video nền nhỏ 640x360 30fps 3s (C2 dùng làm video nguồn thứ 2).
        ff(f"ffmpeg -y -f lavfi -i color=c=0x223355:s=640x360:r=30 -t 3 "
           f"-c:v libx264 -preset ultrafast -pix_fmt yuv420p {m}/bg.mp4")
    # logo.png + cover.jpg cần Pillow; font.ttf cần một font hệ thống — chỉ bộ
    # C2/C4-UI dùng. Máy không có (vd runner CI chỉ cần bộ C3/C4/C5) → bỏ qua
    # với cảnh báo thay vì crash.
    try:
        from PIL import Image, ImageDraw
    except ImportError:
        Image = ImageDraw = None
        print("⚠ thiếu Pillow — bỏ qua tạo logo.png/cover.jpg (chỉ cần cho bộ C2/C4-UI)")
    if Image is not None and not os.path.exists(f"{m}/logo.png"):
        im = Image.new("RGBA", (240, 96), (0, 0, 0, 0))
        d = ImageDraw.Draw(im)
        d.rounded_rectangle((4, 4, 236, 92), radius=22, fill=(255, 0, 128, 235))
        d.rectangle((40, 48, 200, 56), fill=(255, 255, 255, 255))
        im.save(f"{m}/logo.png")
    if Image is not None and not os.path.exists(f"{m}/cover.jpg"):
        im = Image.new("RGB", (1280, 720), (18, 24, 60))
        d = ImageDraw.Draw(im)
        for i in range(0, 1280, 4):
            d.rectangle((i, 0, i + 4, 720), fill=(10 + i // 8, 20, 90 + i // 5))
        d.ellipse((420, 160, 860, 560), fill=(250, 210, 40))
        d.rectangle((560, 260, 720, 460), fill=(200, 30, 60))
        im.save(f"{m}/cover.jpg", quality=92)
    src_font = font_src()
    if src_font is None:
        print("⚠ không tìm thấy font hệ thống trong FONT_CANDIDATES — bỏ qua tạo font.ttf")
    elif not os.path.exists(f"{m}/font.ttf"):
        with open(src_font, "rb") as f, open(f"{m}/font.ttf", "wb") as g:
            g.write(f.read())
    return m


# ---------------------------------------------------------------- HTTP
def read(p):
    with open(p, "rb") as f:
        return f.read()


def post_job(fields, timeout=600, base=None):
    """fields: list (name, filename|None, bytes). Trả JSON response."""
    boundary = "----e2e" + uuid.uuid4().hex
    body = b""
    for name, fname, content in fields:
        body += f"--{boundary}\r\n".encode()
        if fname:
            body += f'Content-Disposition: form-data; name="{name}"; filename="{fname}"\r\n'.encode()
            body += b"Content-Type: application/octet-stream\r\n\r\n"
        else:
            body += f'Content-Disposition: form-data; name="{name}"\r\n\r\n'.encode()
        body += content + b"\r\n"
    body += f"--{boundary}--\r\n".encode()
    req = urllib.request.Request((base or BASE) + "/api/jobs", data=body, method="POST")
    req.add_header("Content-Type", f"multipart/form-data; boundary={boundary}")
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            return json.loads(r.read()), r.status
    except urllib.error.HTTPError as e:
        try:
            return json.loads(e.read()), e.code
        except Exception:
            return {"error": "HTTP error không đọc được body"}, e.code


def get(path, timeout=30, headers=None):
    req = urllib.request.Request(BASE + path, headers=headers or {})
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            data = r.read()
            return r.status, dict(r.headers), data
    except urllib.error.HTTPError as e:
        return e.code, dict(e.headers), e.read()


def get_json(path, timeout=30):
    st, _, data = get(path, timeout)
    try:
        return st, json.loads(data)
    except Exception:
        return st, {"raw": data[:300].decode("utf-8", "replace")}


def wait_job(jid, timeout=600):
    deadline = time.time() + timeout
    status = {}
    while time.time() < deadline:
        _, status = get_json(f"/api/jobs/{jid}", 15)
        if status.get("status") in ("done", "error", "cancelled"):
            return status
        time.sleep(1.5)
    return status


def download(jid, preset, out_path):
    q = urllib.parse.quote(preset, safe="")
    subprocess.run(["curl", "-s", "-m", "300", "-o", out_path, f"{BASE}/api/jobs/{jid}/download/{q}"], check=True)
    return out_path


# ---------------------------------------------------------------- kiểm chứng
def ffprobe(path, entries="stream=codec_type,width,height,r_frame_rate,duration,nb_frames:format=duration,size"):
    r = subprocess.run(
        ["ffprobe", "-v", "error", "-show_entries", entries, "-of", "json", path],
        capture_output=True, text=True)
    return json.loads(r.stdout or "{}")


def frame_at(path, t, out_png, w=None):
    """Trích frame tại giây t (scale về w nếu cần) → PNG."""
    vf = f"-vf scale={w}:-2 " if w else ""
    subprocess.run(f"ffmpeg -y -v error -ss {t} -i {path} {vf}-frames:v 1 {out_png}", shell=True, check=True)
    return out_png


def count_pixels(png, pred, region=None, step=1):
    """Đếm pixel thoả pred(r,g,b) trong region (x0,y0,x1,y1) hoặc toàn ảnh."""
    from PIL import Image
    im = Image.open(png).convert("RGB")
    px = im.load()
    w, h = im.size
    x0, y0, x1, y1 = region or (0, 0, w, h)
    n = 0
    for x in range(x0, min(x1, w), step):
        for y in range(y0, min(y1, h), step):
            if pred(*px[x, y]):
                n += 1
    return n, (w, h)


def near(r, g, b, target, tol=50):
    return abs(r - target[0]) < tol and abs(g - target[1]) < tol and abs(b - target[2]) < tol


def run_and_download(name, fields, preset, timeout=600, out_dir=None):
    """Tiện ích: POST → chờ → tải output của `preset`. Trả (status, path|None)."""
    resp, code = post_job(fields)
    if code != 200:
        return {"status": "rejected", "http": code, **resp}, None
    st = wait_job(resp["job_id"], timeout)
    if st.get("status") not in ("done",):
        return st, None
    child = next((c for c in st.get("children", []) if c["preset_id"] == preset), None)
    if not child or child.get("status") != "done":
        return st, None
    out = os.path.join(out_dir or MEDIA, f"{name}.mp4")
    download(resp["job_id"], preset, out)
    return st, out


class Report:
    """Gom kết quả PASS/FAIL in ra cuối script."""

    def __init__(self, title):
        self.title = title
        self.rows = []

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
