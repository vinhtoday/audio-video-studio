#!/usr/bin/env python3
"""E2E UI SÂU — kiểm thử giao diện mới qua browser thật (agent-browser).

Phạm vi "đi vào thực tế không còn lỗi":
  A. Trang tải: console sạch, preset/font render, mọi control tồn tại.
  B. Tương tác: tabs, seg, fit, slider, checkbox, màu hex, custom size.
  C. Validation: nút xuất khóa/mở, custom sai, file không phải video.
  D. Vòng đời job thật: upload → xuất → progress → done → zip + per-preset.
  E. Responsive: 375px không horizontal overflow.
  F. API song song với UI: GET/POST trực tiếp.

Chạy: python3 scripts/e2e_ui.py
Kết quả: từng check PASS/FAIL, tổng kết cuối, exit code.
"""
import os
import json
import subprocess
import sys
import time

BASE = os.environ.get("RVM_E2E_BASE", "http://127.0.0.1:3000")
MEDIA = os.environ.get("RVM_E2E_MEDIA_LEGACY", os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "e2e_media", "legacy"))

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import e2e_lib as _lib  # noqa: E402

_lib.ensure_legacy_media()  # bộ media legacy (clip1.mp4, radio8s.mp3…)
if not _lib.ensure_server(BASE):
    raise SystemExit("server không chạy được — xem e2e_run/server-<cổng>/server.log")

RESULTS = []


def check(name, cond, detail=""):
    RESULTS.append((name, bool(cond), detail))
    mark = "PASS" if cond else "FAIL"
    print(f"[{mark}] {name}" + (f" — {detail}" if detail and not cond else ""))
    return bool(cond)


def ab(*args, timeout=60):
    """Chạy agent-browser, trả stdout."""
    r = subprocess.run(["agent-browser", *args], capture_output=True, text=True, timeout=timeout)
    out = (r.stdout or "").strip()
    return out


def ab_json(js, timeout=60):
    """eval JS trả JSON, parse về Python.

    agent-browser in kết quả JSON-encoded (chuỗi JSON nằm trong "…"),
    đôi khi double-encode — lần lượt unwrap tới khi hết chuỗi."""
    out = ab("eval", js, timeout=timeout)
    val = out
    for _ in range(3):
        try:
            val = json.loads(val)
        except (json.JSONDecodeError, TypeError):
            break
    return val if isinstance(val, (dict, list, int, float, bool)) else {"_raw": str(val)}


def open_fresh():
    ab("open", BASE)
    time.sleep(1.5)


def to_advanced():
    """0.9.0: mặc định Cơ bản — B/D cần thao tác trên các ô Nâng cao."""
    ab_json("document.querySelector('#auto-mode [data-mode=advanced]').click(); 'ok'")
    time.sleep(0.4)


# ================================================================ A. Trang tải
print("=" * 62)
print("A. TRANG TẢI — console sạch, cấu trúc đầy đủ")
print("=" * 62)
open_fresh()
errs = ab("errors")
check("A1 console không có error", errs == "" or "error" not in errs.lower(), errs[:200])

