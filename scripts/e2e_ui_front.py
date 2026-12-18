#!/usr/bin/env python3
"""Nghiệm thu giao diện 0.9.1 (chỉ sửa frontend) bằng Playwright (Chromium headless).

Server riêng (cổng 3221, data dir riêng) rồi mở giao diện THẬT trong ngữ cảnh
trình duyệt MỚI (không localStorage), khung nhìn 1366×900:

 A. Định dạng thời lượng: formatDuration (ui.js) làm tròn TỔNG giây TRƯỚC khi
    tách phút và có giờ từ 1 giờ (59.5 → "1:00", 179.99 → "3:00",
    3599.6 → "1:00:00", 0 → "0:00"); quét 0–7200s bước 0.01s không bao giờ ra
    "x:60" (m:ss, h:mm:ss và mm:ss.s). Áp dụng tới nơi đang dùng: thẻ audio,
    thống kê, cảnh báo #dur-warnings, thanh điểm cắt (nhãn + aria + title),
    tóm tắt tự động, ước tính, bảng phụ đề.
 B. Chiều cao trang Cơ bản ≤ RVM_HEIGHT_MAX (mặc định 2500px) sau khi tải
    2 video + audio 30 phút, chọn TikTok; in số đo + geo từng thẻ + ảnh chụp
    toàn trang (RVM_SHOTS_DIR, tiền tố RVM_SHOT_PREFIX).
 C. Nút "▶ Tiếp tục các phần chưa xong" hiện NGAY trên thẻ job vừa huỷ khi đã
    có ≥ 1 phần xong (bấm Huỷ ngay trong thẻ → focus còn trong danh sách);
    ẩn khi chưa có phần nào xong; bấm Tiếp tục → job xong đủ số phần.
 D. (0.10) Huỷ khi thẻ Hàng đợi đang THU GỌN: tự mở rộng thẻ, cuộn tới đúng
    job, toast "Đã huỷ — N/M phần xong" kèm nút "Tiếp tục" — tất cả trong
    1 giây; bấm nút trong TOAST → job chạy nốt đủ số phần.

Chạy: RVM_E2E_MEDIA=<thư mục media> python3 scripts/e2e_ui_front.py
Tuỳ chọn: RVM_ONLY=A,B,C (mặc định cả ba; kịch bản D nằm trong mục C).
"""
import json
import math
import os
import re
import shutil
import subprocess
import sys
import time
import urllib.request

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from e2e_lib import MEDIA, Report  # noqa: E402  (RVM_E2E_MEDIA hoặc <repo>/e2e_media)
import e2e_lib  # noqa: E402  (ensure_media/ensure_legacy_media)

from playwright.sync_api import sync_playwright

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BIN = f"{ROOT}/target/release/radio-video-merger"
RUN = f"{ROOT}/e2e_run/front"
os.makedirs(RUN, exist_ok=True)
PORT = int(os.environ.get("RVM_E2E_UI_PORT", "3221"))
BASE = f"http://127.0.0.1:{PORT}"
SHOTS = os.environ.get("RVM_SHOTS_DIR", os.path.join(RUN, "shots"))
SHOT_PREFIX = os.environ.get("RVM_SHOT_PREFIX", "trang")
HEIGHT_MAX = int(os.environ.get("RVM_HEIGHT_MAX", "2500"))
ONLY = [x.strip().upper() for x in os.environ.get("RVM_ONLY", "A,B,C").split(",") if x.strip()]
VIDEO = f"{MEDIA}/v1.mp4"
VIDEO2 = f"{MEDIA}/v2.mp4"
A30S = f"{MEDIA}/a30s.wav"
A30M = f"{RUN}/radio30.m4a"          # 30 phút (dùng radio_30phut.m4a nếu bộ media có)
A59_7 = f"{RUN}/a59_7.wav"          # 59.7s  → phải hiện "1:00" (không "0:60")
A3599_6 = f"{RUN}/a3599_6.m4a"      # 3599.6s → phải hiện "1:00:00" (không "60:00")
# 3599.96s (WAV 8kHz: số mẫu nguyên nên thời lượng chính xác đến 0.01s) → hộp
# trim (độ chính xác 0.1s) phải tròn lên "1:00:00.0", không "00:60.0".
A3599_96 = f"{RUN}/a3599_96.wav"
X60 = re.compile(r"(?<!\d)\d{1,3}:60(?!\d)")


def exp_clock(sec):
    """Chuỗi mm:ss / h:mm:ss tính ĐỘC LẬP bằng Python: làm tròn giây trước."""
    t = max(0, math.floor(sec + 0.5 + 1e-9))
    h, r = divmod(t, 3600)
    m, s = divmod(r, 60)
    return f"{h}:{m:02d}:{s:02d}" if h else f"{m}:{s:02d}"


def exp_clock_tenths(sec):
    """Chuỗi mm:ss.s / h:mm:ss.s tính độc lập: làm tròn 0.1s trước khi tách."""
    t = max(0, math.floor(sec * 10 + 0.5 + 1e-9))
    h, r = divmod(t, 36000)
    m, s10 = divmod(r, 600)
    return (f"{h}:" if h else "") + f"{m:02d}:{s10 // 10:02d}.{s10 % 10}"


def trim_ok(text, sec, want):
    """Chuỗi của hộp trim khớp công thức độc lập và đúng chuỗi kỳ vọng."""
    return exp_clock_tenths(sec) == want and text.endswith(want)

# Geo từng khối của trang (toạ độ theo tài liệu, đơn vị px).
GEOMETRY_JS = r"""
() => {
  const sels = ['header.topbar', '.hero', '.layout', '.main-col', '#card-ctpl', '#card-input',
    '#card-presets', '#card-overlay', '.side', '.side-in', '#card-preview', '#card-export',
    '#card-queue', '#card-library', 'footer'];
  const y0 = window.scrollY;
  const r = (s) => {
    const el = document.querySelector(s);
    if (!el) return null;
    const b = el.getBoundingClientRect();
    return { top: Math.round(b.top + y0), h: Math.round(b.height), w: Math.round(b.width) };
  };
  return {
    height: document.documentElement.scrollHeight,
    innerW: window.innerWidth, innerH: window.innerHeight,
    clientW: document.documentElement.clientWidth,
    els: Object.fromEntries(sels.map((s) => [s, r(s)])),
  };
}
"""


