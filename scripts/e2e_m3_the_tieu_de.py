#!/usr/bin/env python3
"""E2E M3 — thẻ tiêu đề từng phần khi chia (≥ 2 phần).

Chạy server RIÊNG (cổng 3216, data dir riêng) rồi kiểm bằng khung thật:

 A. Thẻ ảnh: ảnh DÙNG CHUNG xanh dương (phần 1) + ảnh RIÊNG đỏ (phần 2) /
    xanh lá (phần 3); seconds=3, fade=0.4, thẻ kết 3 giây:
    - khung ở giây 1 của từng phần có MÀU TRỘI đúng (đỏ/xanh lá/xanh dương);
    - khung ở giây seconds+1 (thẻ đã tắt) GIỐNG HỆT bản không bật thẻ (SSIM);
    - thẻ kết: cuối phần 1-2 có thẻ (màu trội), cuối phần 3 KHÔNG (khớp bản
      không thẻ);
    - 3 ảnh bìa .jpg riêng (khung giữa thẻ — đúng thiết kế thẻ), khác nhau;
    - caption .txt từng phần có {danh_sach_phan} đúng (mỗi dòng "Phần n/N —
      tiêu đề") và {tieu_de_phan} đúng tiêu đề phần;
    - tiếp tục sau khi huỷ → nội dung từng phần GIỐNG HỆT lần chạy thẳng
      (framemd5).
 B. Chỉ khác TIÊU ĐỀ (cùng nền xanh dương): 3 ảnh bìa vẫn khác nhau →
    chứng tỏ chữ thẻ từng phần khác nhau.
 C. auto_titles = first_cue: tiêu đề từng phần = câu phụ đề đầu của phần
    (SRT), cắt ≤ 60 ký tự — thấy trong caption + danh sách phần.
 D. Từ chối 400: ảnh > 10 MB, đuôi lạ, kind=image không có ảnh nào,
    seconds ngoài 1–10, tham chiếu ảnh không có file, tham chiếu sai dạng.
 E. /api/split-preview (kèm SRT) trả tiêu đề đề xuất từng phần.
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
RUN = f"{ROOT}/e2e_run/m3"
os.makedirs(RUN, exist_ok=True)
MEDIA = os.environ.get("RVM_E2E_MEDIA", os.path.join(ROOT, "e2e_media"))
PORT = int(os.environ.get("RVM_E2E_PORT", "3216"))
BASE = f"http://127.0.0.1:{PORT}"
DATA = f"{RUN}/data"
OUT = f"{RUN}/out"
BG = f"{RUN}/nen_4s.mp4"        # clip nền 4s
AUDIO_25 = f"{RUN}/radio_25s.wav"
SRT = f"{RUN}/phu_de.srt"
IMG_DIR = RUN
RED, GREEN, BLUE = f"{RUN}/do.png", f"{RUN}/xanh.png", f"{RUN}/xanhduong.png"
FONT = "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from e2e_lib import Report  # noqa: E402

rep = Report("M3: thẻ tiêu đề từng phần")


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


def opts(parts=True, cards=True, titles=None, auto="", end_card=True, per_part_images=False,
         shared_image=True, caption=True, thumb=True):
    """Options chuẩn: custom 640×360, giới hạn 10s (3 phần), thẻ 3 giây."""
    o = {
        "quality": "fast",
        "text": {"enabled": False, "size_px": 160},
        "fit_mode": "cover",
        "loop_crossfade_sec": 0.5,
        "presets": [{"id": "custom", "custom_width": 640, "custom_height": 360,
                     "max_duration_sec": 10}],
        "split": {"mode": "split" if parts else "cut", "continuous_background": True},
    }
    if cards:
        pt = {
            "enabled": True,
            "seconds": 3,
            "fade": 0.4,
            "position": "middle",
            "text_template": "{ten} — Phần {phan}/{tong_phan}",
            "bg": {"kind": "image" if (shared_image or per_part_images) else "color", "color": "#101418"},
            "end_card": {"enabled": end_card, "seconds": 3, "text": "Xem tiếp Phần {phan_sau}"},
            "auto_titles": auto,
        }
        if titles:
            pt["per_part"] = [
                {
                    "index": i + 1,
                    "title": t,
                    # Ảnh riêng phần 2/3 (field part_image_N) khi bật per_part_images.
                    **({"image_ref": f"part_image_{i + 1}"} if per_part_images and i + 1 >= 2 else {}),
                }
                for i, t in enumerate(titles)
            ]
        o["part_title"] = pt
    if caption:
        o["caption"] = {
            "enabled": True,
            "title": "{danh_sach_phan}",
            "description": "P{phan}: {tieu_de_phan} — tiếp theo P{phan_sau}",
            "hashtags": "#radio",
        }
    if thumb:
        o["thumbnail"] = {"enabled": True, "per_part": True}
    return o


def post_job(o, audio, images=None, srt=None):
    """images: dict field → path (part_title_image / part_image_N)."""
    files = [("videos", os.path.basename(BG), open(BG, "rb").read()),
             ("audio", os.path.basename(audio), open(audio, "rb").read())]
    for field, p in (images or {}).items():
        files.append((field, os.path.basename(p), open(p, "rb").read()))
    if srt:
        files.append(("subtitle", "phu_de.srt", open(srt, "rb").read()))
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


def job_zip(jid):
    """Tải zip output của job → dict tên file → bytes (kể cả ảnh bìa/caption)."""
    import zipfile
    st, data = req("GET", f"/api/jobs/{jid}/download", raw=True, timeout=300)
    if st != 200:
        return {}
    out = {}
    with zipfile.ZipFile(__import__("io").BytesIO(data)) as z:
        for n in z.namelist():
            out[n] = z.read(n)
    return out


def part_kids(jid):
    _, s = req("GET", f"/api/jobs/{jid}")
    return sorted([c for c in (s.get("children") or []) if c.get("part")],
                  key=lambda c: c["part"]["index"])


def mean_rgb(path, at):
    out = subprocess.run(
        ["ffmpeg", "-v", "error", "-ss", f"{at:.3f}", "-i", path, "-frames:v", "1",
         "-f", "rawvideo", "-pix_fmt", "rgb24", "-"], capture_output=True, check=True).stdout
    n = len(out) // 3
    return tuple(round(sum(out[i::3]) / n) for i in range(3))


def ssim(a, b):
    r = subprocess.run(["ffmpeg", "-i", a, "-i", b, "-lavfi", "ssim", "-f", "null", "-"],
                       capture_output=True, text=True)
    import re
    m = re.search(r"SSIM.*All:([0-9.]+)", r.stderr)
    return float(m.group(1)) if m else -1.0


def ssim_frame(path_a, at_a, path_b, at_b):
    fa, fb = f"{OUT}/c_a.png", f"{OUT}/c_b.png"
    subprocess.run(["ffmpeg", "-v", "error", "-ss", f"{at_a:.3f}", "-i", path_a,
                    "-frames:v", "1", "-y", fa], check=True)
    subprocess.run(["ffmpeg", "-v", "error", "-ss", f"{at_b:.3f}", "-i", path_b,
                    "-frames:v", "1", "-y", fb], check=True)
    return ssim(fa, fb)


def frame_png(path, at, out_png):
    subprocess.run(["ffmpeg", "-v", "error", "-ss", f"{at:.3f}", "-i", path,
                    "-frames:v", "1", "-y", out_png], check=True)
    return out_png


def mad_png(a, b):
    import numpy as np
    from PIL import Image
    x, y = np.asarray(Image.open(a).convert("RGB"), dtype=np.int16), np.asarray(Image.open(b).convert("RGB"), dtype=np.int16)
    if x.shape != y.shape:
        return 999.0
    return float(np.abs(x - y).mean())


def video_md5(path):
    r = subprocess.run(["ffmpeg", "-v", "error", "-i", path, "-map", "0:v",
                        "-f", "framemd5", "-"], capture_output=True, text=True, check=True)
    import hashlib
    return hashlib.md5("\n".join(
        l for l in r.stdout.splitlines() if not l.startswith("#")).encode()).hexdigest()


def make_media():
    if not os.path.exists(BG):
        subprocess.run(["ffmpeg", "-y", "-v", "error", "-f", "lavfi",
                        "-i", "color=c=0x182848:s=640x360:r=30:d=4",
                        "-vf", (f"drawtext=fontfile={FONT}:text='t=%{{pts}}':fontsize=132:"
                                "fontcolor=white:borderw=6:bordercolor=black:x=(w-text_w)/2:y=(h-text_h)/2"),
                        "-c:v", "libx264", "-preset", "veryfast", "-crf", "20",
                        "-pix_fmt", "yuv420p", BG], check=True)
    if not os.path.exists(AUDIO_25):
        subprocess.run(["ffmpeg", "-y", "-v", "error", "-f", "lavfi",
                        "-i", "sine=frequency=220:duration=25:sample_rate=8000",
                        "-ac", "1", "-c:a", "pcm_s16le", AUDIO_25], check=True)
    for path, color in ((RED, "0xD02020"), (GREEN, "0x20D040"), (BLUE, "0x2060D0")):
        if not os.path.exists(path):
            subprocess.run(["ffmpeg", "-y", "-v", "error", "-f", "lavfi",
                            "-i", f"color=c={color}:s=640x360:d=1", "-frames:v", "1", path],
                           check=True)
    if not os.path.exists(SRT):
        with open(SRT, "w", encoding="utf-8") as f:
            f.write("1\n00:00:01,000 --> 00:00:04,000\nXin chào quý vị thính giả\n\n"
                    "2\n00:00:09,500 --> 00:00:12,000\nBản tin buổi sáng ngày mùng một tháng Tết\n\n"
                    "3\n00:00:18,200 --> 00:00:21,000\nThời tiết hôm nay và mấy ngày tới\n")
    # Ảnh 11 MB (nhiễu PNG nénlossless) — để kiểm tra trần 10 MB.
    big = f"{RUN}/anh_lon.png"
    if not os.path.exists(big):
        subprocess.run(["ffmpeg", "-y", "-v", "error", "-f", "lavfi",
                        "-i", "nullsrc=s=3400x3400,geq=random(1)*255:128:128",
                        "-frames:v", "1", big], check=True)
    return big


def cancel_after_first_part(jid, timeout=150):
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


def main():
    big = make_media()
    proc = start_server()
    try:
        # ----------------------------------------------------------------
        print("\n[A] Thẻ ảnh: đỏ P2 / xanh lá P3 / xanh dương dùng chung P1")
        titles = ["Mở đầu chương trình", "Bản tin buổi sáng", "Thời tiết cuối tuần"]
        imgs = {"part_title_image": BLUE, "part_image_2": RED, "part_image_3": GREEN}
        st, a = post_job(opts(titles=titles, per_part_images=True), AUDIO_25, images=imgs, srt=SRT)
        rep.check(st in (200, 201) and a.get("job_id"), "tạo job thẻ ảnh 3 phần", str(a)[:120])
        sa = wait_job(a["job_id"])
        rep.check(sa.get("status") == "done", "job thẻ ảnh xong", str(sa.get("error"))[:200])
        kids = part_kids(a["job_id"])
        rep.check(len(kids) == 3, "đúng 3 phần", f"{len(kids)}")
        pfiles = []
        for i, c in enumerate(kids):
            p = f"{OUT}/a_phan{i + 1}.mp4"
            rep.check(download(c["key"], a["job_id"], p) == 200, f"tải phần {i + 1}")
            pfiles.append(p)
        part_len = kids[0]["part"]["end"] - kids[0]["part"]["start"]

        # Bản tham chiếu KHÔNG thẻ.
        st, a0 = post_job(opts(cards=False, caption=False, thumb=False), AUDIO_25)
        sa0 = wait_job(a0["job_id"])
        rep.check(sa0.get("status") == "done", "job không thẻ xong", str(sa0.get("error"))[:150])
        p0 = []
        for c in part_kids(a0["job_id"]):
            p = f"{OUT}/a0_phan{c['part']['index']}.mp4"
            download(c["key"], a0["job_id"], p)
            p0.append(p)

        # 1. Màu trội ở giây 1 của từng phần (thẻ phủ kín, đã fade vào xong).
        for i, (r, g, b), nhat in ((0, (32, 96, 208), "xanh dương"), (1, (208, 32, 32), "đỏ"), (2, (32, 208, 64), "xanh lá")):
            m = mean_rgb(pfiles[i], 1.0)
            dom = (m[0] > 150 and m[1] < 100 and m[2] < 100) if i == 1 else \
                  (m[1] > 150 and m[0] < 100 and m[2] < 100) if i == 2 else \
                  (m[2] > 150 and m[0] < 100 and m[1] < 100)
            rep.check(dom, f"giây 1 của phần {i + 1}: màu {nhat} trội", f"RGB={m}")

        # 2. Giây seconds+1 (thẻ đã tắt) giống hệt bản không thẻ.
        for i in (0, 1):
            s = ssim_frame(pfiles[i], 4.0, p0[i], 4.0)
            rep.check(s >= 0.97, f"giây 4 của phần {i + 1} giống hệt bản không thẻ", f"SSIM={s:.4f}")

        # 3. Thẻ kết: cuối phần 1/2 có thẻ, cuối phần 3 KHÔNG.
        t_end = part_len - 1.0
        m1 = mean_rgb(pfiles[0], t_end)
        rep.check(m1[2] > 150 and m1[0] < 100, "cuối phần 1: thẻ kết hiển thị (nền xanh dương)", f"RGB={m1}")
        m2 = mean_rgb(pfiles[1], t_end)
        rep.check(m2[0] > 150, "cuối phần 2: thẻ kết hiển thị (nền đỏ)", f"RGB={m2}")
        s3 = ssim_frame(pfiles[2], t_end, p0[2], t_end)
        rep.check(s3 >= 0.97, "cuối phần 3 KHÔNG có thẻ kết (giống bản không thẻ)", f"SSIM={s3:.4f}")

        # 4+5. Ảnh bìa riêng (khung giữa thẻ) + caption .txt — lấy từ zip output.
        zfiles = job_zip(a["job_id"])
        jpgs = [n for n in zfiles if n.endswith(".jpg")]
        txts = [n for n in zfiles if n.endswith(".txt") and not n.endswith(".credits.txt")]
        rep.check(len(jpgs) == 3, "đúng 3 ảnh bìa .jpg (mỗi phần 1 ảnh)", str(jpgs))
        rep.check(len(txts) == 3, "đúng 3 caption .txt", str(txts))
        if len(jpgs) == 3:
            jpgs.sort()
            for i, n in enumerate(jpgs):
                with open(f"{OUT}/a_thumb{i + 1}.jpg", "wb") as f:
                    f.write(zfiles[n])
                rep.check(f"phan{i + 1:02d}" in n or f"phan{i + 1}" in n,
                          f"ảnh bìa phần {i + 1} mang tên phần", n)
            for i, j in itertools.combinations(range(3), 2):
                d = mad_png(f"{OUT}/a_thumb{i + 1}.jpg", f"{OUT}/a_thumb{j + 1}.jpg")
                rep.check(d > 3, f"ảnh bìa phần {i + 1} ≠ ảnh bìa phần {j + 1}", f"MAD={d:.1f}")
            # Ảnh bìa phần 2 = nền đỏ (đúng thiết kế thẻ: ảnh + chữ).
            from PIL import Image
            import numpy as np
            x = np.asarray(Image.open(f"{OUT}/a_thumb2.jpg").convert("RGB"), dtype=float)
            rep.check(x[:, :, 0].mean() > 150, "ảnh bìa phần 2 dựng từ thẻ (nền đỏ)",
                      f"R={x[:, :, 0].mean():.0f}")
        if len(txts) == 3:
            txts.sort()
            for i, n in enumerate(txts):
                txt = zfiles[n].decode("utf-8")
                ok_list = all(f"Phần {n2 + 1}/3 — {t}" in txt for n2, t in enumerate(titles))
                rep.check(ok_list, f"txt phần {i + 1} có danh_sach_phan đúng",
                          txt[:120].replace("\n", " | "))
                rep.check(f"P{i + 1}: {titles[i]}" in txt, f"txt phần {i + 1} có tieu_de_phan đúng")
                if i < 2:
                    rep.check(f"tiếp theo P{i + 2}" in txt, f"txt phần {i + 1} có phan_sau đúng")

        # ----------------------------------------------------------------
        print("\n[B] Chỉ khác tiêu đề (cùng nền) → chữ thẻ khác nhau")
        st, b = post_job(opts(titles=titles, per_part_images=False, shared_image=True), AUDIO_25,
                         images={"part_title_image": BLUE})
        sb = wait_job(b["job_id"])
        rep.check(sb.get("status") == "done", "job (cùng nền, khác tiêu đề) xong", str(sb.get("error"))[:150])
        zb = job_zip(b["job_id"])
        bjpgs = sorted(n for n in zb if n.endswith(".jpg"))
        if len(bjpgs) == 3:
            for i, n in enumerate(bjpgs):
                with open(f"{OUT}/b_thumb{i + 1}.jpg", "wb") as f:
                    f.write(zb[n])
            d12 = mad_png(f"{OUT}/b_thumb1.jpg", f"{OUT}/b_thumb2.jpg")
            rep.check(d12 > 1.0, "chữ thẻ phần 1 ≠ phần 2 (ảnh bìa khác dù cùng nền)",
                      f"MAD={d12:.2f}")
        else:
            rep.check(False, "đủ 3 ảnh bìa của job B", str(bjpgs))

        # ----------------------------------------------------------------
        print("\n[C] auto_titles = first_cue (câu phụ đề đầu của phần)")
        st, c = post_job(opts(auto="first_cue"), AUDIO_25,
                         images={"part_title_image": BLUE}, srt=SRT)
        sc = wait_job(c["job_id"])
        rep.check(sc.get("status") == "done", "job first_cue xong", str(sc.get("error"))[:150])
        want = ["Xin chào quý vị thính giả", "Bản tin buổi sáng ngày mùng một tháng Tết",
                "Thời tiết hôm nay và mấy ngày tới"]
        zc = job_zip(c["job_id"])
        ctxt = sorted(n for n in zc if n.endswith(".txt") and not n.endswith(".credits.txt"))
        if len(ctxt) == 3:
            txt = zc[ctxt[1]].decode("utf-8")
            rep.check("P2: Bản tin buổi sáng ngày mùng một tháng Tết" in txt,
                      "tiêu đề phần 2 = câu phụ đề đầu của phần", txt[:150].replace("\n", " | "))
            rep.check(all(f"Phần {n + 1}/3 — {t}" in txt for n, t in enumerate(want)),
                      "danh_sach_phan lấy từ phụ đề")
        else:
            rep.check(False, "đủ 3 caption của job C", str(ctxt))

        # ----------------------------------------------------------------
        print("\n[D] Tiếp tục sau khi huỷ → giống hệt lần chạy thẳng")
        st, d = post_job(opts(titles=titles, per_part_images=True), AUDIO_25, images=imgs, srt=SRT)
        jid = d["job_id"]
        rep.check(cancel_after_first_part(jid), "huỷ sau phần 1")
        wait_job(jid)
        st, _ = req("POST", f"/api/jobs/{jid}/resume")
        sd = wait_job(jid, timeout=300)
        rep.check(st == 200 and sd.get("status") == "done", "tiếp tục xong", str(sd.get("error"))[:150])
        for i, k in enumerate(part_kids(jid)):
            p = f"{OUT}/d_phan{i + 1}.mp4"
            download(k["key"], jid, p)
            rep.check(video_md5(p) == video_md5(pfiles[i]),
                      f"phần {i + 1} sau tiếp tục GIỐNG hệt lần chạy thẳng",
                      f"{video_md5(p)[:10]} vs {video_md5(pfiles[i])[:10]}")

        # ----------------------------------------------------------------
        print("\n[E] Từ chối 400: ảnh/tuỳ chọn không hợp lệ")
        # Ảnh > 10 MB.
        st, e = post_job(opts(), AUDIO_25, images={"part_title_image": big})
        rep.check(st == 400 and "10 MB" in str(e), "ảnh thẻ > 10 MB → 400", str(e)[:120])
        # Ảnh riêng mà không có ảnh nào.
        o = opts(shared_image=False, per_part_images=False)
        o["part_title"]["bg"]["kind"] = "image"
        st, e = post_job(o, AUDIO_25)
        rep.check(st == 400 and "cần chọn ảnh" in str(e), "kind=image không có ảnh → 400", str(e)[:120])
        # seconds ngoài khoảng.
        o = opts()
        o["part_title"]["seconds"] = 0.5
        st, e = post_job(o, AUDIO_25, images={"part_title_image": BLUE})
        rep.check(st == 400 and "1 đến 10" in str(e), "seconds=0.5 → 400", str(e)[:120])
        # Tham chiếu ảnh không có file.
        o = opts()
        o["part_title"]["per_part"] = [{"index": 2, "title": "X", "image_ref": "part_image_2"}]
        st, e = post_job(o, AUDIO_25, images={"part_title_image": BLUE})
        rep.check(st == 400 and "không có file nào upload" in str(e), "tham chiếu ảnh thiếu file → 400", str(e)[:120])
        # Tham chiếu sai dạng.
        o = opts()
        o["part_title"]["per_part"] = [{"index": 2, "title": "X", "image_ref": "anh_2.png"}]
        st, e = post_job(o, AUDIO_25, images={"part_title_image": BLUE})
        rep.check(st == 400 and "không hợp lệ" in str(e), "tham chiếu sai dạng → 400", str(e)[:120])
        # Tắt thẻ → ảnh lẻ vẫn được nhận, job chạy bình thường.
        o = opts(cards=False)
        st, e = post_job(o, AUDIO_25, images={"part_title_image": big})
        rep.check(st in (200, 201), "thẻ TẮT + ảnh > 10 MB vẫn nhận (không kiểm ảnh)", f"HTTP {st}")

        # ----------------------------------------------------------------
        print("\n[F] /api/split-preview trả tiêu đề đề xuất từng phần")
        st, sp = post_multipart(
            "/api/split-preview",
            [("audio", "radio.wav", open(AUDIO_25, "rb").read()),
             ("subtitle", "phu_de.srt", open(SRT, "rb").read())],
            [("max_duration_sec", "10")])
        rep.check(st == 200, "gọi split-preview với SRT", str(sp)[:100])
        titles_sp = sp.get("titles") or []
        rep.check(len(titles_sp) == 3, "trả tiêu đề của 3 phần", f"{len(titles_sp)}")
        if len(titles_sp) == 3:
            rep.check((titles_sp[1] or {}).get("title") == "Bản tin buổi sáng ngày mùng một tháng Tết",
                      "tiêu đề phần 2 = câu phụ đề đầu", str(titles_sp[1]))
            rep.check(all((t or {}).get("title") for t in titles_sp), "mọi phần có tiêu đề")
    finally:
        stop_server(proc)
    ok = rep.summary()
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