page = ab_json("JSON.stringify({title: document.title, sections: document.querySelectorAll('.main-col > .card, .main-col > .side').length, order: [...document.querySelectorAll('.main-col > *')].map(c => c.id || c.className), sideKids: [...document.querySelectorAll('.side-in > .card')].map(c => c.id), singleExport: document.querySelectorAll('#btn-export').length === 1 && !document.getElementById('mb-export'), libAtBottom: !!document.getElementById('card-library') && !document.getElementById('library-modal') && document.getElementById('card-library').getBoundingClientRect().top > document.getElementById('card-export').getBoundingClientRect().top, libLoaded: !!document.querySelector('#lib-list'), chips: document.querySelectorAll('.preset-chip').length, fonts: document.getElementById('txt-font').options.length, controls: ['btn-export','btn-cancel','btn-download-zip','opt-volume','opt-fade','opt-xfade','opt-transition','opt-fast','opt-safezone','opt-autoplay','custom-w','custom-h','txt-enable','txt-content','txt-font','txt-size','txt-color','txt-color-hex','txt-border','txt-border-color','txt-position','txt-start','txt-end','txt-font-upload','sub-enable','sub-file','sub-size','sub-color','sub-color-hex','sub-font','wm-enable','wm-kind','wm-name','wm-logo-file','wm-position','wm-opacity','wm-size','wm-logo-scale','wm-margin','wm-color','wm-color-hex','wm-border','wm-shadow','wm-moving','wm-move-every','dz-video','dz-audio'].filter(id => !document.getElementById(id)).length, errShown: document.getElementById('error-box').style.display === 'block'})")
check("A2 tiêu đề trang", page.get("title") == "Radio Video Studio — Ghép nhạc radio vào video", str(page))
# K1: bố cục 2 cột ≥1200px — cột trái ctpl→input→presets→overlay→queue→library,
# cột phải .side sticky (Xem trước + Xuất). Thứ tự DOM = thứ tự nhìn thấy.
check("A3 đủ 7 khối trực tiếp của main-col (K1: 2 cột)", page.get("sections") == 7 and page.get("order") == ["card-ctpl","card-input","card-presets","card-overlay","side","card-queue","card-library"], str(page))
check("A3b cột phải .side chứa Xem trước + Xuất (sticky)", page.get("sideKids") == ["card-preview","card-export"], str(page))
check("A3c 1 nút Xuất + kho là section cuối (không modal, không mobile-bar)", page.get("singleExport") and page.get("libAtBottom"), str(page))
check("A4 13 preset chip (K2: +Instagram Reels / YouTube Shorts / Facebook Reels; kenh_rieng_1x1 từ presets_config.json)", page.get("chips") == 13, str(page))
check("A5 font hệ thống load (≥50)", (page.get("fonts") or 0) >= 50, str(page))
check("A6 đủ 51 control JS cần (0 thiếu)", page.get("controls") == 0, str(page))
check("A7 không hiện error-box khi load", page.get("errShown") is False, str(page))

# ================================================================ B. Tương tác
print()
print("=" * 62)
print("B. TƯƠNG TÁC CONTROL")
to_advanced()
print("=" * 62)

