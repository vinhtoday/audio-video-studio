#!/usr/bin/env python3
"""Nghiệm thu UI B4 bằng Playwright (Chromium headless) — crossfade điểm nối + trim audio.

Server riêng (cổng 3205, data dir riêng) rồi mở giao diện thật:

 A. Slider "Crossfade điểm nối khi lặp": 0–2s bước 0.1, mặc định 0.5; #loop-note báo trạng thái
    (bật / giảm còn 1.75s khi kéo lên 2s với clip 4s / Tắt khi về 0); lưu trong rvm-settings.
 B. Dạng sóng: canvas có nét sóng (decodeAudioData); 2 tay kéo chuột → aria-valuenow, ô mm:ss.s,
    số liệu tổng (#stat-audio "… · sau trim") và .trim-len cập nhật; bàn phím ← → ±0.1s, Shift ±1s,
    Home; đoạn tối thiểu 1s (kéo đè → kẹp); ô nhập sai → toast lỗi + trả lại giá trị cũ.
 C. Payload /api/jobs: audio_trim theo thứ tự file + loop_crossfade_sec.
 D. Xuất THẬT: audio 25s trim còn 12s (5→17s) + clip 4s lặp → file ra ≈ 12s (ffprobe), job done,
    không có ghi chú/lỗi.
 E. Đặt lại → cả file; bỏ file → mất trim; "Cắt im lặng đầu/cuối" → server dò → tay tự đặt ≈ 0.7/20.9s.
 F. Điện thoại (375px, cảm ứng): không tràn ngang, kéo tay bằng pointer touch; không có lỗi console.

Chạy: python3 scripts/e2e_b4_ui.py
"""
import json
import os
import re
import shutil
import subprocess
import sys
import time
import urllib.request

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from e2e_b4_loop_trim import duration, freq, make_audio, make_box  # noqa: E402

from playwright.sync_api import sync_playwright  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))  # thư mục gốc repo (chứa Cargo.toml)
BIN = f"{ROOT}/target/release/radio-video-merger"
RUN = f"{ROOT}/e2e_run/b4/ui"
os.makedirs(RUN, exist_ok=True)
PORT = int(os.environ.get("RVM_E2E_UI_PORT", "3205"))
BASE = f"http://127.0.0.1:{PORT}"
OUT = f"{RUN}/out"
os.makedirs(OUT, exist_ok=True)  # media test sinh TRƯỚC khi start_server() tạo thư mục
# make_box/make_audio mượn của e2e_b4_loop_trim dùng thư mục e2e_run/b4/out riêng → tạo sẵn
os.makedirs(f"{ROOT}/e2e_run/b4/out", exist_ok=True)
PRESET = "x_16x9"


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


def start_server():
    shutil.rmtree(RUN, ignore_errors=True)
    os.makedirs(OUT, exist_ok=True)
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
    raise SystemExit("server UI không khởi động được")


def aria(page, side):
    return float(page.eval_on_selector(f'.trim-handle[data-side="{side}"]', "el => el.getAttribute('aria-valuenow')"))


def text(page, sel):
    return page.eval_on_selector(sel, "el => el.textContent").strip()


def drag(page, side, target_sec, dur):
    """Kéo tay `side` tới `target_sec` bằng chuột thật (cuộn hộp sóng vào giữa màn hình, chờ toạ độ ổn định vì trang cuộn mượt)."""
    page.eval_on_selector(".trim-wave", "el => el.scrollIntoView({block: 'center', behavior: 'instant'})")
    prev = None
    for _ in range(40):
        cur = page.locator(".trim-wave").bounding_box()
        if cur == prev:
            break
        prev = cur
        page.wait_for_timeout(100)
    wave = cur
    h = page.locator(f'.trim-handle[data-side="{side}"]').bounding_box()
    x0, y0 = h["x"] + h["width"] / 2, h["y"] + h["height"] / 2
    x1 = wave["x"] + wave["width"] * target_sec / dur
    page.mouse.move(x0, y0)
    page.mouse.down()
    page.mouse.move(x1, y0, steps=10)
    page.mouse.up()
    page.wait_for_timeout(150)