def start_server():
    shutil.rmtree(f"{RUN}/data", ignore_errors=True)
    os.makedirs(f"{RUN}/data", exist_ok=True)
    env = dict(os.environ, RVM_PORT=str(PORT), RVM_HOST="127.0.0.1",
               RVM_DATA_DIR=f"{RUN}/data", RVM_NO_OPEN="1")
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
    raise SystemExit("server không khởi động được")


def stop_server(proc):
    proc.terminate()
    try:
        proc.wait(timeout=15)
    except subprocess.TimeoutExpired:
        proc.kill()


def api(method, path, data=None):
    body = json.dumps(data).encode() if data is not None else None
    req = urllib.request.Request(BASE + path, data=body, method=method,
                                 headers={"Content-Type": "application/json"} if body else {})
    with urllib.request.urlopen(req, timeout=30) as r:
        return r.status, json.loads(r.read() or b"null")


def ff(*args):
    subprocess.run(["ffmpeg", "-y", "-v", "error", *args], check=True)


def duration(path):
    out = subprocess.run(["ffprobe", "-v", "error", "-show_entries", "format=duration",
                          "-of", "csv=p=0", path], check=True, capture_output=True, text=True).stdout
    return float(out.strip())


def make_media():
    # 0.10: TỰ TẠO e2e_media/ khi thiếu — gọi scripts/make_media.py (bộ legacy
    # clip1.mp4/radio8s.mp3/gray.mp4…) rồi sinh đủ bộ media UI (v1.mp4, v2.mp4,
    # a30s.wav…) để clone sạch không bị FileNotFoundError khi upload.
    e2e_lib.ensure_legacy_media()
    e2e_lib.ensure_media()
    if os.path.exists(f"{MEDIA}/radio_30phut.m4a"):
        global A30M
        A30M = f"{MEDIA}/radio_30phut.m4a"
    elif not os.path.exists(A30M):
        ff("-f", "lavfi", "-i", "sine=frequency=440:duration=1800:sample_rate=8000",
           "-ac", "1", "-c:a", "aac", "-b:a", "32k", A30M)
    if not os.path.exists(A59_7):
        ff("-f", "lavfi", "-i", "sine=frequency=440:duration=59.7:sample_rate=8000",
           "-ac", "1", "-c:a", "pcm_s16le", A59_7)
    if not os.path.exists(A3599_6):
        ff("-f", "lavfi", "-i", "sine=frequency=330:duration=3599.6:sample_rate=8000",
           "-ac", "1", "-c:a", "aac", "-b:a", "8k", A3599_6)
    if not os.path.exists(A3599_96):
        ff("-f", "lavfi", "-i", "sine=frequency=330:duration=3599.96:sample_rate=8000",
           "-ac", "1", "-c:a", "pcm_s16le", A3599_96)
    d = {os.path.basename(p): round(duration(p), 3) for p in (A30M, A59_7, A3599_6, A3599_96)}
    print("  media:", d)
    return d


def goto_home(page):
    page.goto(BASE)
    page.wait_for_selector("#preset-grid .preset-chip")


def to_mode(page, mode):
    page.wait_for_selector(f"#auto-mode [data-mode='{mode}']")
    if page.evaluate("document.documentElement.getAttribute('data-mode')") != mode:
        page.click(f"#auto-mode [data-mode='{mode}']")
    page.wait_for_function(
        f"document.documentElement.getAttribute('data-mode') === '{mode}'")


def wait_audio_probed(page, timeout=25):
    """Đợi thẻ audio cuối cùng đọc xong thời lượng (c-dur khác '0:00')."""
    deadline = time.time() + timeout
    while time.time() < deadline:
        ok = page.evaluate(
            "() => [...document.querySelectorAll('#audio-list .audio-card .c-dur')]"
            ".every((e) => e.textContent && e.textContent !== '0:00' && !/^đang/.test(e.textContent))")
        if ok:
            page.wait_for_timeout(700)
            return True
        page.wait_for_timeout(250)
    return False


def clear_audio(page):
    for _ in range(8):
        if not page.eval_on_selector_all("#audio-list .audio-card .icon-btn", "els => els.length"):
            return
        page.locator("#audio-list .audio-card .icon-btn").first.click()
        page.wait_for_timeout(250)


def set_audio(page, path):
    """Thay hẳn audio đang có (app nốp thêm audio mới — phải bỏ thẻ cũ trước)."""
    to_mode(page, "advanced")
    clear_audio(page)
    page.set_input_files("#file-audio", path)
    wait_audio_probed(page)


def ensure_preset(page, pid, want=True):
    """Chọn/bỏ chọn một preset theo trạng thái HIỆN TẠI của chip (lựa chọn đã
    lưu trong localStorage sau lần nạp trước — bấm mù sẽ bật/tắt sai)."""
    sel = page.evaluate("(id) => document.querySelector(`.preset-chip[data-id='${id}']`)?.classList.contains('selected')", pid)
    if bool(sel) != want:
        page.click(f".preset-chip[data-id='{pid}']")
        page.wait_for_timeout(250)


def load_scenario(page):
    """Đúng kịch bản của yêu cầu: 2 video + audio 30 phút, chọn TikTok, Cơ bản."""
    goto_home(page)
    to_mode(page, "advanced")
    page.set_input_files("#file-video", [VIDEO, VIDEO2])
    page.set_input_files("#file-audio", A30M)
    wait_audio_probed(page)
    ensure_preset(page, "tiktok_9x16")
    to_mode(page, "basic")
    page.wait_for_timeout(1500)


def measure(page, tag):
    os.makedirs(SHOTS, exist_ok=True)
    g = page.evaluate(GEOMETRY_JS)
    # Chụp toàn trang: tạm nới khung nhìn theo chiều cao tài liệu để không bị
    # phần dính (sticky) che/đè giữa chừng, rồi trả lại 1366×900.
    page.set_viewport_size({"width": 1366, "height": max(900, g["height"] + 40)})
    page.wait_for_timeout(500)
    g2 = page.evaluate(GEOMETRY_JS)
    page.set_viewport_size({"width": 1366, "height": 900})
    page.wait_for_timeout(300)
    page.screenshot(path=f"{SHOTS}/{SHOT_PREFIX}-{tag}.png", full_page=True)
    g["height_noroi"] = g2["height"]
    print(f"  [{tag}] chiều cao trang = {g['height']}px (khung nhìn {g['innerW']}×{g['innerH']},"
          f" clientWidth {g['clientW']}px)")
    for k, v in g["els"].items():
        if v:
            print(f"      {k:14s} top {v['top']:5d}  cao {v['h']:4d}  rộng {v['w']}")
    with open(f"{SHOTS}/{SHOT_PREFIX}-{tag}.json", "w") as f:
        json.dump(g, f, ensure_ascii=False, indent=1)
    return g