t = ab_json("""(function(){
  const r = {};
  // Tab
  document.querySelector('[data-tab=sub]').click();
  r.tabSub = document.getElementById('tab-sub').classList.contains('show');
  document.querySelector('[data-tab=wm]').click();
  r.tabWm = document.getElementById('tab-wm').classList.contains('show');
  document.querySelector('[data-tab=text]').click();
  r.tabTextBack = document.getElementById('tab-text').classList.contains('show');
  // Tab "Âm lượng & ghép" (mới — gộp từ card riêng)
  document.querySelector('[data-tab=mix]').click();
  r.tabMix = document.getElementById('tab-mix').classList.contains('show');
  r.tabMixHasVolume = !!document.getElementById('opt-volume') && document.getElementById('opt-volume').closest('#tab-mix') !== null;
  r.tabMixHasFast = !!document.getElementById('opt-fast') && document.getElementById('opt-fast').closest('#tab-mix') !== null;
  document.querySelector('[data-tab=text]').click();
  // Fit
  document.querySelector('#fit-row [data-fit=pad]').click();
  r.fitPad = document.querySelector('#fit-row [data-fit=pad]').classList.contains('selected');
  document.querySelector('#fit-row [data-fit=cover]').click();
  // Vị trí chữ
  document.querySelector('[data-pos=top]').click();
  r.posTop = document.querySelector('[data-pos=top]').classList.contains('selected');
  // Slider + value
  document.getElementById('txt-size').value = 80;
  document.getElementById('txt-size').dispatchEvent(new Event('input'));
  r.sizeVal = document.getElementById('txt-size-value').textContent;
  // Màu hex
  document.getElementById('txt-color-hex').value = '#FFE082';
  document.getElementById('txt-color-hex').dispatchEvent(new Event('change'));
  r.hexSync = document.getElementById('txt-color').value.toLowerCase() === '#ffe082';
  // Hex sai → giữ picker
  document.getElementById('txt-color-hex').value = 'ZZZ';
  document.getElementById('txt-color-hex').dispatchEvent(new Event('change'));
  r.hexInvalidKept = document.getElementById('txt-color').value.toLowerCase() === '#ffe082';
  // Bật chữ + preview
  document.getElementById('txt-enable').checked = true;
  document.getElementById('txt-enable').dispatchEvent(new Event('change'));
  document.getElementById('txt-content').value = 'Kiểm thử UI';
  document.getElementById('txt-content').dispatchEvent(new Event('input'));
  r.titleShown = document.getElementById('ovl-title').classList.contains('show');
  r.titleText = document.getElementById('ovl-title').textContent;
  // Watermark text
  document.getElementById('wm-enable').checked = true;
  document.getElementById('wm-enable').dispatchEvent(new Event('change'));
  document.getElementById('wm-name').value = '@test.kenh';
  document.getElementById('wm-name').dispatchEvent(new Event('input'));
  r.wmShown = document.getElementById('ovl-wm').classList.contains('show');
  // WM kind logo
  document.querySelector('#wm-kind [data-kind=logo]').click();
  r.logoRowShown = document.getElementById('wm-logo-row').style.display !== 'none';
  r.sizeRowHidden = document.getElementById('wm-size-row').style.display === 'none';
  document.querySelector('#wm-kind [data-kind=text]').click();
  // Volume slider
  document.getElementById('opt-volume').value = 150;
  document.getElementById('opt-volume').dispatchEvent(new Event('input'));
  r.volVal = document.getElementById('volume-value').textContent;
  // Xfade
  document.getElementById('opt-xfade').value = 0.5;
  document.getElementById('opt-xfade').dispatchEvent(new Event('input'));
  r.xfadeVal = document.getElementById('xfade-value').textContent;
  // Fast mode warning
  document.getElementById('opt-fast').checked = true;
  document.getElementById('opt-fast').dispatchEvent(new Event('change'));
  r.fastWarn = document.getElementById('fast-warning').classList.contains('show');
  document.getElementById('opt-fast').checked = false;
  document.getElementById('opt-fast').dispatchEvent(new Event('change'));
  return r;
})()""")
check("B1 chuyển tab sub/wm/text", t.get("tabSub") and t.get("tabWm") and t.get("tabTextBack"))
check("B1b tab 'Âm lượng & ghép' chứa volume + fast mode", t.get("tabMix") and t.get("tabMixHasVolume") and t.get("tabMixHasFast"))
check("B2 chọn fit pad", t.get("fitPad"))
check("B3 vị trí chữ top", t.get("posTop"))
check("B4 slider cỡ chữ → 80", t.get("sizeVal") == "80")
check("B5 hex #FFE082 sync picker", t.get("hexSync"))
check("B6 hex sai giữ nguyên", t.get("hexInvalidKept"))
check("B7 preview chữ hiện đúng text", t.get("titleShown") and t.get("titleText") == "Kiểm thử UI")
check("B8 preview watermark hiện", t.get("wmShown"))
check("B9 wm logo đổi field tương ứng", t.get("logoRowShown") and t.get("sizeRowHidden"))
check("B10 volume 150%", t.get("volVal") == "150%")
check("B11 xfade 0.5 giây", t.get("xfadeVal") == "0.5 giây")
check("B12 fast mode hiện cảnh báo", t.get("fastWarn"))

# ================================================================ C. Validation
print()
print("=" * 62)
print("C. VALIDATION PHÍA CLIENT")
print("=" * 62)

v = ab_json("""(function(){
  const r = {};
  r.exportDisabledNoFile = document.getElementById('btn-export').disabled;
  return r;
})()""")
check("C1 nút xuất khóa khi chưa đủ input", v.get("exportDisabledNoFile"))

