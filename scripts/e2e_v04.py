#!/usr/bin/env python3
"""E2E bản 0.4 — render thật qua HTTP rồi đo bằng pixel/ffprobe (không nhìn ảnh).

Chạy: RVM_BASE=http://127.0.0.1:3100 python3 -I scripts/e2e_v04.py
Cần server bản mới đang chạy ở RVM_BASE.
"""
import json
import os
import subprocess
import sys

import numpy as np
from PIL import Image

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
os.environ.setdefault("RVM_BASE", "http://127.0.0.1:3100")
import e2e_lib as L  # noqa: E402

L.MEDIA = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "e2e_media")

if not L.ensure_server(L.BASE):
    raise SystemExit("server không chạy được — xem e2e_run/server-<cổng>/server.log")

PRESET = "tiktok_9x16"
GREEN = (57, 255, 20)
results = []


def check(ok, label, detail=""):
    results.append(bool(ok))
    print(("PASS  " if ok else "FAIL  ") + label + (f" — {detail}" if detail else ""), flush=True)


def ff(cmd):
    subprocess.run(cmd, shell=True, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def frame(path, t):
    png = f"{L.MEDIA}/frame_{os.getpid()}_{str(t).replace('.', '_')}.png"
    L.frame_at(path, t, png)
    return np.asarray(Image.open(png).convert("RGB")).astype(np.int16)


def count(img, region, pred):
    x0, y0, x1, y1 = region
    crop = img[y0:y1, x0:x1]
    r, g, b = crop[..., 0], crop[..., 1], crop[..., 2]
    return int(np.count_nonzero(pred(r, g, b)))


def white(r, g, b):
    return (r > 190) & (g > 190) & (b > 190)


def accent(r, g, b):
    return (abs(r - GREEN[0]) < 60) & (abs(g - GREEN[1]) < 60) & (abs(b - GREEN[2]) < 60)


# Vùng đo trên khung 1080x1920 (TikTok, vùng an toàn trên 140 / dưới 440).
TOP = (0, 140, 1080, 320)        # chữ overlay (position = top)
SUB = (0, 1020, 1080, 1096)      # phụ đề — nằm ngay phía trên visualizer
VIZ = (0, 1094, 1080, 1440)      # visualizer (cao 18% = 346px, cách vùng an toàn 40px)
TRACK = (0, 1466, 1080, 1482)    # thanh tiến độ


def main():
    m = L.ensure_media()
    if not os.path.exists(f"{m}/bg.mp4"):
        ff(f"ffmpeg -y -f lavfi -i color=c=0x202020:size=640x360:rate=30:duration=3 "
           f"-c:v libx264 -preset ultrafast -pix_fmt yuv420p {m}/bg.mp4")
    if not os.path.exists(f"{m}/a6.wav"):
        ff(f'ffmpeg -y -f lavfi -i "sine=frequency=440:duration=6,tremolo=f=4:d=0.9" {m}/a6.wav')
    srt = ("1\n00:00:00,500 --> 00:00:03,000\nXin chào các bạn\n\n"
           "2\n00:00:03,500 --> 00:00:05,800\nĐây là phụ đề thử\n\n").encode("utf-8")

    st, _, html = L.get("/")
    check(st == 200 and b'id="opt-viz"' in html and b'id="opt-progress"' in html and b'id="opt-quality"' in html,
          "UI có control visualizer / thanh tiến độ / chất lượng")
    check(b"github.com/vinhtoday/audio-video-studio" in html, "UI liên kết đúng repo GitHub")
    check(b'id="sub-size" min="12" max="80" step="2" value="52"' in html, "Cỡ phụ đề mặc định 52 px")

    def job(name, options, extra=()):
        fields = [("videos", "bg.mp4", L.read(f"{m}/bg.mp4")), ("audio", "a6.wav", L.read(f"{m}/a6.wav")), *extra,
                  ("options", None, json.dumps(options, ensure_ascii=False).encode("utf-8"))]
        resp, code = L.post_job(fields)
        if code != 200:
            check(False, f"{name}: POST /api/jobs", str(resp)[:300])
            return None
        st = L.wait_job(resp["job_id"], 300)
        child = next((c for c in st.get("children", []) if c["preset_id"] == PRESET), {})
        err = (st.get("error") or child.get("error") or "")[:500]
        check(st.get("status") == "done" and child.get("status") == "done", f"{name}: job render xong",
              f"status={st.get('status')} child={child.get('status')} {err}")
        if st.get("status") != "done" or child.get("status") != "done":
            return None
        out = f"{m}/{name}.mp4"
        L.download(resp["job_id"], PRESET, out)
        return out

    base = {"presets": [{"id": PRESET}], "quality": "fast"}
    ctl = job("v04_control", dict(base))
    full_opt = dict(base, volume=150, fade_out=2,
                    text={"enabled": True, "content": "ĐÀI PHÁT THANH", "uppercase": True,
                          "letter_spacing": 16, "position": "top"},
                    subtitle={"enabled": True},
                    visuals={"visualizer": "wave", "progress_bar": True})
    full = job("v04_full", full_opt, [("subtitle", "sub.srt", srt)])

    if ctl:
        pr = L.ffprobe(ctl)
        dur = float(pr["format"]["duration"])
        vs = next(s for s in pr["streams"] if s["codec_type"] == "video")
        check(vs["width"] == 1080 and vs["height"] == 1920, "control: khung 1080x1920",
              f'{vs["width"]}x{vs["height"]}')
        check(abs(dur - 6.0) < 0.3, "control: thời lượng bằng audio 6s", f"{dur:.2f}s")
        f1 = frame(ctl, 1.0)
        c = [count(f1, R, P) for R, P in ((TOP, white), (SUB, white), (VIZ, accent), (TRACK, accent))]
        check(max(c) < 30, "control: nền sạch — không chữ, không visualizer, không thanh tiến độ",
              f"top={c[0]} sub={c[1]} viz={c[2]} track={c[3]}")

    if full:
        f1 = frame(full, 1.0)
        t1 = count(f1, TOP, white)
        check(t1 >= 150, "chữ overlay hiện ở TRÊN khung, né vùng an toàn", f"{t1} px trắng")
        s1 = count(f1, SUB, white)
        check(s1 >= 150, "phụ đề burn-in hiện đúng chỗ (cỡ px thật, nằm trên visualizer)", f"{s1} px trắng")
        s_gap = count(frame(full, 3.25), SUB, white)
        check(s_gap < 40, "phụ đề biến mất giữa hai câu (đúng mốc SRT)", f"{s_gap} px")
        v1 = count(f1, VIZ, accent)
        # Từ bản B3 đường sóng là nét mỏng giữa vùng VIZ (~16–42px tuỳ biên
        # độ audio), không còn phủ ≥200px như giao diện 0.4. Kiểm sâu hơn về
        # sóng âm nằm ở e2e_viz_wave.py (dùng trung bình kênh xanh trong vùng).
        check(v1 >= 10, "visualizer sóng âm vẽ nét sóng trong vùng VIZ", f"{v1} px màu nhấn")
        w1 = count(frame(full, 0.6), TRACK, accent)
        w2 = count(frame(full, 5.4), TRACK, accent)
        check(100 <= w1 <= 2500, "thanh tiến độ lúc 0.6s (~10% chiều ngang)", f"{w1} px")
        check(w2 >= 3 * max(w1, 1), "thanh tiến độ dài ra theo thời gian",
              f"0.6s={w1}px, 5.4s={w2}px")
        raw = subprocess.run(f"ffmpeg -v error -i {full} -vn -f f32le -ac 1 -ar 16000 -",
                             shell=True, capture_output=True, check=True).stdout
        a = np.frombuffer(raw, dtype=np.float32)

        def rms(t0, t1):
            seg = a[int(t0 * 16000):int(t1 * 16000)].astype(np.float64)
            return float(np.sqrt(np.mean(seg ** 2)))

        head, tail = rms(1.0, 1.5), rms(5.7, 6.0)
        check(head > 0.05 and tail < 0.2 * head, "fade-out 2s về im lặng ở cuối file (volume 150%)",
              f"rms 1.0–1.5s={head:.3f}, 5.7–6.0s={tail:.4f}")

    passed = sum(results)
    print(f"\nKẾT QUẢ E2E: {passed}/{len(results)} kiểm tra đạt.")
    for f in os.listdir(m):
        if f.startswith("frame_"):
            os.remove(os.path.join(m, f))
    sys.exit(0 if passed == len(results) and results else 1)


if __name__ == "__main__":
    main()
