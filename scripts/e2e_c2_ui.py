#!/usr/bin/env python3
"""Nghiệm thu UI C2 bằng Playwright (Chromium headless) — Template kênh, nhạc nền/ducking/loudnorm, mẫu đặt tên.

Server riêng (cổng 3213, data dir riêng), mở giao diện thật:
 A. Điều khiển mới có đúng mặc định (bgm 15%, ducking tắt + Nâng cao ẩn, loudnorm tắt, I=-14, mẫu rỗng, 4 thẻ).
 B. Đặt ~65 tuỳ chọn + logo + font → "Lưu mới" → server có template (has_logo/has_font).
 C. Tải lại trang → Đặt lại mặc định → chọn template trong dropdown → MỌI ô được điền lại y như lúc lưu
    (so sánh snapshot), badge logo/font từ template hiện; localStorage có các khoá mới.
 D. Xem trước tên theo mẫu ({ten}_{ngay}, bỏ dấu, tên rỗng, thẻ lạ → ⚠).
 E. Xuất THẬT với video + audio + nhạc nền + loudnorm I=-16 (từ template) → file đúng tên mẫu, stereo, ≈ -16 LUFS.
 F. Xuất JSON → Nhập JSON (template mới, áp dụng ngay) → Cập nhật → Xoá. Điện thoại 375px không tràn ngang.
 G. Pill "N job đang chạy" trên header dùng chung dữ liệu với thẻ hàng đợi: bấm Xuất → trong ~3 giây
    hiện ≥ 1 (chu kỳ quét /api/queue 1,5 giây + thời gian upload); job xong hoặc bấm Huỷ → về 0 trong ~3 giây.
 H. Slug template: "Kênh Radio Đêm" → kenh-radio-dem (Đ → D); slug cũ kenh-radio-em vẫn đọc được.

Chạy: python3 scripts/e2e_c2_ui.py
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
import urllib.parse
import urllib.request

from playwright.sync_api import sync_playwright

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))  # thư mục gốc repo (chứa Cargo.toml)
BIN = f"{ROOT}/target/release/radio-video-merger"
RUN = f"{ROOT}/e2e_run/c2ui"
os.makedirs(RUN, exist_ok=True)
PORT = int(os.environ.get("RVM_E2E_C2UI_PORT", "3213"))
BASE = f"http://127.0.0.1:{PORT}"
DATA, OUT = f"{RUN}/data", f"{RUN}/out"
MEDIA = os.environ.get("RVM_E2E_MEDIA", os.path.join(ROOT, "e2e_media"))
if not os.path.exists(f"{MEDIA}/v1.mp4"):  # tự sinh media test khi thiếu (cần ffmpeg)
    import sys as _sys
    _sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    from e2e_lib import ensure_media as _ensure_media
    _ensure_media()
LOGO, FONT, BG = f"{MEDIA}/logo.png", f"{MEDIA}/font.ttf", f"{MEDIA}/bg.mp4"
TODAY = datetime.date.today().isoformat()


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
    raise SystemExit("server không lên")


def api(method, path):
    try:
        r = urllib.request.urlopen(urllib.request.Request(BASE + path, method=method), timeout=300)
        return r.status, r.read(), dict(r.headers)
    except urllib.error.HTTPError as e:
        return e.code, e.read(), dict(e.headers)


IDS = ["opt-volume", "opt-fade", "opt-fast", "opt-quality", "opt-xfade", "opt-transition", "opt-loop-crossfade",
       "opt-name-strip", "opt-name-pattern", "opt-bgm-volume", "opt-ducking", "opt-duck-threshold", "opt-duck-ratio",
       "opt-duck-attack", "opt-duck-release", "opt-loudnorm", "opt-loudnorm-i", "opt-loudnorm-precise",
       "opt-label-enable", "opt-label-size", "opt-label-color", "opt-viz", "opt-viz-position", "opt-viz-height",
       "opt-viz-color", "opt-viz-opacity", "opt-progress", "opt-progress-color",
       "txt-enable", "txt-content", "txt-font", "txt-size", "txt-color", "txt-color-hex", "txt-border", "txt-border-color",
       "txt-border-color-hex", "txt-start", "txt-end", "txt-box-enable", "txt-box-color", "txt-box-opacity", "txt-box-padding",
       "txt-shadow-enable", "txt-shadow-color", "txt-shadow-offset", "txt-spacing", "txt-uppercase",
       "sub-enable", "sub-size", "sub-color", "sub-color-hex", "sub-font",
       "wm-enable", "wm-name", "wm-size", "wm-color", "wm-color-hex", "wm-border", "wm-opacity", "wm-margin", "wm-position",
       "wm-logo-scale", "wm-moving", "wm-move-every", "wm-shadow"]

SNAP = """(ids) => {
  const o = {};
  for (const id of ids) { const el = document.getElementById(id); o[id] = el.type === "checkbox" ? el.checked : el.value; }
  const seg = (q) => { const b = document.querySelector(q + " .seg-btn.selected"); return b ? b.getAttribute("data-" + q.slice(1).replace("-row", "").replace("-position", "").replace("-source-row", "").replace("-mode", "")) : null; };
  const g = (q, a) => { const b = document.querySelector(q + " .seg-btn.selected"); return b ? b.getAttribute(a) : null; };
  o.__presets = [...document.querySelectorAll(".preset-chip.selected")].map((c) => c.getAttribute("data-id")).sort();
  o.__fit = g("#fit-row", "data-fit"); o.__txt = g("#txt-position", "data-pos"); o.__wm = g("#wm-kind", "data-kind");
  o.__sub = g("#sub-source-row", "data-subsrc"); o.__split = g("#split-mode", "data-split"); o.__lpos = g("#label-position", "data-lpos");
  for (const id of ["txt-box-pair", "txt-shadow-pair", "duck-opts", "loudnorm-opts", "viz-opts", "custom-size-row", "progress-color-field"]) o["h:" + id] = document.getElementById(id).hidden;
  o["d:wm-name-row"] = document.getElementById("wm-name-row").style.display;
  return o;
}"""
SET = """([id, v]) => { const el = document.getElementById(id); if (!el) throw new Error(id);
  if (el.type === "checkbox") el.checked = !!v; else el.value = v;
  el.dispatchEvent(new Event("input", { bubbles: true })); el.dispatchEvent(new Event("change", { bubbles: true })); return true; }"""

VALS = {"opt-volume": "130", "opt-fade": "1.5", "opt-fast": True, "opt-quality": "high", "opt-xfade": "0.5", "opt-transition": "smoothleft",
        "opt-loop-crossfade": "1", "opt-name-strip": True, "opt-name-pattern": "{ten}_{ngay}", "opt-bgm-volume": "35", "opt-ducking": True,
        "opt-duck-threshold": "-32", "opt-duck-ratio": "8", "opt-duck-attack": "50", "opt-duck-release": "600", "opt-loudnorm": True,
        "opt-loudnorm-i": "-16", "opt-loudnorm-precise": True, "opt-label-enable": True, "opt-label-size": "40", "opt-label-color": "#112233",
        "opt-viz": "bars", "opt-viz-position": "top", "opt-viz-height": "25", "opt-viz-color": "#00ff00", "opt-viz-opacity": "60",
        "opt-progress": True, "opt-progress-color": "#ff00ff",
        "txt-enable": True, "txt-content": "Chào mừng C2", "txt-size": "50", "txt-color": "#FF0000", "txt-color-hex": "#FF0000", "txt-border": "6",
        "txt-uppercase": True, "txt-box-enable": True, "txt-box-color": "#222222", "txt-box-opacity": "60", "txt-box-padding": "20",
        "txt-shadow-enable": True, "txt-shadow-color": "#333333", "txt-shadow-offset": "5", "txt-spacing": "8", "txt-start": "1",
        "sub-enable": True, "sub-size": "40", "sub-color": "#00FF00", "sub-color-hex": "#00FF00",
        "wm-enable": True, "wm-name": "@kenh.c2", "wm-size": "44", "wm-color": "#FFFF00", "wm-color-hex": "#FFFF00", "wm-border": "4",
        "wm-opacity": "55", "wm-margin": "40", "wm-position": "top_left", "wm-moving": True, "wm-move-every": "7", "wm-shadow": True}
SEGS = [("#fit-row", "pad"), ("#txt-position", "top"), ("#split-mode", "split"), ("#label-position", "bottom")]


def lufs(path):
    err = subprocess.run(["ffmpeg", "-nostats", "-i", path, "-af", "ebur128", "-f", "null", "-"], capture_output=True, text=True).stderr
    m = re.findall(r"I:\s+(-?[\d.]+) LUFS", err)
    return float(m[-1]) if m else float("nan")


# Trạng thái pill "N job đang chạy" trên header + thẻ hàng đợi, đọc trong CÙNG
# một lần evaluate để hai số luôn cùng một lần cập nhật.
PILL = """() => { const p = document.getElementById("pill-queue-text").textContent;
  const m = /(\\d+) job đang chạy/.exec(p);
  const h = /đang chạy (\\d+), đang chờ (\\d+)/.exec(document.getElementById("queue-hint").textContent);
  return { pill: p, on: document.getElementById("pill-queue").classList.contains("on"),
           n: m ? Number(m[1]) : null, running: h ? Number(h[1]) : null, queued: h ? Number(h[2]) : null,
           rows: document.querySelectorAll("#queue-list .q-row.running, #queue-list .q-row.queued").length }; }"""
PILL_GE_1 = "/^[1-9]\\d* job đang chạy/.test(document.getElementById('pill-queue-text').textContent)"
PILL_BANG_0 = "document.getElementById('pill-queue-text').textContent === '0 job đang chạy'"


def cho_pill(page, pred_js, t_click, giay=1.0):
    """Chờ tối đa `giay` giây KỂ TỪ LÚC BẤM (`t_click`) để pill thỏa `pred_js`.
    Trả (đạt?, số giây từ lúc bấm đến lúc pill thỏa, dữ liệu pill)."""
    con_lai = max(50, int(giay * 1000) - int((time.time() - t_click) * 1000))
    try:
        page.wait_for_function(f"() => {pred_js}", timeout=con_lai)
        return True, time.time() - t_click, page.evaluate(PILL)
    except Exception:
        return False, time.time() - t_click, page.evaluate(PILL)


def main():
    R = Report("C2 UI")
    proc = start_server()
    errors = []
    try:
        with sync_playwright() as p:
            browser = p.chromium.launch(args=["--no-sandbox", "--autoplay-policy=no-user-gesture-required"])
            page = browser.new_page(viewport={"width": 1280, "height": 900})
            ANSWER = {"prompt": ""}
            page.on("dialog", lambda d: d.accept(ANSWER["prompt"]) if d.type == "prompt" else d.accept())
            page.on("pageerror", lambda e: errors.append(str(e)))
            page.on("console", lambda m: errors.append(m.text) if m.type == "error" and "favicon" not in m.text and "Failed to load resource" not in m.text else None)
            page.goto(BASE + "/")
            page.wait_for_selector("#btn-export")
            # 0.9.0: mặc định Cơ bản — test C2 cần đủ ô của Nâng cao.
            page.wait_for_selector("#auto-mode [data-mode='advanced']")
            if page.get_attribute("html", "data-mode") != "advanced":
                page.click("#auto-mode [data-mode='advanced']")
            page.wait_for_function("document.documentElement.getAttribute('data-mode') === 'advanced'")

            def setv(id, v):
                page.evaluate(SET, [id, v])

            def wait_toast(txt, timeout=15000):
                page.wait_for_function("document.getElementById('toast-root').textContent.includes(" + json.dumps(txt) + ")", timeout=timeout)

            def templates():
                return json.loads(api("GET", "/api/templates")[1])["templates"]

            def wait_js(pred, timeout=15000):
                page.wait_for_function(pred, timeout=timeout)

            # ------------------------------------------------ A. mặc định
            d = page.evaluate("""() => ({bgm: document.getElementById("opt-bgm-volume").value, duck: document.getElementById("opt-ducking").checked,
                duckHidden: document.getElementById("duck-opts").hidden, ln: document.getElementById("opt-loudnorm").checked, lnHidden: document.getElementById("loudnorm-opts").hidden,
                i: document.getElementById("opt-loudnorm-i").value, pat: document.getElementById("opt-name-pattern").value, toks: document.querySelectorAll("#name-tokens .tok").length,
                ctpl: !!document.getElementById("ctpl-select"), bgmFile: !!document.getElementById("file-bgm"), thr: document.getElementById("opt-duck-threshold").value,
                ratio: document.getElementById("opt-duck-ratio").value, atk: document.getElementById("opt-duck-attack").value, rel: document.getElementById("opt-duck-release").value,
                precise: document.getElementById("opt-loudnorm-precise").checked, volLabel: document.querySelector('label[for="opt-volume"]').textContent.trim().split(" — ")[0]})""")
            # 5 thẻ: {ten} {preset} {ngay} {phan} {stt} ({stt} của C4 — trước đây 4).
            R.check(d["ctpl"] and d["bgmFile"] and d["toks"] == 5 and d["pat"] == "", "A: thanh Template kênh + ô nhạc nền + 5 thẻ mẫu (mẫu rỗng)", str(d))
            R.check(d["bgm"] == "15" and d["volLabel"] == "Âm lượng radio", "A: âm lượng radio (nhãn mới) + nhạc nền mặc định 15%", str((d["bgm"], d["volLabel"])))
            R.check(not d["duck"] and d["duckHidden"] and d["thr"] == "-26" and d["ratio"] == "6" and d["atk"] == "20" and d["rel"] == "400", "A: ducking tắt, Nâng cao ẩn, tham số mặc định", str(d))
            R.check(d["ln"] and not d["lnHidden"] and d["i"] == "-14" and not d["precise"], "A: loudnorm bật mặc định -14 LUFS (0.9), chính xác tắt", str(d))
            setv("opt-ducking", True)
            R.check(page.evaluate("() => !document.getElementById('duck-opts').hidden"), "A: bật ducking → hiện phần Nâng cao")

            # ------------------------------------------------ B. lưu template
            for k, v in VALS.items():
                setv(k, v)
            for row, val in SEGS:
                page.evaluate("([q, a]) => { const b = document.querySelector(q + ' .seg-btn[' + a.split('=')[0] + '=\"' + a.split('=')[1] + '\"]'); b.click(); }", [row, {"#fit-row": "data-fit=pad", "#txt-position": "data-pos=top", "#split-mode": "data-split=split", "#label-position": "data-lpos=bottom"}[row]])
            page.evaluate("() => document.querySelector('.preset-chip[data-id=\"x_16x9\"]').click()")
            page.set_input_files("#txt-font-upload", FONT)
            page.set_input_files("#wm-logo-file", LOGO)
            snap_a = page.evaluate(SNAP, IDS)
            R.check(snap_a["opt-volume"] == "130" and snap_a["__fit"] == "pad" and snap_a["__presets"] == ["x_16x9"] and snap_a["__split"] == "split" and snap_a["__lpos"] == "bottom" and snap_a["__txt"] == "top", "B: đặt được ~65 tuỳ chọn + khung/preset/chia phần", str((snap_a["__fit"], snap_a["__presets"], snap_a["__split"], snap_a["__lpos"])))
            page.wait_for_function("() => { const s = localStorage.getItem('rvm-settings'); return s && JSON.parse(s)['opt-name-pattern'] === '{ten}_{ngay}'; }", timeout=10000)
            ls = page.evaluate("() => JSON.parse(localStorage.getItem('rvm-settings'))")
            R.check(ls.get("opt-bgm-volume") == "35" and ls.get("opt-ducking") is True and ls.get("opt-name-pattern") == "{ten}_{ngay}" and ls.get("opt-loudnorm-i") == "-16", "B: tuỳ chọn C2 nằm trong rvm-settings", str({k: ls.get(k) for k in ("opt-bgm-volume", "opt-ducking", "opt-name-pattern")}))
            ANSWER["prompt"] = "Kênh C2 UI"
            page.click("#btn-ctpl-save")
            wait_toast("Đã lưu template mới")
            lst = templates()
            t = next((x for x in lst if x["slug"] == "kenh-c2-ui"), None)
            R.check(t is not None and t["name"] == "Kênh C2 UI" and t["has_logo"] and t["has_font"], "B: server lưu template kèm logo + font", str(lst))

            # ------------------------------------------------ C. tải lại + áp dụng
            page.reload()
            page.wait_for_selector("#btn-export")
            if page.get_attribute("html", "data-mode") != "advanced":
                page.click("#auto-mode [data-mode='advanced']")
            page.wait_for_function("document.getElementById('ctpl-select').options.length > 1")
            page.click("#btn-reset-settings")
            wait_toast("Đã đặt lại mọi tuỳ chọn")
            R.check(page.evaluate("() => document.getElementById('opt-volume').value") == "100" and page.evaluate("() => document.getElementById('opt-bgm-volume').value") == "15", "C: đặt lại mặc định về 100% / 15%")
            page.select_option("#ctpl-select", "kenh-c2-ui")
            wait_toast("Đã áp dụng template")
            page.wait_for_function("() => document.getElementById('wm-logo-badge').textContent.includes('logo của template')")
            snap_b = page.evaluate(SNAP, IDS)
            snap_a["opt-fast"] = False  # 0.9.0: quy tắc tự tắt chế độ nhanh khi có lớp chữ
            diff = [k for k in snap_a if snap_a[k] != snap_b.get(k)]
            R.check(not diff, f"C: áp dụng template điền lại đúng {len(snap_a)} ô/trạng thái", str({k: (snap_a[k], snap_b.get(k)) for k in diff}))
            R.check(page.evaluate("() => document.getElementById('txt-font-badge').textContent.includes('font.ttf') && document.getElementById('txt-font-badge').textContent.includes('template')"), "C: badge font từ template hiện")
            R.check(page.evaluate("() => document.getElementById('opt-volume').value") == "130", "C: âm lượng radio 130% theo template")

            # ------------------------------------------------ D. xem trước tên
            page.fill("#opt-name", "Kem chống nắng")
            wait_js("document.getElementById('name-preview').textContent.includes(" + json.dumps(f"Kem-chong-nang_{TODAY}.mp4") + ")")
            R.check(True, "D: xem trước {ten}_{ngay} + bỏ dấu", page.evaluate("() => document.getElementById('name-preview').textContent"))
            page.fill("#opt-name", "")
            wait_js("document.getElementById('name-preview').textContent.includes(" + json.dumps(f"{TODAY}.mp4") + ")")
            R.check(True, "D: tên rỗng + mẫu tuỳ chọn vẫn xem trước (thẻ {ten} rỗng bỏ dấu ngăn)", page.evaluate("() => document.getElementById('name-preview').textContent"))
            setv("opt-name-pattern", "{ten}/{khac}")
            wait_js("document.getElementById('name-preview').textContent.includes('⚠')")
            R.check(True, "D: thẻ lạ → cảnh báo ⚠", page.evaluate("() => document.getElementById('name-preview').textContent"))
            setv("opt-name-pattern", "{ten}_{ngay}")
            page.click("#name-tokens .tok[data-tok='{phan}']")
            R.check(page.evaluate("() => document.getElementById('opt-name-pattern').value") == "{ten}_{ngay}{phan}", "D: bấm thẻ chèn vào mẫu", page.evaluate("() => document.getElementById('opt-name-pattern').value"))
            setv("opt-name-pattern", "{ten}_{ngay}")
            page.fill("#opt-name", "Kem chống nắng")

            # ------------------------------------------------ E. xuất thật
            page.set_input_files("#file-video", BG)
            page.set_input_files("#file-audio", f"{MEDIA}/a6.wav")
            page.set_input_files("#file-bgm", f"{MEDIA}/a2.wav")
            R.check("a2.wav" in page.evaluate("() => document.getElementById('bgm-badge').textContent") and page.evaluate("() => !document.getElementById('btn-bgm-remove').hidden"), "E: badge nhạc nền hiện tên file + nút Gỡ")
            page.wait_for_function("() => !document.getElementById('btn-export').disabled", timeout=90000)
            d = page.evaluate(PILL)
            R.check(d["pill"] == "0 job đang chạy" and not d["on"], "E: trước khi xuất, pill header = \"0 job đang chạy\" (tắt)", str(d))
            with page.expect_response(lambda r: r.url.endswith("/api/jobs") and r.request.method == "POST", timeout=120000) as pi:
                t_click = time.time()
                page.click("#btn-export")
            jid = pi.value.json()["job_id"]
            # Bấm Xuất → pill header phải hiện ≥ 1: /api/queue quét mỗi 1,5 giây
            # (+ thời gian upload) nên máy chậm có thể mất ~2,5 giây — ngưỡng 3 giây.
            dat, mat, d = cho_pill(page, PILL_GE_1, t_click)
            R.check(dat and mat <= 3.0 and d["n"] >= 1 and d["on"],
                   "E: bấm Xuất → trong ~3 giây pill header hiện ≥ 1 job đang chạy (bật)", f"{mat:.2f}s — {d}")
            R.check(d["n"] == d["running"] + d["queued"] and d["n"] == d["rows"],
                   "E: pill khớp thẻ hàng đợi (cùng số với dòng gợi ý + số hàng đang chạy/chờ)", str(d))
            t0 = time.time()
            while time.time() - t0 < 500:
                d = json.loads(api("GET", f"/api/jobs/{jid}")[1])
                if d.get("status") in ("done", "error", "failed", "cancelled"):
                    break
                time.sleep(1)
            R.check(d["status"] == "done" and (not d.get("error") or "ASR không nhận diện" in d["error"]) and not any("không đo được" in n for n in d.get("notes", [])), "E: job done, không lỗi", str((d.get("status"), d.get("error"), d.get("notes"))))
            # Job xong → pill header về 0 theo nhịp cập nhật của thẻ hàng đợi (≤ vài giây).
            page.wait_for_function(f"() => {PILL_BANG_0}", timeout=10000)
            d_pill = page.evaluate(PILL)
            R.check(not d_pill["on"] and d_pill["rows"] == 0, "E: job xong → pill header về \"0 job đang chạy\" (tắt)", str(d_pill))
            ch = next(c for c in d["children"] if c["status"] == "done")
            key = ch.get("key") or ch["preset_id"]
            st, body, h = api("GET", f"/api/jobs/{jid}/download/{urllib.parse.quote(key)}")
            cd = next((v for k, v in h.items() if k.lower() == "content-disposition"), "")
            m = re.search(r"filename\*=UTF-8''([^;]+)", cd) or re.search(r'filename="([^"]+)"', cd)
            fname = urllib.parse.unquote(m.group(1)) if m else ""
            path = f"{OUT}/out.mp4"
            open(path, "wb").write(body)
            info = json.loads(subprocess.check_output(["ffprobe", "-v", "error", "-show_streams", "-of", "json", path]))
            auds = [s for s in info["streams"] if s["codec_type"] == "audio"]
            l = lufs(path)
            R.check(st == 200 and fname == f"Kem-chong-nang_{TODAY}.mp4", "E: file ra đúng tên theo mẫu {ten}_{ngay} + bỏ dấu", fname)
            R.check(len(auds) == 1 and auds[0]["channels"] == 2, "E: 1 stream audio stereo", str([(a["codec_name"], a["channels"]) for a in auds]))
            R.check(abs(l + 16) <= 1.5, "E: loudnorm I=-16 từ template (2 lượt) → ebur128 ≈ -16 LUFS (±1.5)", f"{l:.2f} LUFS")

            # ------------------------------------------------ G. pill header khi bấm Huỷ
            page.wait_for_function("() => !document.getElementById('btn-export').disabled", timeout=90000)
            with page.expect_response(lambda r: r.url.endswith("/api/jobs") and r.request.method == "POST", timeout=120000) as pi:
                t_click = time.time()
                page.click("#btn-export")
            jid2 = pi.value.json()["job_id"]
            dat, mat, d = cho_pill(page, PILL_GE_1, t_click)
            R.check(dat and mat <= 3.0 and d["n"] >= 1, "G: xuất lần nữa → trong ~3 giây pill header hiện ≥ 1", f"{mat:.2f}s — {d['pill']}")
            t_huy = time.time()
            page.click("#btn-cancel")
            dat, mat, d = cho_pill(page, PILL_BANG_0, t_huy)
            trang_thai = json.loads(api("GET", f"/api/jobs/{jid2}")[1]).get("status")
            R.check(dat and mat <= 3.0 and not d["on"] and trang_thai == "cancelled",
                   "G: bấm Huỷ → trong ~3 giây pill header về \"0 job đang chạy\" (tắt), job đã huỷ",
                   f"{mat:.2f}s — {d['pill']}, job={trang_thai}")

            # ------------------------------------------------ F. xuất/nhập JSON, cập nhật, xoá
            with page.expect_download(timeout=20000) as dl:
                page.click("#btn-ctpl-export")
            dl.value.save_as(f"{RUN}/export.json")
            ex = json.load(open(RUN + "/export.json", encoding="utf-8"))
            R.check(ex.get("version") == 1 and ex.get("name") == "Kênh C2 UI" and ex["options"]["output_pattern"] == "{ten}_{ngay}" and ex["options"]["mix"]["loudnorm_i"] == -16 and ex["options"]["audio"]["volume"] == 130,
                   "F: Xuất JSON (version, tên, mẫu, mix, volume)", str(ex)[:160])
            ex["name"], ex["slug"] = "Kênh C2 nhập", "kenh-c2-nhap"
            ex["options"]["audio"]["volume"] = 90
            open(f"{RUN}/import.json", "w", encoding="utf-8").write(json.dumps(ex, ensure_ascii=False))
            page.set_input_files("#file-ctpl-import", f"{RUN}/import.json")
            wait_toast("Đã nhập template")
            wait_js("document.getElementById('opt-volume').value === '90'")
            R.check(any(x["slug"] == "kenh-c2-nhap" for x in templates()) and page.evaluate("() => document.getElementById('opt-volume').value") == "90", "F: Nhập JSON → template mới + áp dụng ngay (volume 90)")
            open(f"{RUN}/bad.json", "w").write('{"name": "Sai", "options": {"presets": [{"id": "khong_co"}]}}')
            page.set_input_files("#file-ctpl-import", f"{RUN}/bad.json")
            wait_toast("Không nhập được template")
            R.check(True, "F: JSON sai (preset lạ) → báo lỗi, không lưu", page.evaluate("() => document.getElementById('toast-root').textContent.slice(-160)"))
            setv("opt-volume", "145")
            page.click("#btn-ctpl-update")
            wait_toast("Đã cập nhật template")
            det = json.loads(api("GET", "/api/templates/kenh-c2-nhap")[1])
            R.check(det["options"]["audio"]["volume"] == 145 and det["name"] == "Kênh C2 nhập", "F: Cập nhật ghi tuỳ chọn hiện tại", str(det["options"]["audio"]))
            page.click("#btn-ctpl-delete")
            wait_toast("Đã xoá template")
            R.check(all(x["slug"] != "kenh-c2-nhap" for x in templates()) and page.evaluate("() => document.getElementById('ctpl-select').value") == "", "F: Xoá → mất khỏi danh sách, dropdown về rỗng")
            # ------------------------------------------------ H. slug template Đ/đ + slug cũ
            ANSWER["prompt"] = "Kênh Radio Đêm"
            page.click("#btn-ctpl-save")
            wait_toast("Đã lưu template mới")
            R.check(any(x["slug"] == "kenh-radio-dem" and x["name"] == "Kênh Radio Đêm" for x in templates()),
                   "H: template \"Kênh Radio Đêm\" → slug kenh-radio-dem (Đ → D, không thành \"-\")", str([x["slug"] for x in templates()]))
            # Template lưu TRƯỚC khi sửa Đ/đ nằm ở thư mục "kenh-radio-em": vẫn đọc
            # được, server không tự đổi tên thư mục.
            cu = f"{DATA}/templates/kenh-radio-em"
            os.makedirs(cu, exist_ok=True)
            shutil.copy(f"{DATA}/templates/kenh-radio-dem/template.json", f"{cu}/template.json")
            st, body_cu, _ = api("GET", "/api/templates/kenh-radio-em")
            d_cu = json.loads(body_cu) if st == 200 else {}
            st_list, body_list, _ = api("GET", "/api/templates")
            d_list = json.loads(body_list)
            R.check(st == 200 and d_cu.get("name") == "Kênh Radio Đêm" and os.path.isdir(cu)
                   and sorted(x["slug"] for x in d_list["templates"] if x["name"] == "Kênh Radio Đêm") == ["kenh-radio-dem", "kenh-radio-em"],
                   "H: slug cũ kenh-radio-em vẫn đọc được + liệt kê, không đổi tên thư mục", f"HTTP {st}, slug={d_cu.get('slug')}")
            api("DELETE", "/api/templates/kenh-radio-dem")
            api("DELETE", "/api/templates/kenh-radio-em")
            # ------------------------------------------------ điện thoại
            page.set_viewport_size({"width": 375, "height": 800})
            page.wait_for_timeout(300)
            sw = page.evaluate("() => [document.documentElement.scrollWidth, window.innerWidth]")
            R.check(sw[0] <= sw[1] + 1, "F: 375px không tràn ngang", str(sw))
            R.check(not errors, "không có lỗi console/pageerror", str(errors[:3]))
            browser.close()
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