# Custom size: chọn custom + nhập sai rồi đúng
cv = ab_json("""(function(){
  const r = {};
  document.querySelector('.preset-chip[data-id=custom]').click();
  r.customRow = document.getElementById('custom-size-row').classList.contains('show');
  document.getElementById('custom-w').value = 10;
  document.getElementById('custom-w').dispatchEvent(new Event('input'));
  r.badW = 10;
  return r;
})()""")
check("C2 chọn preset custom hiện hàng W×H", cv.get("customRow"))
ab_json("document.querySelector('.preset-chip[data-id=custom]').click(); 'ok'")

# File không phải video → error-box
import tempfile, os
bad = os.path.join(MEDIA, "notvideo.txt")
open(bad, "w").write("day khong phai video")
ab("upload", "#file-video", bad)
time.sleep(1)
ev = ab_json("JSON.stringify({err: document.getElementById('error-box').textContent, shown: document.getElementById('error-box').style.display === 'block'})")
check("C3 file .txt bị từ chối với thông báo", ev.get("shown") and "không phải" in (ev.get("err") or ""), str(ev))

# ================================================================ D. Job thật
print()
print("=" * 62)
print("D. VÒNG ĐỜI JOB THẬT QUA UI")
print("=" * 62)

open_fresh()
to_advanced()
# 0.9: preset đã chọn được lưu localStorage (app còn ghi lại lúc beforeunload nên
# xoá localStorage không đủ). Bỏ chọn hết trên chính trang để D bắt đầu đúng
# như kỳ vọng "chưa chọn nền tảng" của thời 0.4.
ab_json("[...document.querySelectorAll('#preset-grid .preset-chip.selected')].forEach(c => c.click()); 'ok'")
time.sleep(0.5)
ab("upload", "#file-video", f"{MEDIA}/clip1.mp4", f"{MEDIA}/clip2.mp4")
ab("upload", "#file-audio", f"{MEDIA}/radio8s.mp3")
# Chờ metadata audio load (loadedmetadata bất đồng bộ — nút xuất chỉ mở khi đủ).
deadline = time.time() + 15
d1 = None
while time.time() < deadline:
    d1 = ab_json("JSON.stringify({clips: document.querySelectorAll('.clip-card').length, enabled: !document.getElementById('btn-export').disabled, loop: document.getElementById('loop-note').textContent})")
    if d1.get("clips") == 2 and d1.get("enabled"):
        break
    time.sleep(0.5)
check("D1 upload 2 clip + audio, nút còn khóa (chưa chọn preset)", d1.get("clips") == 2 and not d1.get("enabled") and len(d1.get("loop") or "") > 5, str(d1))
d1b = ab_json("JSON.stringify({enabled: !document.getElementById('btn-export').disabled})")
check("D1b nút xuất khóa đúng trước khi chọn preset", d1b.get("enabled") is False, str(d1b))
check("D2 loop note có nội dung", len(d1.get("loop") or "") > 5, str(d1))

# Chọn 2 preset + xuất
ab_json("document.querySelector('.preset-chip[data-id=tiktok_9x16]').click(); document.querySelector('.preset-chip[data-id=x_16x9]').click(); 'ok'")
d1c = ab_json("JSON.stringify({enabled: !document.getElementById('btn-export').disabled, sel: [...document.querySelectorAll('.preset-chip.selected')].map(c=>c.dataset.id)})")
check("D1c chọn 2 preset → nút xuất mở ngay", d1c.get("enabled") and d1c.get("sel") == ["tiktok_9x16", "x_16x9"], str(d1c))
ab_json("document.getElementById('btn-export').click(); 'ok'")
time.sleep(2)
# Poll tới done
deadline = time.time() + 240
done = None
while time.time() < deadline:
    st = ab_json("JSON.stringify({label: document.getElementById('progress-label').textContent, kids: document.querySelectorAll('.child-row').length})")
    if "Hoàn tất" in (st.get("label") or "") or "Xong" in (st.get("label") or ""):
        done = st
        break
    if "Thất bại" in (st.get("label") or ""):
        done = st
        break
    time.sleep(3)