def install_capture(page):
    """Bọc window.fetch để chép trường `options` của POST /api/jobs (body multipart có file — Playwright không đọc được)."""
    page.evaluate("""() => {
      if (window.__b4fetch) return; window.__b4fetch = true; window.__b4 = null;
      const of = window.fetch.bind(window);
      window.fetch = async (u, init) => {
        try {
          if (String(u).endsWith("/api/jobs") && init && init.method === "POST" && init.body instanceof FormData) {
            const f = init.body;
            window.__b4 = { options: JSON.parse(f.get("options")), keys: [...f.keys()],
              audio: f.getAll("audio").map((x) => x.name), videos: f.getAll("videos").map((x) => x.name) };
          }
        } catch (e) { window.__b4 = { err: String(e) }; }
        return of(u, init);
      };
    }""")


def wait_painted(page):
    """Chờ hộp trim của file audio đầu tiên được vẽ (có aria-valuenow)."""
    page.wait_for_function("""() => { const h = document.querySelector('.trim-handle[data-side="start"]'); return !!h && h.getAttribute('aria-valuenow') !== null; }""", timeout=15000)


def touch_drag(page, side, target_sec, dur):
    """Kéo bằng pointer touch (điều khiển sự kiện PointerEvent pointerType=touch)."""
    page.evaluate("""([side, target, dur]) => {
      const wave = document.querySelector('.trim-wave');
      const h = wave.querySelector(`.trim-handle[data-side="${side}"]`);
      const r = wave.getBoundingClientRect(), hr = h.getBoundingClientRect();
      const x0 = hr.left + hr.width / 2, y = hr.top + hr.height / 2, x1 = r.left + r.width * target / dur;
      const ev = (el, type, x, extra) => el.dispatchEvent(new PointerEvent(type, { pointerId: 7, pointerType: 'touch', isPrimary: true,
        clientX: x, clientY: y, bubbles: true, cancelable: true, button: 0, buttons: 1, ...extra }));
      ev(h, 'pointerdown', x0);
      for (let i = 1; i <= 10; i++) ev(wave, 'pointermove', x0 + (x1 - x0) * i / 10);
      ev(wave, 'pointerup', x1, { buttons: 0 });
    }""", [side, target_sec, dur])
    page.wait_for_timeout(150)


def set_time(page, side, value):
    inp = page.locator(f'.trim-time[data-side="{side}"]')
    inp.fill(value)
    inp.press("Enter")
    page.wait_for_timeout(150)


def open_mix_tab(page):
    """Slider crossfade nằm trong tab 'Âm lượng & ghép' — bật tab đó cho hiện."""
    if not page.is_visible("#opt-loop-crossfade"):
        page.click('.tab-btn[data-tab="mix"]')
    page.wait_for_selector("#opt-loop-crossfade", state="visible")