# ------------------------------------------------------------------ A
FMT_JS = r"""
async () => {
  const ui = await import('/static/js/ui.js');
  const auto = await import('/static/js/auto.js');
  const f = ui.formatDuration;
  const cases = [[59.5, '1:00'], [179.99, '3:00'], [3599.6, '1:00:00'], [0, '0:00'],
                 [59.4, '0:59'], [59.49, '0:59'], [119.5, '2:00'], [3599.4, '59:59'],
                 [3599.5, '1:00:00'], [3600, '1:00:00'], [3723, '1:02:03'],
                 [1800, '30:00'], [-5, '0:00'], [NaN, '0:00'], [Infinity, '0:00'], ['abc', '0:00']];
  const got = cases.map(([s, want]) => ({ s: String(s), got: f(s), ok: f(s) === want }));
  // Quét 0–7200s bước 0.01s: không bao giờ ":60", và luôn khớp phép chia
  // độc lập từ tổng giây đã làm tròn.
  let bad = [], n = 0;
  for (let x = 0; x <= 7200; x += 0.01, n++) {
    const s = f(x);
    if (/(^|:)\d*:60($|:)/.test(s)) { if (bad.length < 5) bad.push([x, s]); }
    const r = Math.round(x), h = Math.floor(r / 3600), m = Math.floor((r % 3600) / 60), ss = r % 60;
    const want = h ? `${h}:${String(m).padStart(2, '0')}:${String(ss).padStart(2, '0')}`
                  : `${m}:${String(ss).padStart(2, '0')}`;
    if (s !== want) { if (bad.length < 10) bad.push([x, s, want]); }
  }
  const t10 = auto.clockTenths;
  const tenths = [[59.96, '01:00.0'], [3599.96, '1:00:00.0'], [0, '00:00.0'], [59.94, '00:59.9'],
                  [125.47, '02:05.5']].map(([s, want]) => ({ s: String(s), got: t10(s), ok: t10(s) === want }));
  let bad10 = [];
  for (let x = 0; x <= 7200; x += 0.01) {
    const s = t10(x);
    if (/60\.0$/.test(s)) { if (bad10.length < 5) bad10.push([x, s]); }
  }
  return { got, bad, n, tenths, bad10, clock3599: auto.clock(3599.6), clock59: auto.clock(59.5) };
}
"""