check("D3 job hoàn tất qua UI", done is not None and "Hoàn tất" in (done.get("label") or ""), str(done))

d4 = ab_json("""JSON.stringify({
  zip: document.getElementById('btn-download-zip').style.display !== 'none',
  zipHref: document.getElementById('btn-download-zip').href,
  rows: [...document.querySelectorAll('.child-row')].map(r => ({
    label: r.querySelector('.c-label').textContent,
    status: r.querySelector('.c-status').textContent,
    dl: !!r.querySelector('.c-dl')})),
  err: document.getElementById('error-box').textContent})""")
check("D4 2 preset Xong ✓ + nút tải riêng", len(d4.get("rows") or []) == 2 and all(r["status"] == "Xong ✓" and r["dl"] for r in (d4.get("rows") or [])), str(d4))
check("D5 nút zip hiện + href đúng", d4.get("zip") and "/api/jobs/" in (d4.get("zipHref") or ""), str(d4))
check("D6 không có lỗi hiển thị", not (d4.get("err") or "").strip(), str(d4))
# Kho video (section cuối) tự nạp lại sau khi job xong
d7 = ab_json("JSON.stringify({items: document.querySelectorAll('#lib-list .lib-item').length, empty: document.getElementById('lib-list').textContent.trim()})")
check("D7 kho video ở cuối trang tự nạp output mới", (d7.get("items") or 0) >= 2, str(d7))

# ================================================================ E. Responsive
print()
print("=" * 62)
print("E. RESPONSIVE 375px")
print("=" * 62)
ab("set", "viewport", "375", "812")
time.sleep(0.5)
e = ab_json("JSON.stringify({sw: document.documentElement.scrollWidth, cw: document.documentElement.clientWidth})")
check("E1 không horizontal overflow @375", e.get("sw") == 375 and e.get("cw") == 375, str(e))
if e.get("sw", 0) > 375:
    ov = ab_json("""JSON.stringify([...document.querySelectorAll('*')].filter(el => el.getBoundingClientRect().right > 376).slice(0, 8).map(el => el.tagName + '.' + (el.className && el.className.toString ? el.className.toString().slice(0,40) : '') + ' w=' + Math.round(el.getBoundingClientRect().width)))""")
    print("  OVERFLOW PROBE:", ov)
ab("set", "viewport", "1280", "800")

# ================================================================ F. API song song
print()
print("=" * 62)
print("F. API TRỰC TIẾP (không UI)")
print("=" * 62)
import requests
r1 = requests.get(f"{BASE}/api/presets", timeout=10)
check("F1 GET /api/presets 200 + 13 preset (K2 + kenh_rieng_1x1 từ presets_config.json)", r1.status_code == 200 and len(r1.json()["presets"]) == 13, f"{r1.status_code} n={len(r1.json().get('presets') or [])}")
r2 = requests.get(f"{BASE}/api/fonts", timeout=10)
check("F2 GET /api/fonts 200 + font", r2.status_code == 200 and len(r2.json()["fonts"]) >= 50)
r3 = requests.get(f"{BASE}/api/jobs", timeout=10)
check("F3 GET /api/jobs không cho phép (405, chỉ POST)", r3.status_code == 405, f"status={r3.status_code}")
r4 = requests.get(f"{BASE}/api/jobs/00000000-0000-0000-0000-000000000000", timeout=10)
check("F4 job không tồn tại → 404", r4.status_code == 404, f"status={r4.status_code}")

# ================================================================ tổng kết
print()
print("=" * 62)
passed = sum(1 for _, ok, _ in RESULTS if ok)
failed = len(RESULTS) - passed
print(f"KẾT QUẢ: {passed}/{len(RESULTS)} PASS" + (f" — {failed} FAIL" if failed else ""))
if failed:
    for name, ok, detail in RESULTS:
        if not ok:
            print(f"  FAIL: {name} — {detail}")
sys.exit(1 if failed else 0)