def main():
    rep = Report("Playwright B4 UI crossfade + trim")
    proc = start_server()
    box4 = make_box("ui_box4", 4)
    a25 = make_audio("ui_a25", [(10.0, 440), (15.0, 880)])
    asil = make_audio("ui_asil", [(0.8, None), (20.0, 440), (4.0, None)])
    errors, sent, resp = [], {}, {}
    try:
        with sync_playwright() as p:
            browser = p.chromium.launch()
            page = browser.new_page(viewport={"width": 1280, "height": 900})
            page.on("pageerror", lambda e: errors.append(f"pageerror: {e}"))
            page.on("console", lambda m: errors.append(f"console.{m.type}: {m.text}") if m.type == "error" else None)
            page.on("request", lambda r: sent.update(body=r.post_data_buffer) if r.url.endswith("/api/jobs") and r.method == "POST" else None)
            page.on("response", lambda r: on_job_response(r, resp))

            page.goto(BASE)
            page.evaluate("localStorage.clear()")
            page.reload()
            # 0.9.0: mặc định Cơ bản — tab "Âm lượng & ghép" chỉ có ở Nâng cao.
            page.wait_for_selector("#auto-mode [data-mode='advanced']")
            if page.get_attribute("html", "data-mode") != "advanced":
                page.click("#auto-mode [data-mode='advanced']")
            page.wait_for_function("document.documentElement.getAttribute('data-mode') === 'advanced'")
            open_mix_tab(page)
            install_capture(page)

            # ---------- A. slider + ghi chú lặp ----------
            print("\n[A] Slider crossfade điểm nối + #loop-note")
            sl = page.eval_on_selector("#opt-loop-crossfade", "el => ({min: el.min, max: el.max, step: el.step, value: el.value})")
            rep.check(sl == {"min": "0", "max": "2", "step": "0.1", "value": "0.5"}, "slider 0–2s bước 0.1, mặc định 0.5", str(sl))
            rep.check(text(page, "#loop-crossfade-value") == "0.5 giây", "nhãn slider '0.5 giây'", text(page, "#loop-crossfade-value"))
            page.set_input_files("#file-video", box4)
            page.set_input_files("#file-audio", a25)
            page.wait_for_selector(".audio-card .trim-box canvas", timeout=15000)
            page.wait_for_function("() => !document.getElementById('loop-note').hidden", timeout=15000)
            note = text(page, "#loop-note")
            rep.check("crossfade điểm nối 0.5s" in note and "lặp" in note, "clip 4s + audio 25s: ghi chú lặp báo 'crossfade điểm nối 0.5s'", note)
            rep.check(text(page, "#stat-audio") == "0:25" and text(page, ".trim-len") == "toàn file · 00:25.0",
                      "chưa trim: tổng 0:25, nhãn 'toàn file · 00:25.0'", f"{text(page, '#stat-audio')} / {text(page, '.trim-len')}")
            page.eval_on_selector("#opt-loop-crossfade", "el => { el.value = '2'; el.dispatchEvent(new Event('input', {bubbles: true})); }")
            note2 = text(page, "#loop-note")
            rep.check("giảm còn 1.75s" in note2 and "yêu cầu 2s" in note2, "kéo slider lên 2s với chuỗi 4s → báo 'giảm còn 1.75s'", note2)
            rep.check(text(page, "#loop-crossfade-value") == "2 giây", "nhãn slider theo dõi '2 giây'", text(page, "#loop-crossfade-value"))
            page.eval_on_selector("#opt-loop-crossfade", "el => { el.value = '0'; el.dispatchEvent(new Event('input', {bubbles: true})); }")
            rep.check("crossfade điểm nối: Tắt (cắt cứng)" in text(page, "#loop-note"), "slider 0 → 'crossfade điểm nối: Tắt (cắt cứng)'", text(page, "#loop-note"))
            page.wait_for_timeout(600)
            saved = json.loads(page.evaluate("localStorage.getItem('rvm-settings')") or "{}")
            rep.check(saved.get("opt-loop-crossfade") == "0", "slider lưu vào rvm-settings", str(saved.get("opt-loop-crossfade")))
            page.eval_on_selector("#opt-loop-crossfade", "el => { el.value = '0.5'; el.dispatchEvent(new Event('input', {bubbles: true})); }")
            page.reload()
            open_mix_tab(page)
            install_capture(page)
            rep.check(page.eval_on_selector("#opt-loop-crossfade", "el => el.value") == "0.5"
                      and text(page, "#loop-crossfade-value") == "0.5 giây", "tải lại trang: giữ 0.5 + nhãn đúng",
                      f"{page.eval_on_selector('#opt-loop-crossfade', 'el => el.value')} / {text(page, '#loop-crossfade-value')}")

            # ---------- B. dạng sóng + kéo tay ----------
            print("\n[B] Dạng sóng, kéo tay, bàn phím, ô mm:ss.s")
            page.set_input_files("#file-video", box4)
            page.set_input_files("#file-audio", a25)
            page.wait_for_selector(".audio-card .trim-box canvas", timeout=15000)
            page.wait_for_function("""() => {
              const c = document.querySelector('.trim-box canvas'); if (!c || !c.width) return false;
              const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data; let n = 0;
              for (let i = 3; i < d.length; i += 4) if (d[i] > 0) n++;
              return n > 0.25 * c.width * c.height; }""", timeout=20000)
            filled = page.evaluate("""() => { const c = document.querySelector('.trim-box canvas'); const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
              let n = 0; for (let i = 3; i < d.length; i += 4) if (d[i] > 0) n++; return n / (c.width * c.height); }""")
            rep.check(filled > 0.25, "canvas vẽ dạng sóng từ decodeAudioData (tone → sóng đầy)", f"{filled:.0%} pixel có nét")
            rep.check(not re.search(r"lỗi|giải mã", page.eval_on_selector(".trim-wave", "el => el.title") or "", re.I), "không rơi vào nhánh bỏ vẽ",
                      page.eval_on_selector(".trim-wave", "el => el.title"))
            drag(page, "start", 5.0, 25.0)
            s = aria(page, "start")
            rep.check(abs(s - 5.0) <= 0.3, "kéo tay bắt đầu (chuột) tới ~5s", f"aria-valuenow={s}")
            rep.check(text(page, "#stat-audio") == "0:20 · sau trim", "tổng cập nhật ngay khi kéo: '0:20 · sau trim'", text(page, "#stat-audio"))
            rep.check(re.fullmatch(r"giữ 00:(19\.[7-9]|20\.[0-3]) / 00:25\.0", text(page, ".trim-len")) is not None,
                      ".trim-len 'giữ 00:20.0 / 00:25.0'", text(page, ".trim-len"))
            rep.check(re.fullmatch(r"giữ 0:20 của 0:25", text(page, ".c-dur")) is not None, "thẻ audio: 'giữ 0:20 của 0:25'", text(page, ".c-dur"))
            rep.check("sau trim" in text(page, "#loop-note"), "#loop-note đánh dấu 'sau trim'", text(page, "#loop-note"))
            drag(page, "end", 17.0, 25.0)
            e = aria(page, "end")
            rep.check(abs(e - 17.0) <= 0.3, "kéo tay kết thúc (chuột) tới ~17s", f"aria-valuenow={e}")
            rep.check(text(page, "#stat-audio") == "0:12 · sau trim", "tổng còn '0:12 · sau trim'", text(page, "#stat-audio"))
            set_time(page, "start", "00:05.0")
            set_time(page, "end", "00:17.0")
            rep.check(aria(page, "start") == 5.0 and aria(page, "end") == 17.0 and text(page, ".trim-len") == "giữ 00:12.0 / 00:25.0",
                      "nhập chính xác 00:05.0 → 00:17.0 (mm:ss.s)", f"{aria(page, 'start')}/{aria(page, 'end')} {text(page, '.trim-len')}")
            rep.check(page.eval_on_selector('.trim-time[data-side="start"]', "el => el.value") == "00:05.0", "ô thời gian hiện dạng mm:ss.s",
                      page.eval_on_selector('.trim-time[data-side="start"]', "el => el.value"))
            # Bàn phím
            page.focus('.trim-handle[data-side="end"]')
            page.keyboard.press("ArrowLeft")
            v1 = aria(page, "end")
            page.keyboard.press("Shift+ArrowRight")
            v2 = aria(page, "end")
            page.keyboard.press("Home")
            v3 = aria(page, "end")
            rep.check(abs(v1 - 16.9) < 1e-6 and abs(v2 - 17.9) < 1e-6 and abs(v3 - 6.0) < 1e-6,
                      "bàn phím: ← −0.1s, Shift+→ +1s, Home = bắt đầu + 1s", f"{v1} {v2} {v3}")
            page.keyboard.press("End")
            rep.check(abs(aria(page, "end") - 25.0) < 1e-6, "End = hết file", str(aria(page, "end")))
            set_time(page, "end", "00:17.0")
            # Đoạn tối thiểu 1s: kéo tay kết thúc đè lên trước điểm bắt đầu → kẹp tại 6.0
            drag(page, "end", 1.0, 25.0)
            rep.check(abs(aria(page, "end") - 6.0) < 1e-6 and text(page, "#stat-audio") == "0:01 · sau trim",
                      "đoạn tối thiểu 1s: kéo đè → kẹp tại 6.0 (bắt đầu + 1s)", f"{aria(page, 'end')} {text(page, '#stat-audio')}")
            set_time(page, "end", "00:17.0")
            set_time(page, "start", "abc")
            toast_txt = page.evaluate("() => [...document.querySelectorAll('.toast')].map(t => t.textContent).join(' | ')")
            rep.check("không hợp lệ" in toast_txt and aria(page, "start") == 5.0, "nhập 'abc' → toast lỗi, giữ 5.0", f"{aria(page, 'start')} {toast_txt[:60]}")
            set_time(page, "start", "1:05.5")
            rep.check(abs(aria(page, "start") - 16.0) < 1e-6, "nhập '1:05.5' (65.5s) vượt file → kẹp về end − 1s = 16.0", str(aria(page, "start")))
            set_time(page, "start", "00:05.0")
            rep.check(text(page, "#stat-audio") == "0:12 · sau trim", "trả về 5→17s: tổng 0:12", text(page, "#stat-audio"))
            # Nghe thử đoạn: nút đổi sang "Dừng nghe" rồi trả lại
            page.click('.trim-btn[data-act="preview"]')
            page.wait_for_timeout(600)
            on = text(page, '.trim-btn[data-act="preview"]')
            page.click('.trim-btn[data-act="preview"]')
            off = text(page, '.trim-btn[data-act="preview"]')
            rep.check("Dừng nghe" in on and "Nghe thử đoạn" in off, "nút 'Nghe thử đoạn' bật/tắt được", f"{on} → {off}")
            # Thẻ không bị kéo khi bấm trong hộp trim (draggable tắt lúc pointer xuống)
            rep.check(page.evaluate("() => document.querySelector('.audio-card').draggable") is True, "thẻ audio vẫn kéo đổi thứ tự được ngoài hộp trim")
            # Hình học: tay kéo + vùng chọn đúng vị trí theo giá trị; sóng trong đoạn sáng hơn ngoài đoạn.
            geo = page.evaluate("""() => {
              const r = document.querySelector('.trim-wave').getBoundingClientRect();
              const c = document.querySelector('.trim-handle[data-side="start"]').getBoundingClientRect();
              const e = document.querySelector('.trim-handle[data-side="end"]').getBoundingClientRect();
              const sel = document.querySelector('.trim-sel').getBoundingClientRect();
              const cv = document.querySelector('.trim-wave canvas'); const ctx = cv.getContext('2d');
              const px = (f) => { const d = ctx.getImageData(Math.floor(cv.width * f), Math.floor(cv.height / 2), 1, 1).data; return [d[0], d[1], d[2], d[3]]; };
              return { r: [r.left, r.width], c: c.left + c.width / 2, e: e.left + e.width / 2, sel: [sel.left - r.left, sel.width], outside: px(0.1), inside: px(0.44) };
            }""")
            d = 25.0
            exp_c = geo["r"][0] + geo["r"][1] * 5.0 / d
            exp_e = geo["r"][0] + geo["r"][1] * 17.0 / d
            rep.check(abs(geo["c"] - exp_c) <= 1.0 and abs(geo["e"] - exp_e) <= 1.0, "tay kéo nằm đúng vị trí 5s / 17s trên sóng (±1px)",
                      f"start={geo['c'] - geo['r'][0]:.1f}px/{exp_c - geo['r'][0]:.1f} end={geo['e'] - geo['r'][0]:.1f}/{exp_e - geo['r'][0]:.1f} (W={geo['r'][1]:.0f})")
            rep.check(abs(geo["sel"][0] - (exp_c - geo["r"][0])) <= 1.0 and abs(geo["sel"][1] - (exp_e - exp_c)) <= 1.0, "vùng chọn phủ đúng 5s → 17s",
                      f"left={geo['sel'][0]:.1f} width={geo['sel'][1]:.1f}")
            rep.check(geo["outside"][3] > 0 and geo["inside"][3] > 0 and geo["outside"][:3] != geo["inside"][:3], "sóng ngoài đoạn bị làm mờ, trong đoạn sáng",
                      f"ngoài={geo['outside']} trong={geo['inside']}")
            page.locator("#audio-list").screenshot(path=f"{OUT}/ui_desktop_trim.png")

            # ---------- C. payload ----------
            print("\n[C] Payload gửi lên server")
            chip = page.locator(f'.preset-chip[data-id="{PRESET}"]')
            page.wait_for_selector(".preset-chip", timeout=15000)
            # Chỉ chọn đúng 1 preset để job có đúng 1 file ra (bỏ chọn các preset mặc định).
            page.evaluate("""(id) => { document.querySelectorAll('.preset-chip.selected').forEach((c) => { if (c.dataset.id !== id) c.click(); });
              const mine = document.querySelector(`.preset-chip[data-id="${id}"]`); if (!mine.classList.contains('selected')) mine.click(); }""", PRESET)
            rep.check(page.locator(".preset-chip.selected").count() == 1 and "selected" in (chip.get_attribute("class") or ""),
                      f"chỉ chọn 1 preset {PRESET}", f"{page.locator('.preset-chip.selected').count()} chip")
            sent.clear()
            page.evaluate("() => { window.__b4 = null; }")
            page.click("#btn-export")
            page.wait_for_function("() => !!window.__b4", timeout=30000)
            cap = page.evaluate("() => window.__b4")
            opts = cap.get("options") or {}
            rep.check(opts.get("audio_trim") == [{"index": 0, "start": 5.0, "end": 17.0}], "audio_trim = [{index 0, 5.0, 17.0}] theo thứ tự file", str(opts.get("audio_trim")))
            rep.check(opts.get("loop_crossfade_sec") == 0.5, "loop_crossfade_sec = 0.5", str(opts.get("loop_crossfade_sec")))
            rep.check(len(cap.get("audio", [])) == 1 and len(cap.get("videos", [])) == 1, "1 file audio + 1 file video",
                      f"audio={cap.get('audio')} videos={cap.get('videos')}")

            # ---------- D. xuất thật ----------
            print("\n[D] Xuất thật: audio 25s trim còn 12s + clip 4s lặp")
            page.wait_for_function("() => /Hoàn tất|Thất bại|Đã huỷ/.test(document.getElementById('progress-label').textContent)", timeout=600000)
            label = text(page, "#progress-label")
            rep.check("Hoàn tất" in label, "job xong", label)
            toasts = page.evaluate("() => [...document.querySelectorAll('.toast')].map(t => t.textContent)")
            rep.check(not any(t.startswith("err") for t in page.evaluate("() => [...document.querySelectorAll('.toast')].map(t => t.className)")),
                      "không có toast lỗi", " | ".join(toasts)[:120])
            rep.check(not errors, "không có lỗi console/pageerror trong lúc xuất", " | ".join(errors)[:300])
            jid = resp.get("job_id")
            rep.check(bool(jid), "server trả job_id", str(jid))
            out = f"{OUT}/xuat_that_{jid}.mp4"
            with urllib.request.urlopen(f"{BASE}/api/jobs/{jid}/download/{PRESET}", timeout=60) as r:
                payload = r.read()
            with open(out, "wb") as f:
                f.write(payload)
            with urllib.request.urlopen(f"{BASE}/api/jobs/{jid}", timeout=10) as r:
                job = json.loads(r.read())
            rep.check(job.get("status") == "done" and not job.get("error") and job.get("done_count") == 1, "job done 1/1, không lỗi", str({k: job.get(k) for k in ("status", "error", "done_count", "total_count")}))
            rep.check(not job.get("notes"), "không có ghi chú (chuỗi 4s đủ điều kiện crossfade)", str(job.get("notes")))
            d_out = duration(out)
            rep.check(abs(d_out - 12) < 0.3, "FILE RA ≈ 12s (ffprobe) — audio 25s trim còn 12s", f"{os.path.basename(out)} {d_out:.3f}s {len(payload)/1e6:.1f} MB")
            w, h = subprocess.run(["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height", "-of", "csv=p=0", out],
                                  capture_output=True, text=True).stdout.strip().split(",")
            rep.check((w, h) == ("1280", "720"), "video theo preset x_16x9 1280x720", f"{w}x{h}")
            j_ok, j_detail = junction_smooth(out)
            rep.check(j_ok, "điểm nối lặp trong file ra liền mạch (MAD điểm nối < 3; cắt cứng cùng clip ≈ 15.6)", j_detail)
            a_ok, a_detail = audio_check(out)
            rep.check(a_ok, "audio file ra: dài 12s, 440Hz tại 1s (đoạn 5→6s của nguồn), 880Hz tại 8s (nguồn 13s)", a_detail)

            # ---------- E. đặt lại / đổi file / cắt im lặng ----------
            print("\n[E] Đặt lại, đổi file, cắt im lặng đầu/cuối")
            page.click('.trim-btn[data-act="reset"]')
            rep.check(text(page, ".trim-len") == "toàn file · 00:25.0" and text(page, "#stat-audio") == "0:25", "Đặt lại → cả file, tổng 0:25",
                      f"{text(page, '.trim-len')} / {text(page, '#stat-audio')}")
            rep.check(page.eval_on_selector('.trim-btn[data-act="reset"]', "el => el.disabled"), "nút Đặt lại mờ khi không có trim")
            set_time(page, "start", "00:03.0")
            page.click(".audio-card .icon-btn")
            page.set_input_files("#file-audio", asil)
            wait_painted(page)
            rep.check(aria(page, "start") == 0.0 and aria(page, "end") == 24.8 and text(page, ".trim-len") == "toàn file · 00:24.8",
                      "đổi file khác → không giữ trim của file cũ (file mới 24.8s, cả file)", f"{aria(page, 'start')} {aria(page, 'end')} {text(page, '.trim-len')}")
            page.click('.trim-btn[data-act="silence"]')
            page.wait_for_function("() => document.querySelector('.trim-btn[data-act=\"reset\"]').disabled === false", timeout=30000)
            s2, e2 = aria(page, "start"), aria(page, "end")
            rep.check(abs(s2 - 0.7) < 0.05 and abs(e2 - 20.9) < 0.06, "Cắt im lặng đầu/cuối → tay tự đặt ≈ 0.7s / 20.9s", f"{s2} / {e2}")
            rep.check(text(page, "#stat-audio") == "0:20 · sau trim", "tổng sau khi cắt im lặng: 0:20 · sau trim", text(page, "#stat-audio"))

            # ---------- F'. file > 200MB: bỏ vẽ, chỉ nhập số ----------
            print("\n[F'] File > 200MB: không vẽ dạng sóng, chỉ nhập số")
            big = f"{OUT}/big220mb.wav"  # 1250s × 44.1kHz stereo 16-bit ≈ 220MB
            if not os.path.exists(big):
                subprocess.run(["ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "anullsrc=r=44100:cl=stereo", "-t", "1250", "-c:a", "pcm_s16le", big], check=True)
            page.click(".audio-card .icon-btn")
            page.set_input_files("#file-audio", big)
            page.wait_for_selector(".trim-wave.skipped", timeout=30000)
            wait_painted(page)
            msg = page.eval_on_selector(".trim-msg", "el => el.textContent")
            rep.check(os.path.getsize(big) > 200 * 1024 * 1024 and page.is_visible(".trim-msg") and "không vẽ dạng sóng" in msg and "Nhập thời gian" in msg,
                      "file 220MB: hiện thông báo trên hộp sóng", f"{os.path.getsize(big)/1e6:.0f}MB — {msg}")
            hd = [page.eval_on_selector(f'.trim-handle[data-side="{s}"]', "el => el.disabled") for s in ("start", "end")]
            ins = [page.eval_on_selector(f'.trim-time[data-side="{s}"]', "el => el.disabled") for s in ("start", "end")]
            rep.check(all(hd) and not any(ins), "tay kéo tắt, ô nhập thời gian vẫn dùng được", f"handles={hd} inputs={ins}")
            rep.check(page.evaluate("() => document.querySelector('.trim-wave canvas').getContext('2d').getImageData(0, 0, document.querySelector('.trim-wave canvas').width, document.querySelector('.trim-wave canvas').height).data.filter((v, i) => i % 4 === 3 && v > 0).length") < 0.05 * page.evaluate("() => { const c = document.querySelector('.trim-wave canvas'); return c.width * c.height; }"),
                      "canvas không có nét sóng (bỏ qua decodeAudioData)")
            before = (aria(page, "start"), aria(page, "end"))
            page.locator(".trim-wave").click(position={"x": 200, "y": 29})
            rep.check((aria(page, "start"), aria(page, "end")) == before, "bấm/kéo trên hộp sóng không đổi trim", f"{before} → {(aria(page, 'start'), aria(page, 'end'))}")
            rep.check(re.fullmatch(r"\d+:50", text(page, "#stat-audio")) is not None, "tổng 1250s hiện đúng", text(page, "#stat-audio"))
            set_time(page, "start", "10:00.0")
            set_time(page, "end", "10:12.0")
            rep.check(aria(page, "start") == 600.0 and aria(page, "end") == 612.0 and text(page, "#stat-audio") == "0:12 · sau trim"
                      and text(page, ".trim-len") == "giữ 00:12.0 / 20:50.0", "nhập 10:00.0 → 10:12.0: tổng 0:12 · sau trim",
                      f"{aria(page, 'start')}/{aria(page, 'end')} {text(page, '#stat-audio')} {text(page, '.trim-len')}")
            page.locator("#audio-list").screenshot(path=f"{OUT}/ui_desktop_bigfile.png")
            page.click(".audio-card .icon-btn")
            os.remove(big)
            page.set_input_files("#file-audio", asil)  # trả lại file 24.8s cho phần điện thoại
            wait_painted(page)

            # ---------- F. điện thoại / cảm ứng ----------
            print("\n[F] Điện thoại 375px + cảm ứng")
            page.set_viewport_size({"width": 375, "height": 800})
            page.wait_for_timeout(400)
            sw = page.evaluate("() => document.documentElement.scrollWidth")
            rep.check(sw <= 376, "không tràn ngang ở 375px", f"scrollWidth={sw}")
            tools_w = page.evaluate("() => document.querySelector('.trim-tools').getBoundingClientRect().width")
            wave_w = page.evaluate("() => document.querySelector('.trim-wave').getBoundingClientRect().width")
            rep.check(wave_w > 200 and tools_w <= 375, "dạng sóng + hàng công cụ vừa màn hình", f"wave={wave_w:.0f} tools={tools_w:.0f}")
            over = page.evaluate("""() => [...document.querySelectorAll('.trim-tools > *, .trim-wave, .audio-card')].filter((el) => {
              const r = el.getBoundingClientRect(); return r.right > window.innerWidth + 0.5 || r.left < -0.5; }).map((el) => el.className)""")
            rep.check(over == [], "không phần tử nào của hộp trim tràn ra ngoài màn hình", str(over))
            rows = page.evaluate("""() => { const els = [...document.querySelectorAll('.trim-tools > *')].filter((e) => e.getBoundingClientRect().width > 0);
              return new Set(els.map((e) => Math.round(e.getBoundingClientRect().top))).size; }""")
            rep.check(rows >= 2, f"hàng công cụ tự xuống dòng ở 375px ({rows} dòng)", str(rows))
            vis = page.evaluate("""() => ['preview', 'silence', 'reset'].map((k) => { const b = document.querySelector(`.trim-btn[data-act="${k}"]`);
              const r = b.getBoundingClientRect(); return r.width > 0 && r.height >= 30; })""")
            rep.check(all(vis), "3 nút (nghe thử / cắt im lặng / đặt lại) hiện đủ, cao ≥ 30px", str(vis))
            touch_drag(page, "start", 5.0, 24.8)
            s3 = aria(page, "start")
            rep.check(abs(s3 - 5.0) <= 0.4, "kéo tay bằng cảm ứng tới ~5s", f"aria-valuenow={s3}")
            rep.check(errors == [], "không có lỗi console/pageerror", " | ".join(errors)[:300])
            page.screenshot(path=f"{OUT}/ui_mobile_375.png", full_page=False)
            browser.close()
    finally:
        try:
            os.killpg(os.getpgid(proc.pid), 15)
        except Exception:
            proc.kill()
    return rep.summary()


def on_job_response(response, store):
    """Bắt JSON phản hồi của POST /api/jobs để lấy job_id."""
    try:
        if response.url.endswith("/api/jobs") and response.request.method == "POST":
            store.update(response.json())
    except Exception:
        pass


def junction_smooth(path):
    """MAD cặp khung tại các điểm nối (mỗi 3.5s = D − f) của file ra; cắt cứng cùng clip ≈ 15.6."""
    import numpy as np
    info = json.loads(subprocess.run(["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height,r_frame_rate",
                                      "-of", "json", path], capture_output=True, text=True).stdout)["streams"][0]
    w, h = info["width"], info["height"]
    num, den = map(int, info["r_frame_rate"].split("/"))
    fps = num / den
    raw = subprocess.run(["ffmpeg", "-v", "error", "-i", path, "-an", "-f", "rawvideo", "-pix_fmt", "gray", "-"], capture_output=True).stdout
    arr = np.frombuffer(raw, np.uint8)
    n = arr.size // (w * h)
    arr = arr[:n * w * h].reshape(n, h, w).astype(np.int16)
    mads = np.abs(np.diff(arr, axis=0)).mean(axis=(1, 2))
    vals = []
    for t in (3.5, 7.0, 10.5):
        n_j = int(round(t * fps))
        vals.append(float(mads[n_j - 1:n_j + 1].max()))
    ok = max(vals) < 3.0
    return ok, f"điểm nối MAD={'/'.join(f'{v:.2f}' for v in vals)} (trung vị cả file={float(np.median(mads)):.2f}, max={float(mads.max()):.2f})"


def audio_check(path):
    """Audio trong file ra: đúng đoạn trim 5→17s của nguồn (440Hz 10s đầu, 880Hz sau)."""
    d = duration(path)
    f1, f8, f115 = freq(path, 0.5, 1.0), freq(path, 7.5, 1.0), freq(path, 11.0, 0.9)
    ok = abs(d - 12) < 0.3 and abs(f1 - 440) < 20 and abs(f8 - 880) < 20 and abs(f115 - 880) < 20
    return ok, f"dài {d:.3f}s, 440Hz@1s→{f1:.0f}, 880Hz@8s→{f8:.0f}, 880Hz@11s→{f115:.0f}"


if __name__ == "__main__":
    sys.exit(0 if main() else 1)