def section_a(page, rep):
    print("\n[A] Định dạng thời lượng: làm tròn tổng trước khi tách, không bao giờ x:60")
    goto_home(page)
    r = page.evaluate(FMT_JS)
    by = {c["s"]: c for c in r["got"]}
    for s, want in [("59.5", "1:00"), ("179.99", "3:00"), ("3599.6", "1:00:00"), ("0", "0:00")]:
        c = by[s]
        rep.check(c["ok"], f"formatDuration({s}) → \"{want}\"", f'ra "{c["got"]}"')
    rep.check(all(c["ok"] for c in r["got"]), "formatDuration: các ca biên khác (59.4, 3599.4/3599.5, 3723, NaN…)",
              "; ".join(f'{c["s"]}→"{c["got"]}"' for c in r["got"] if not c["ok"]))
    rep.check(not r["bad"], f"formatDuration: quét {r['n']} giá trị 0–7200s bước 0.01s không ra x:60, khớp phép chia độc lập",
              str(r["bad"][:4]))
    rep.check(all(c["ok"] for c in r["tenths"]) and not r["bad10"],
              "clockTenths (mm:ss.s / h:mm:ss.s): làm tròn 0.1s trước, quét 7200s không ra '60.0'",
              "; ".join(f'{c["s"]}→"{c["got"]}"' for c in r["tenths"] if not c["ok"]) + str(r["bad10"][:3]))
    rep.check(r["clock59"] == "1:00" and r["clock3599"] == "1:00:00",
              "clock (auto.js — tóm tắt) cùng quy tắc", f'{r["clock59"]} / {r["clock3599"]}')

    # ---- Nơi đang dùng: thẻ audio + thống kê + hộp trim.
    set_audio(page, A59_7)
    d59 = page.inner_text("#audio-list .audio-card .c-dur")
    stat59 = page.inner_text("#stat-audio")
    trim59 = page.inner_text("#audio-list .audio-card .trim-len")
    rep.check(d59 == exp_clock(59.7) == "1:00" and stat59 == d59,
              "thẻ audio 59.7s + ô 'Audio' hiện \"1:00\" (không \"0:60\")", f"{d59} / {stat59}")
    # Hộp trim có độ chính xác 0.1s: 59.7s đúng là "00:59.7" (không "0:60",
    # không nhảy thành "01:00.0") — so với công thức tính độc lập từ thời lượng thật.
    rep.check(trim_ok(trim59, 59.7, "00:59.7") and not X60.search(trim59),
              "hộp trim 59.7s hiện \"00:59.7\" (độ chính xác 0.1s, không nhảy lên 1:00)",
              f"{trim59!r} · kỳ vọng {exp_clock_tenths(59.7)!r}")
    set_audio(page, A3599_6)
    d_h = page.inner_text("#audio-list .audio-card .c-dur")
    stat_h = page.inner_text("#stat-audio")
    trim_h = page.inner_text("#audio-list .audio-card .trim-len")
    rep.check(d_h == exp_clock(3599.6) == "1:00:00" and stat_h == d_h,
              "thẻ audio 3599.6s hiện \"1:00:00\" (không \"60:00\")", f"{d_h} / {stat_h}")
    # 3599.6s ở độ 0.1s vẫn là "59:59.6" (chưa tới 3599.95) — giây và phút đều
    # < 60, không "00:60.0".
    rep.check(trim_ok(trim_h, 3599.6, "59:59.6") and not X60.search(trim_h),
              "hộp trim 3599.6s hiện \"59:59.6\" (không \"00:60.0\")", f"{trim_h!r}")
    set_audio(page, A3599_96)
    d_t = page.inner_text("#audio-list .audio-card .c-dur")
    trim_t = page.inner_text("#audio-list .audio-card .trim-len")
    # Giờ không thêm số 0 (như "1:00:00" ở thẻ), phút luôn 2 chữ số.
    rep.check(trim_ok(trim_t, 3599.96, "1:00:00.0") and d_t == exp_clock(3599.96) == "1:00:00",
              "hộp trim 3599.96s tròn lên \"1:00:00.0\" (không \"00:60.0\")", f"{trim_t!r} · thẻ {d_t!r}")
    set_audio(page, A3599_6)  # về audio 1 giờ gọn nhẹ cho phần kế tiếp (kế hoạch cắt)

    # ---- Cảnh báo + thanh điểm cắt + tóm tắt + ước tính với audio 1 giờ, TikTok 10 phút.
    page.set_input_files("#file-video", [VIDEO])
    page.wait_for_timeout(600)
    ensure_preset(page, "tiktok_9x16")
    page.wait_for_timeout(1800)
    warns = page.inner_text("#dur-warnings")
    rep.check("Audio 1:00:00 > 10:00" in warns and "6 phần" in warns,
              "cảnh báo #dur-warnings: \"Audio 1:00:00 > 10:00 → sẽ chia thành 6 phần\"", warns[:110])
    plan = page.evaluate(r"""() => {
      const p = document.querySelector('.split-plan');
      if (!p) return null;
      const sc = p.querySelectorAll('.sp-scale span');
      return { end: sc[sc.length - 1].textContent,
               parts: [...p.querySelectorAll('.sp-part')].map((e) => e.textContent + ' | ' + e.title),
               cuts: [...p.querySelectorAll('.sp-cut')].map((h) => h.getAttribute('aria-valuetext') + ' @' + h.getAttribute('aria-valuenow')) };
    }""")
    rep.check(bool(plan) and plan["end"] == "1:00:00",
              "thanh điểm cắt: nhãn cuối thanh là \"1:00:00\" (không \"60:00\")",
              json.dumps(plan, ensure_ascii=False)[:160] if plan else "không có .split-plan")
    if plan:
        rep.check(len(plan["cuts"]) == 5 and plan["cuts"][-1].startswith("Điểm cắt 5 tại 50:00"),
                  "thanh điểm cắt: 5 điểm cắt, điểm cuối \"tại 50:00\"; aria-valuenow giữ số gốc",
                  " ; ".join(plan["cuts"]))
        rep.check(any("50:00 – 1:00:00 (10:00)" in t for t in plan["parts"]),
                  "thanh điểm cắt: tooltip phần cuối \"50:00 – 1:00:00 (10:00)\"", " ; ".join(plan["parts"][-1:]))
    rep.check(not X60.search(page.inner_text("#card-presets")), "thẻ Nền tảng không chứa chuỗi x:60",
              page.inner_text("#card-presets")[:120])
    to_mode(page, "basic")
    page.wait_for_timeout(1200)
    summary = page.inner_text("#auto-summary-list")
    rep.check("6 phần" in summary and "audio 1:00:00 > 10:00" in summary,
              "tóm tắt tự động: \"Chia 6 phần (audio 1:00:00 > 10:00)\"", summary.replace("\n", " | ")[:150])
    est = page.inner_text("#export-estimate")
    rep.check(est and not X60.search(est), "ước tính trước khi xuất có số phần, không x:60", est[:120])

    # ---- Bảng phụ đề (mm:ss.s): cue kết thúc 00:00:59,960 → "01:00.0".
    srt = f"{RUN}/cue59_96.srt"
    with open(srt, "w") as fh:
        fh.write("1\n00:00:00,000 --> 00:00:59,960\nHello\n\n2\n00:01:00,000 --> 00:59:59,960\nXin chào\n")
    to_mode(page, "advanced")
    page.click("#ovl-tabs .tab-btn[data-tab='sub']")
    page.set_input_files("#cue-srt-input", srt)   # nạp file → parseSrtText → renderCueTable
    page.wait_for_selector("#cue-tbody tr", timeout=10000)
    ends = page.eval_on_selector_all("#cue-tbody .cue-end", "els => els.map((e) => e.value)")
    starts = page.eval_on_selector_all("#cue-tbody .cue-start", "els => els.map((e) => e.value)")
    rep.check(ends == ["01:00.0", "1:00:00.0"] and starts == ["00:00.0", "01:00.0"],
              "bảng phụ đề: 59.96s → \"01:00.0\", 3599.96s → \"1:00:00.0\" (không \"00:60.0\")",
              f"bắt đầu {starts} · kết thúc {ends}")


# ------------------------------------------------------------------ B
def section_b(page, rep):
    print("\n[B] Chiều cao trang Cơ bản (1366×900, 2 video + audio 30 phút, TikTok)")
    load_scenario(page)
    sel = page.eval_on_selector_all(".preset-chip.selected", "els => els.map(e => e.dataset.id)")
    rep.check(sel == ["tiktok_9x16"], "kịch bản: TikTok đang được chọn", str(sel))
    rep.check(page.evaluate("document.documentElement.getAttribute('data-mode')") == "basic",
              "kịch bản: chế độ Cơ bản")
    g = measure(page, "co-ban-1366x900")   # ngay sau khi tải (còn dòng "Đang dò im lặng…")
    text = page.inner_text("body")
    rep.check(len(page.eval_on_selector_all("#clips-list .clip-card", "els => els")) == 2
              and len(page.eval_on_selector_all("#audio-list .audio-card", "els => els")) == 1,
              "kịch bản: 2 video + 1 audio đã tải")
    rep.check(g["height"] <= HEIGHT_MAX, f"chiều cao trang Cơ bản ≤ {HEIGHT_MAX}px (ngay sau khi tải)",
              f"{g['height']}px (thẻ cao nhất: xem số đo trên)")
    rep.check(not X60.search(text), "toàn bộ chữ trên trang không chứa x:60", str(X60.search(text)))
    # 1–2s sau, server đọc xong kế hoạch cắt → dòng "Đang dò im lặng… [Huỷ]"
    # trong hộp cảnh báo biến mất, trang ngắn hơn nữa. Đo cả trạng thái ổn định.
    try:
        page.wait_for_selector("#dur-warnings .warn-row.busy", state="detached", timeout=60000)
    except Exception:
        pass
    page.wait_for_timeout(700)
    g2 = measure(page, "co-ban-1366x900-on-dinh")
    rep.check(g2["height"] <= g["height"] and g2["height"] <= HEIGHT_MAX,
              f"chiều cao trang Cơ bản ổn định (hết dò im lặng) ≤ {HEIGHT_MAX}px",
              f"{g['height']}px → {g2['height']}px")

    # ---- Thu gọn nhưng KHÔNG bỏ tính năng (đo xong mới mở/đóng lại).
    # Thẻ "Cấu hình": đóng → 1 dòng mảnh; mở → đủ nút template / dự án / đặt lại.
    ctpl_h = page.evaluate("() => Math.round(document.getElementById('card-ctpl').getBoundingClientRect().height)")
    rep.check(ctpl_h <= 50, "thẻ 'Cấu hình' khi đóng chỉ còn 1 dòng mảnh (≤ 50px; trước 76px)", f"{ctpl_h}px")
    cfg_ids = ["ctpl-select", "btn-ctpl-save", "btn-ctpl-update", "btn-ctpl-delete", "btn-ctpl-export",
               "btn-ctpl-import", "btn-project-save", "btn-project-open", "btn-reset-settings"]
    CFG_JS = """(ids) => Object.fromEntries(ids.map((i) => {
      const e = document.getElementById(i);
      if (!e) return [i, null];
      const b = e.getBoundingClientRect();
      return [i, b.width > 0 && b.height > 0];
    }))"""
    rep.check(page.evaluate("() => document.getElementById('card-ctpl').open") is False,
              "thẻ 'Cấu hình' đóng mặc định ở trạng thái chưa dùng")
    h_before = page.evaluate("() => document.documentElement.scrollHeight")
    page.click("#card-ctpl summary.cfg-summary")
    page.wait_for_timeout(300)
    cfg = page.evaluate(CFG_JS, cfg_ids)
    rep.check(all(v is not None for v in cfg.values()) and sum(1 for v in cfg.values() if v) >= 6,
              "bấm 'Cấu hình' → mở ra, đủ 9 ô/nút (template kênh, dự án, đặt lại) — ≥ 6 hiện ngay",
              str(cfg))
    h_open = page.evaluate("() => document.documentElement.scrollHeight")
    page.click("#card-ctpl summary.cfg-summary")
    page.wait_for_timeout(300)
    h_closed = page.evaluate("() => document.documentElement.scrollHeight")
    rep.check(h_open > h_closed + 100 and h_closed == h_before,
              "đóng lại thẻ 'Cấu hình' → trang về đúng chiều cao trước khi mở (mở ra cao hơn, không mất nội dung)",
              f"mở {h_open}px · đóng {h_closed}px · trước khi mở {h_before}px")

    # Ô tên: chưa dùng → 1 dòng (nhãn rời màn hình, ô nhập vẫn dùng được); gõ tên
    # → mở ra đủ nhãn + thẻ xem trước; xoá tên → gọn lại; Nâng cao luôn đủ.
    NAME_JS = """() => {
      const f = document.getElementById('output-name-field'), i = document.getElementById('opt-name');
      const l = f.querySelector(':scope > label'), p = document.getElementById('name-preview');
      const w = (e) => Math.round(e.getBoundingClientRect().width), h = (e) => Math.round(e.getBoundingClientRect().height);
      return { idle: f.classList.contains('idle'), field_h: h(f), input_h: h(i),
               input_ok: i.offsetParent !== null && !i.disabled && !i.readOnly,
               label_w: w(l), label_text: l.textContent, preview: getComputedStyle(p).display,
               preview_text: p.textContent, placeholder: i.placeholder,
               labelled: (i.labels && i.labels.length) || (i.getAttribute('aria-label') ? 1 : 0) };
    }"""
    n0 = page.evaluate(NAME_JS)
    rep.check(n0["idle"] and n0["input_ok"] and n0["input_h"] >= 38 and n0["field_h"] <= 56,
              "ô tên khi chưa dùng: gọn còn 1 dòng (field ≤ 56px; trước 102px), ô nhập vẫn bấm/gõ được",
              f"idle={n0['idle']} field {n0['field_h']}px, ô nhập {n0['input_h']}px, dùng được={n0['input_ok']}")
    rep.check(n0["label_w"] <= 1 and n0["preview"] == "none" and n0["labelled"] >= 1,
              "ô tên khi chưa dùng: nhãn rời màn hình (vẫn là tên tiếp cận của ô nhập), thẻ xem trước tên ẩn",
              f"nhãn rộng {n0['label_w']}px, nhãn gắn với ô={n0['labelled']}, thẻ {n0['preview']}")
    page.type("#opt-name", "Kem chong nang", delay=25)
    page.wait_for_function("() => !document.getElementById('output-name-field').classList.contains('idle')")
    page.wait_for_function("() => document.getElementById('name-preview').textContent.includes('Kem chong nang')", timeout=8000)
    n1 = page.evaluate(NAME_JS)
    rep.check((not n1["idle"]) and n1["label_w"] > 80 and n1["preview"] != "none" and "Kem chong nang" in n1["preview_text"],
              "gõ tên → ô tên tự mở ra đủ nhãn + thẻ xem trước tên file", f"nhãn rộng {n1['label_w']}px · {n1['preview_text'][:70]}")
    rep.check(n1["field_h"] > n0["field_h"] + 40, "ô tên có tên cao hơn hẳn khi gọn (đủ 3 dòng nhãn/ô/thẻ)",
              f"{n0['field_h']}px → {n1['field_h']}px")
    page.fill("#opt-name", "")
    page.wait_for_function("() => document.getElementById('output-name-field').classList.contains('idle')")
    to_mode(page, "advanced")
    n2 = page.evaluate(NAME_JS)
    rep.check(n2["label_w"] > 80 and n2["preview"] != "none",
              "Nâng cao: ô tên luôn hiện đủ nhãn + thẻ xem trước dù tên trống", f"nhãn rộng {n2['label_w']}px · thẻ {n2['preview']}")
    to_mode(page, "basic")
    page.wait_for_timeout(400)
    n3 = page.evaluate(NAME_JS)
    rep.check(n3["idle"] and n3["field_h"] <= 56 and page.evaluate("() => document.documentElement.scrollHeight") == g2["height"],
              "về Cơ bản + tên trống → ô gọn lại, trang đúng chiều cao ổn định đã đo", f"field {n3['field_h']}px")


# ------------------------------------------------------------------ C
RESUME_TEXT = "▶ Tiếp tục các phần chưa xong"


def queue_jobs():
    _, d = api("GET", "/api/queue")
    return d.get("jobs") or []


def find_job(jid):
    return next((j for j in queue_jobs() if j.get("id") == jid), None)


def done_parts(j):
    return [c for c in (j.get("children") or []) if c.get("part") and c.get("status") == "done"]


def wait_parts(jid, n, timeout=90):
    deadline = time.time() + timeout
    j = find_job(jid)
    while time.time() < deadline:
        j = find_job(jid) or {}
        if j.get("status") in ("done", "error", "cancelled"):
            return j
        if len(done_parts(j)) >= n:
            return j
        time.sleep(0.15)
    return j


def row_sel(jid):
    return f"#queue-list .q-row[data-id='{jid}']"


def ui_wait(page, js, arg=None, timeout=8000):
    """Đợi giao diện đáp ứng điều kiện JS (trả về True/False, không ném lỗi)."""
    try:
        page.wait_for_function(js, arg=arg, timeout=timeout)
        return True
    except Exception:  # noqa: BLE001 — hết hạn chờ → False, caller tự check
        return False


def start_job(page, timeout=15):
    """Bấm Xuất, mở thẻ Hàng đợi trước → trả id job MỚI (đợi API nhận job
    đang chạy/chờ — thẻ cũ vẫn nằm trong danh sách nên không đợi theo DOM)."""
    if page.get_attribute("#card-queue", "open") is None:
        page.click("#card-queue .sec-title")
        page.wait_for_timeout(300)
    before = {j["id"] for j in queue_jobs()}
    page.click("#btn-export")
    deadline = time.time() + timeout
    while time.time() < deadline:
        active = [j["id"] for j in queue_jobs()
                  if j["status"] in ("queued", "running") and j["id"] not in before]
        if active:
            return active[0]
        time.sleep(0.1)
    raise RuntimeError("không thấy job mới sau khi bấm Xuất")


def section_c(page, rep):
    print("\n[C] Nút Tiếp tục các phần chưa xong: hiện ngay sau khi huỷ, ẩn khi không có gì tiếp tục")
    # Giới hạn tuỳ chỉnh 12 giây → audio 30 giây chia 3 phần BẰNG NHAU (10 giây
    # mỗi phần); không đặt thì preset mặc định dài hơn 30 giây → không chia. Phần
    # nào cũng render xong trong vài giây (đủ thời gian huỷ sau phần 1). Data
    # dir của server test được xoá mỗi lần chạy → không cần trả lại giới hạn.
    st, body = api("PUT", "/api/preset-limits", {"tiktok_9x16": {"custom_sec": 12}})
    rep.check(st == 200 and body.get("ok") is True, "đặt giới hạn TikTok 12 giây (API)", str(body)[:80])
    goto_home(page)
    to_mode(page, "advanced")
    page.set_input_files("#file-video", [VIDEO])
    page.set_input_files("#file-audio", A30S)
    wait_audio_probed(page)
    ensure_preset(page, "tiktok_9x16")
    page.wait_for_timeout(1500)
    parts_txt = page.evaluate("() => (document.querySelector('.split-plan .sp-head b') || {}).textContent || ''")
    m = re.search(r"(\d+) phần", parts_txt)
    rep.check(bool(m) and int(m.group(1)) >= 2, "kịch bản: audio 30s / giới hạn 12s → chia ≥ 2 phần", parts_txt)
    n_parts = int(m.group(1)) if m else 3

    # ---- C1: huỷ NGAY TRONG THẺ (focus còn nằm trong danh sách) → nút hiện ngay.
    jid = start_job(page)
    j = wait_parts(jid, 1)
    rep.check(len(done_parts(j)) >= 1, "C1: phần 1 đã xong khi huỷ", f"{len(done_parts(j))} phần xong")
    resume_sel = f"{row_sel(jid)} .q-btn:text-is('{RESUME_TEXT}')"
    page.locator(f"{row_sel(jid)} .q-btn", has_text="Huỷ").click()
    t0 = time.time()
    page.wait_for_selector(resume_sel, state="visible", timeout=8000)
    dt = time.time() - t0
    focus_txt = page.evaluate("() => document.activeElement && document.activeElement.textContent")
    in_list = page.evaluate("() => document.getElementById('queue-list').contains(document.activeElement)")
    page.wait_for_timeout(2500)  # để một vòng polling nữa chạy qua: nút phải vẫn ở đó
    still = page.is_visible(resume_sel)
    rep.check(dt < 1.0, f"C1: nút 'Tiếp tục' hiện NGAY trên thẻ job vừa huỷ ({dt:.2f}s < 1s, không chờ vòng polling 1.5s)",
              f"{dt:.2f}s")
    rep.check(in_list, "C1: nút hiện dù focus vẫn nằm trong danh sách (focus guard không nuốt lần vẽ)", "")
    rep.check(still, "C1: nút vẫn hiện sau các vòng polling tiếp theo", "")
    rep.check(focus_txt == RESUME_TEXT, "C1: focus trả về đúng nút Tiếp tục (bàn phím không bị rơi về body)",
              str(focus_txt))
    jc = find_job(jid)
    rep.check(jc["status"] == "cancelled", "C1: job đã huỷ", jc["status"])
    chip = page.inner_text(f"{row_sel(jid)} .q-chip")
    rep.check(chip.strip() == "Đã huỷ", "C1: thẻ ghi 'Đã huỷ'", chip)

    # ---- Bấm Tiếp tục → job chạy nốt và xong đủ 3 phần.
    page.click(resume_sel)
    page.wait_for_timeout(900)
    jr = find_job(jid)
    rep.check(jr["status"] in ("queued", "running"), "C1: bấm Tiếp tục → job về hàng đợi/chạy lại", jr["status"])
    rep.check(len(done_parts(jr)) >= 1, "C1: phần đã xong được giữ (không render lại)",
              f"{len(done_parts(jr))} phần xong ngay sau Tiếp tục")
    # Trong lúc job chạy lại, focus vẫn nằm trong thẻ (ta đã trả về nút của
    # chính thẻ đó) → thẻ vẫn phải cập nhật tiến độ rồi chuyển sang "Xong"
    # mà KHÔNG cần người dùng rời focus đi chỗ khác.
    deadline = time.time() + 180
    samples = []
    while time.time() < deadline:
        samples.append((page.inner_text(f"{row_sel(jid)} .q-chip"), page.inner_text(f"{row_sel(jid)} .q-pct")))
        jf = find_job(jid) or {}
        if jf.get("status") in ("done", "error", "cancelled"):
            break
        page.wait_for_timeout(200)
    kids = jf.get("children") or []
    rep.check(jf.get("status") == "done" and len(kids) == n_parts and all(c["status"] == "done" for c in kids),
              "C1: Tiếp tục xong → job hoàn tất đủ số phần",
              f"{jf.get('status')} · {len(kids)} phần · " + str([c.get("status") for c in kids]))
    rep.check(bool(jf.get("has_zip")), "C1: job có zip sau khi đủ phần", str(jf.get("has_zip")))
    focus_in = page.evaluate("() => document.getElementById('queue-list').contains(document.activeElement)")
    ui_ok = ui_wait(page, "(s) => { const c = document.querySelector(s + ' .q-chip'); return !!c && c.textContent.includes('Xong'); }",
                    arg=row_sel(jid))
    qtxt = page.inner_text(row_sel(jid))
    rep.check(ui_ok and "Xong" in qtxt and RESUME_TEXT not in qtxt,
              "C1: thẻ Hàng đợi tự ghi 'Xong ✓' khi job xong, không còn nút Tiếp tục", qtxt[:90])
    rep.check(focus_in, "C1: thẻ tự cập nhật trong khi focus vẫn nằm trong danh sách (không phải chờ rời focus mới vẽ)",
              "")
    running_pcts = sorted({p for c, p in samples if "Đang chạy" in c or "Chờ" in c})
    rep.check(len(running_pcts) >= 2, "C1: trong lúc job chạy lại, dòng tiến độ của thẻ đổi theo từng vòng polling",
              str(running_pcts)[:110])
    focus_txt2 = page.evaluate("() => document.activeElement && document.activeElement.textContent")
    rep.check("Xem" in str(focus_txt2), "C1: job xong → focus ở nút '▶ Xem' của cùng thẻ (bàn phím đi tiếp được ngay)",
              str(focus_txt2))
    ui_ok2 = ui_wait(page, "() => document.querySelectorAll('#child-list .child-row.done').length === document.querySelectorAll('#child-list .child-row').length && document.querySelectorAll('#child-list .child-row.done').length > 0")
    child_rows = page.eval_on_selector_all("#child-list .child-row", "els => els.map(e => e.className)")
    rep.check(ui_ok2 and len(child_rows) == 3 and all("done" in c for c in child_rows),
              "C1: thẻ tiến độ chạy theo job Tiếp tục: đủ dòng phần, đều xong", str(child_rows))
    plabel = page.inner_text("#progress-label")
    rep.check(plabel == "Hoàn tất! Sẵn sàng tải xuống." and page.is_visible("#btn-download-zip"),
              "C1: thẻ tiến độ báo 'Hoàn tất' + nút tải zip", f"{plabel!r}")
    ranges = sorted(page.eval_on_selector_all("#child-list .child-row .c-range", "els => els.map(e => e.textContent)"))
    want_ranges = sorted(f" · {exp_clock(c['part']['start'])}–{exp_clock(c['part']['end'])}" for c in kids if c.get("part"))
    rep.check(len(ranges) == n_parts and ranges == want_ranges and not any(X60.search(r) for r in ranges),
              "C1: khoảng thời lượng từng phần (từ API) hiện đúng quy tắc, không x:60",
              f"{ranges} · kỳ vọng {want_ranges}")

    # ---- C2: huỷ khi CHƯA có phần nào xong → không có gì để tiếp tục → không hiện nút.
    jid2 = start_job(page)
    page.locator(f"{row_sel(jid2)} .q-btn", has_text="Huỷ").click()
    ui_wait(page, "(s) => { const c = document.querySelector(s + ' .q-chip'); return !!c && c.textContent.includes('Đã huỷ'); }",
            arg=row_sel(jid2))
    j2 = find_job(jid2) or {}
    n_done = len(done_parts(j2))
    page.wait_for_timeout(2000)
    has_btn = page.is_visible(f"{row_sel(jid2)} .q-btn:text-is('{RESUME_TEXT}')")
    # Nút hiện ⇔ có ≥ 1 phần đã xong (quy tắc canResumeParts) — không phụ
    # thuộc việc huỷ lúc nào.
    rep.check(has_btn == (n_done >= 1), "C2: nút Tiếp tục hiện khi và chỉ khi có ≥ 1 phần đã xong",
              f"{n_done} phần xong · nút hiện={has_btn}")
    if n_done == 0:
        rep.check(not has_btn, "C2: huỷ trước khi phần nào xong → KHÔNG có gì để tiếp tục, không hiện nút",
                  page.inner_text(row_sel(jid2))[:100])
        btns = page.eval_on_selector_all(f"{row_sel(jid2)} .q-btn", "els => els.map(e => e.textContent)")
        rep.check(btns == ["Xoá"], "C2: thẻ chỉ còn nút Xoá", str(btns))

    # ---- C3: huỷ bằng nút Huỷ ở thẻ tiến độ (ngoài danh sách) → nút cũng hiện ngay.
    for _ in range(6):   # dọn các thẻ cũ cho gọn
        old = page.locator("#queue-list .q-btn", has_text="Xoá")
        if old.count() == 0:
            break
        old.first.click()
        page.wait_for_timeout(500)
    jid3 = start_job(page)
    wait_parts(jid3, 1)
    page.click("#btn-cancel")
    resume3 = f"{row_sel(jid3)} .q-btn:text-is('{RESUME_TEXT}')"
    t0 = time.time()
    page.wait_for_selector(resume3, state="visible", timeout=8000)
    dt = time.time() - t0
    rep.check(dt < 1.0, f"C3: huỷ bằng nút Huỷ ở thẻ tiến độ → nút hiện ngay ({dt:.2f}s < 1s)", f"{dt:.2f}s")
    page.locator(resume3).click()
    deadline = time.time() + 20
    while time.time() < deadline:
        if (find_job(jid3) or {}).get("status") in ("queued", "running"):
            break
        page.wait_for_timeout(150)
    deadline = time.time() + 180
    while time.time() < deadline:
        jf = find_job(jid3) or {}
        if jf.get("status") in ("done", "error", "cancelled"):
            break
        page.wait_for_timeout(500)
    kids3 = jf.get("children") or []
    rep.check(jf.get("status") == "done" and len(kids3) == n_parts
              and all(c["status"] == "done" for c in kids3),
              "C3: Tiếp tục xong → job đủ số phần",
              f"{jf.get('status')} · {len(kids3)} phần")
    ui_ok3 = ui_wait(page, "(s) => { const c = document.querySelector(s + ' .q-chip'); return !!c && c.textContent.includes('Xong'); }",
                     arg=row_sel(jid3))
    rep.check(ui_ok3 and not page.is_visible(resume3),
              "C3: thẻ ghi 'Xong ✓', nút Tiếp tục biến mất", page.inner_text(row_sel(jid3))[:80])

    # ---- C4: huỷ khi thẻ Hàng đợi đang THU GỌN → tự mở rộng + cuộn tới job
    # + toast "Đã huỷ — N/M phần xong" kèm nút Tiếp tục; bấm nút TRONG TOAST
    # → job chạy nốt đủ số phần.
    jid4 = start_job(page)
    j4 = wait_parts(jid4, 1)
    n_done4 = len(done_parts(j4))
    total4 = len([c for c in (j4.get("children") or []) if c.get("part")])
    # Thu gọn thẻ Hàng đợi + cuộn lên đầu trang (kịch bản tệ nhất: nút đang
    # nằm trong phần đã thu gọn và ngoài màn hình). Toast của kịch bản C3
    # (9 giây tuổi thọ) cũng bị dọn để chỉ đọc/bấm đúng toast C4.
    if page.get_attribute("#card-queue", "open") is not None:
        page.click("#card-queue .sec-title")
        page.wait_for_timeout(300)
    page.evaluate("() => document.getElementById('toast-root').replaceChildren()")
    page.evaluate("window.scrollTo(0, 0)")
    page.wait_for_timeout(200)
    page.click("#btn-cancel")
    t0 = time.time()
    # Toast + nút Tiếp tục phải thấy được trong 1 giây (nút không nằm trong
    # phần đang thu gọn vì thẻ tự mở rộng).
    page.wait_for_selector("#toast-root .toast .t-btn:text-is('Tiếp tục')", state="visible", timeout=8000)
    dt4 = time.time() - t0
    toast_txt = page.inner_text("#toast-root .toast .t-msg")
    # N có thể tăng nếu một phần nữa kịp xong giữa lúc chụp và lúc huỷ — chỉ
    # cần đúng dạng "Đã huỷ — N/M phần xong", N ≥ 1 và M đúng tổng số phần.
    m4 = re.fullmatch(r"Đã huỷ — (\d+)/(\d+) phần xong", toast_txt.strip())
    rep.check(dt4 < 1.0, f"C4: toast + nút 'Tiếp tục' hiện trong 1 giây ({dt4:.2f}s)", f"{dt4:.2f}s")
    rep.check(bool(m4) and int(m4.group(1)) >= n_done4 and int(m4.group(2)) == total4,
              "C4: toast ghi đúng 'Đã huỷ — N/M phần xong' (N ≥ phần đã xong, M đúng tổng phần)",
              toast_txt[:60])
    rep.check(page.get_attribute("#card-queue", "open") is not None,
              "C4: thẻ Hàng đợi TỰ MỞ RỘNG sau khi huỷ (nút không nằm trong phần thu gọn)", "")
    # Thẻ job hiển thị trong khung nhìn (trang tự cuộn tới job) — dùng
    # getBoundingClientRect (toạ độ viewport, không phải toạ độ trang) và
    # chờ tới khi row thực sự nằm trong khung nhìn: cuộn mượt mất ~0,5s và
    # các cục layout khác (thu gọn giới thiệu) có thể chạy ngay sau.
    ui_ok4 = ui_wait(
        page,
        "(sel) => { const r = document.querySelector(sel); if (!r) return false;"
        " const b = r.getBoundingClientRect(); return b.top < innerHeight && b.bottom > 0; }",
        arg=row_sel(jid4),
        timeout=4000,
    )
    sy = page.evaluate("window.scrollY")
    rep.check(ui_ok4,
              "C4: trang tự cuộn tới đúng job trong thẻ Hàng đợi",
              f"scrollY={sy}")
    # Toast "Đã huỷ job." chung không xuất hiện thêm (trùng lời).
    rep.check(not page.locator("#toast-root .toast .t-msg", has_text="Đã huỷ job.").count(),
              "C4: không còn toast 'Đã huỷ job.' trùng lời", "")
    # Bấm nút Tiếp tục TRONG TOAST → job chạy nốt đủ số phần.
    page.click("#toast-root .toast .t-btn:text-is('Tiếp tục')")
    deadline = time.time() + 20
    while time.time() < deadline:
        if (find_job(jid4) or {}).get("status") in ("queued", "running"):
            break
        page.wait_for_timeout(150)
    j4r = find_job(jid4) or {}
    rep.check(j4r.get("status") in ("queued", "running") and len(done_parts(j4r)) >= n_done4,
              "C4: bấm Tiếp tục trong toast → job xếp lại hàng, phần đã xong được giữ",
              f"{j4r.get('status')} · {len(done_parts(j4r))} phần xong")
    deadline = time.time() + 180
    while time.time() < deadline:
        j4r = find_job(jid4) or {}
        if j4r.get("status") in ("done", "error", "cancelled"):
            break
        page.wait_for_timeout(500)
    kids4 = j4r.get("children") or []
    rep.check(j4r.get("status") == "done" and len(kids4) == n_parts
              and all(c["status"] == "done" for c in kids4),
              "C4: bấm nút trong toast → job hoàn tất đủ số phần",
              f"{j4r.get('status')} · {len(kids4)} phần")


def main():
    dur = make_media()
    rep = Report("UI 0.9.1/0.10 frontend: định dạng thời lượng · chiều cao Cơ bản · nút Tiếp tục + toast")
    proc = start_server()
    console_errors = []
    try:
        with sync_playwright() as p:
            browser = p.chromium.launch()
            ctx = browser.new_context(viewport={"width": 1366, "height": 900})
            page = ctx.new_page()
            page.on("console", lambda m: console_errors.append(m.text) if m.type == "error" else None)
            page.on("pageerror", lambda e: console_errors.append(str(e)))
            page.on("dialog", lambda d: d.accept())
            if "B" in ONLY:
                # Đo TRƯỚC các thay đổi khác của test (trang mới, ngữ cảnh mới).
                section_b(page, rep)
            if "A" in ONLY:
                section_a(page, rep)
            if "C" in ONLY:
                section_c(page, rep)
            rep.check(len(console_errors) == 0, "0 lỗi console (error/pageerror)",
                      "; ".join(console_errors[:3]))
            browser.close()
    finally:
        stop_server(proc)
    ok = rep.summary()
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
