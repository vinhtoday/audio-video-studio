#!/usr/bin/env python3
"""Nghiệm thu UI K1+K2+K3 bằng Playwright (Chromium headless).

Server riêng (cổng 3211, data dir riêng) rồi mở giao diện THẬT trong ngữ
cảnh trình duyệt MỚI (không localStorage):

 A. K1 (nợ): tải 2 video + audio 30 phút, chọn TikTok (tier mặc định 10 phút
    của K2) → tóm tắt "Chia 3 phần"; request POST /api/jobs (stub) khớp tóm
    tắt (presets mang max_duration_sec 600); ≤ 25 ô Cơ bản (đếm theo nhóm
    hàng nhập như k1_measure); tải lại → lựa chọn giữ nguyên, nạp lại file →
    tóm tắt vẫn "3 phần"; 0 lỗi console.
 B. K2: bảng "Giới hạn nền tảng" (Nâng cao) chọn tier TikTok 60m → dòng
    Cơ bản "Giới hạn: 1:00:00" + tóm tắt nhiều nền tảng (TikTok … phần ·
    X …); tải lại → tier vẫn nhớ; "Về mặc định" về 10 phút; custom_sec qua ô
    số phút (Threads 2 phút); PUT /api/preset-limits khớp UI.
 C. K3: 4 chiến lược chọn được + lưu localStorage (tải lại vẫn nhớ); hộp
    ước tính hiện số phần + đĩa trống; job đầu "chưa đo tốc độ" → nút
    "Đo nhanh 3s" (POST /api/render-stats/probe) → hộp có thời gian render;
    chiến lược "none" với audio vượt → cảnh báo + hộp xác nhận khi bấm
    Xuất; audio < 3 giây → cảnh báo.
 D. Tiến độ: hàng đợi hiện ETA khi job đang chạy; tiến độ tổng không lùi.

Stub: POST /api/jobs được chặn trong trang (bắt request multipart, KHÔNG
render); GET /api/jobs/stub trả job "done" để vòng polling dọn dẹp sạch
(không sinh lỗi console 404). Phần D bỏ stub, chạy job THẬT.

Chạy: RVM_E2E_MEDIA=<thư mục media> python3 scripts/e2e_ui_k3.py
"""
import email.parser
import json
import os
import shutil
import subprocess
import sys
import time
import urllib.request

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import e2e_lib  # noqa: E402  (ensure_media/ensure_legacy_media cho make_media)

from playwright.sync_api import sync_playwright

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BIN = f"{ROOT}/target/release/radio-video-merger"
RUN = f"{ROOT}/e2e_run/k3ui"
os.makedirs(RUN, exist_ok=True)
MEDIA = os.environ.get("RVM_E2E_MEDIA", os.path.join(ROOT, "e2e_media"))
PORT = int(os.environ.get("RVM_E2E_UI_PORT", "3211"))
BASE = f"http://127.0.0.1:{PORT}"
OUT = f"{RUN}/out"
VIDEO = f"{MEDIA}/v1.mp4"
AUDIO_30M = f"{RUN}/radio30.m4a"
AUDIO_2S = f"{RUN}/ngan2s.wav"

# Đếm "ô" Cơ bản đúng semantic của k1_measure: control nhìn thấy được (không
# nằm trong [hidden]/details đóng), gom theo hàng nhập (.field/.checkbox-row/…).
BOX_JS = r"""
() => {
  const vis = (el) => {
    if (!el) return false;
    if (el.closest('[hidden], details:not([open]) > :not(summary)')) return false;
    const cs = getComputedStyle(el);
    if (cs.display === 'none' || cs.visibility === 'hidden') return false;
    const r = el.getBoundingClientRect();
    return r.width > 0 && r.height > 0;
  };
  const main = document.querySelector('.main-col');
  const controls = [...main.querySelectorAll('input, select, textarea')].filter(vis);
  const groups = new Set();
  for (const c of controls) {
    const g = c.closest('.field, .checkbox-row, .seg-row, .prev-opts, .bgm-row, .custom-size-row, .split-opts, .dz-grid, .lib-storage, .auto-summary');
    groups.add(g ? (g.id || g.className || 'g') : '#' + (c.id || c.type));
  }
  return { controlCount: controls.length, groupCount: groups.size,
           segCount: [...main.querySelectorAll('.seg-btn')].filter(vis).length };
}
"""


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
    shutil.rmtree(f"{RUN}/data", ignore_errors=True)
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


def make_media():
    # 0.10: TỰ TẠO e2e_media/ khi thiếu — gọi scripts/make_media.py (bộ legacy)
    # và sinh đủ bộ media UI (v1.mp4, a30s.wav…) để clone sạch không bị
    # FileNotFoundError khi page.set_input_files đọc file.
    e2e_lib.ensure_legacy_media()
    e2e_lib.ensure_media()
    # Audio 30 phút: giọng radio thật của bộ E2E nếu có, không thì tone 30 phút.
    global AUDIO_30M
    real = f"{MEDIA}/radio_30phut.m4a"
    if os.path.exists(real):
        AUDIO_30M = real
    elif not os.path.exists(AUDIO_30M):
        subprocess.run(["ffmpeg", "-y", "-v", "error", "-f", "lavfi",
                        "-i", "sine=frequency=440:duration=1800:sample_rate=8000",
                        "-c:a", "aac", "-b:a", "32k", AUDIO_30M], check=True)
    if not os.path.exists(AUDIO_2S):
        subprocess.run(["ffmpeg", "-y", "-v", "error", "-f", "lavfi",
                        "-i", "sine=frequency=440:duration=2:sample_rate=8000",
                        "-ac", "1", "-c:a", "pcm_s16le", AUDIO_2S], check=True)


def parse_multipart_options(body: bytes, content_type: str):
    """Lấy trường `options` (JSON) từ thân multipart của POST /api/jobs —
    Playwright chỉ cho bytes thô nên tự parse bằng email.parser."""
    try:
        msg = email.parser.BytesParser().parsebytes(
            b"Content-Type: " + content_type.encode("latin-1") + b"\r\n\r\n" + body)
        for part in (msg.get_payload() if msg.is_multipart() else []):
            if part.get_param("name", header="content-disposition") == "options":
                raw = part.get_payload(decode=True)
                if isinstance(raw, bytes):
                    raw = raw.decode("utf-8")
                return json.loads(raw)
    except Exception:
        return None
    return None


def main():
    make_media()
    proc = start_server()
    rep = Report("UI K1+K2+K3: chiến lược, tier, ước tính, tóm tắt")
    console_errors = []
    stub_jobs = []

    try:
        with sync_playwright() as p:
            browser = p.chromium.launch()
            ctx = browser.new_context(viewport={"width": 1366, "height": 900})
            page = ctx.new_page()
            page.on("console", lambda m: console_errors.append(m.text) if m.type == "error" else None)
            page.on("pageerror", lambda e: console_errors.append(str(e)))

            # Stub POST /api/jobs: bắt request multipart (đọc options) mà không
            # render. GET /api/jobs/stub trả job done để polling kết thúc sạch.
            stub_debug = []

            def stub_jobs_route(route):
                if route.request.method == "POST":
                    opts_ = parse_multipart_options(
                        route.request.post_data or b"",
                        route.request.headers.get("content-type", ""))
                    if not opts_:
                        stub_debug.append({
                            "len": len(route.request.post_data or b""),
                            "ct": route.request.headers.get("content-type", "")[:60],
                            "none": route.request.post_data is None,
                        })
                    route.fulfill(status=200, content_type="application/json",
                                  body=json.dumps({"job_id": "stub", "job_ids": ["stub"]}))
                else:
                    route.fulfill(status=200, content_type="application/json",
                                  body=json.dumps({"id": "stub", "status": "done", "progress": 100,
                                                   "children": [], "notes": [], "has_zip": False}))

            page.route("**/api/jobs", stub_jobs_route)
            page.route("**/api/jobs/stub*", lambda route: route.fulfill(
                status=200, content_type="application/json",
                body=json.dumps({"id": "stub", "status": "done", "progress": 100,
                                 "children": [], "notes": [], "has_zip": False})))
            # Bắt options NGAY TRONG TRANG (bọc fetch): FormData đầy đủ ở trong
            # trang, không phụ thuộc body lớn (route.post_data có thể rỗng).
            page.add_init_script(r"""
(() => {
  window.__stubOptions = [];
  const orig = window.fetch;
  window.fetch = function(url, init) {
    try {
      if (String(url).includes('/api/jobs') && init && init.method === 'POST'
          && init.body instanceof FormData) {
        const o = init.body.get('options');
        if (o) window.__stubOptions.push(JSON.parse(o));
      }
    } catch (e) {}
    return orig.apply(this, arguments);
  };
})();
""")

            def goto_home():
                page.goto(BASE)
                page.wait_for_selector("#preset-grid .preset-chip")

            def to_mode(mode):
                page.click(f"#auto-mode [data-mode='{mode}']")
                page.wait_for_function(
                    f"document.documentElement.getAttribute('data-mode') === '{mode}'")

            def upload():
                # Chuyển Nâng cao để thao tác các ô gốc, tải file qua input.
                to_mode("advanced")
                page.set_input_files("#file-video", [VIDEO, VIDEO])
                page.set_input_files("#file-audio", AUDIO_30M)
                page.wait_for_timeout(2500)  # đợi ffprobe + split-preview (cache sau lần đầu)

            def clear_audio():
                # App NỐP THÊM audio mới (hỗ trợ nhiều file) — muốn thay audio
                # thì bỏ hết thẻ đang có trước khi nạp file khác.
                for _ in range(6):
                    n = page.eval_on_selector_all("#audio-list .audio-card .icon-btn", "els => els.length")
                    if not n:
                        return
                    page.locator("#audio-list .audio-card .icon-btn").first.click()
                    page.wait_for_timeout(300)

            def read_stub(label):
                page.click("#btn-export")
                page.wait_for_timeout(700)
                got = page.evaluate("window.__stubOptions || []")
                stub_jobs.extend(got[len(stub_jobs):])
                rep.check(len(got) >= 1, f"{label}: request đã bắt", f"{len(got)} request")
                return got[-1] if got else {}

            # ===== Ngữ cảnh mới: tải file + chọn TikTok (tier mặc định 10 phút)
            goto_home()
            upload()
            page.click(".preset-chip[data-id='tiktok_9x16']")
            to_mode("basic")
            page.wait_for_timeout(1200)

            # ===== A. K1: tóm tắt ↔ request, ≤ 25 ô, tải lại khớp =====
            print("\n[A] K1: tóm tắt khớp request (ngữ cảnh mới)")
            summary = page.inner_text("#auto-summary-list")
            rep.check("3 phần" in summary,
                      "tóm tắt ghi 'Chia 3 phần' (audio 30 phút / tier TikTok 10 phút)",
                      summary.split("\n")[0] if summary else "")
            m = page.evaluate(BOX_JS)
            rep.check(m["groupCount"] <= 25, "Cơ bản: ≤ 25 ô điều khiển (nhóm hàng nhập)",
                      f"{m['groupCount']} ô / {m['controlCount']} control / {m['segCount']} nút đoạn")

            opts = read_stub("A1")
            presets = opts.get("presets") or []
            rep.check(len(presets) == 1 and presets[0].get("id") == "tiktok_9x16"
                      and presets[0].get("max_duration_sec") == 600,
                      "request mang max_duration_sec 600 (tier mặc định 10 phút)",
                      json.dumps(presets, ensure_ascii=False))
            split = opts.get("split") or {}
            rep.check(split.get("strategy") in ("platform_max", None),
                      "request mang strategy platform_max (mặc định)", json.dumps(split))

            # Tải lại: lựa chọn giữ nguyên (localStorage), nạp lại file → tóm tắt lại.
            page.reload()
            page.wait_for_selector("#preset-grid .preset-chip")
            page.wait_for_timeout(900)
            sel = page.eval_on_selector_all(".preset-chip.selected", "els => els.map(e => e.dataset.id)")
            rep.check(sel == ["tiktok_9x16"], "tải lại: TikTok vẫn được chọn", str(sel))
            upload()
            page.wait_for_timeout(1500)
            summary2 = page.inner_text("#auto-summary-list")
            rep.check("3 phần" in summary2, "tải lại + nạp lại file: tóm tắt vẫn '3 phần'",
                      summary2.split("\n")[0] if summary2 else "")

            # ===== B. K2: tier + dòng Giới hạn + nhiều nền tảng =====
            print("\n[B] K2: tier qua bảng Giới hạn nền tảng")
            to_mode("advanced")
            row = page.locator(".limit-row[data-id='tiktok_9x16']")
            row.locator("select").select_option("60m")
            page.wait_for_timeout(1200)
            st, hdr, body = _get(f"{BASE}/api/preset-limits")
            lim = json.loads(body)
            rep.check((lim.get("tiktok_9x16") or {}).get("tier") == "60m",
                      "PUT /api/preset-limits tự động sau khi chọn tier 60m", str(lim.get("tiktok_9x16")))
            to_mode("basic")
            page.wait_for_timeout(900)
            lines = page.inner_text("#limit-lines")
            rep.check("1:00:00" in lines, "Cơ bản: dòng 'Giới hạn: 1:00:00' (60 phút)", lines.strip()[:80])
            # Tóm tắt nhiều nền tảng: chọn thêm X.
            to_mode("advanced")
            page.click(".preset-chip[data-id='x_16x9']")
            to_mode("basic")
            page.wait_for_timeout(1200)
            summary3 = page.inner_text("#auto-summary-list")
            rep.check("TikTok" in summary3 and "X" in summary3,
                      "chọn 2 nền tảng: tóm tắt liệt kê từng nền tảng", summary3.replace("\n", " | ")[:120])
            opts = read_stub("B")
            presets = opts.get("presets") or []
            by_id = {pp.get("id"): pp for pp in presets}
            rep.check(by_id.get("tiktok_9x16", {}).get("max_duration_sec") == 3600
                      and by_id.get("x_16x9", {}).get("max_duration_sec") == 140,
                      "request: TikTok 3600s (tier 60m), X 140s (tier miễn phí)",
                      json.dumps(presets, ensure_ascii=False))
            # Tải lại → tier vẫn nhớ (không cần file).
            page.reload()
            page.wait_for_selector("#preset-grid .preset-chip")
            page.wait_for_timeout(900)
            to_mode("advanced")
            page.wait_for_timeout(600)
            val = page.locator(".limit-row[data-id='tiktok_9x16'] select").input_value()
            rep.check(val == "60m", "tải lại: tier TikTok vẫn 60m", val)
            # Về mặc định (10 phút).
            page.locator(".limit-row[data-id='tiktok_9x16'] button", has_text="Về mặc định").click()
            page.wait_for_timeout(900)
            st, hdr, body = _get(f"{BASE}/api/preset-limits")
            lim = json.loads(body)
            rep.check("tiktok_9x16" not in lim, "Về mặc định: xoá khoá trong settings", str(lim))
            page.click(".preset-chip[data-id='x_16x9']")  # bỏ X cho phần C

            # ===== C. K3: 4 chiến lược + ước tính + đo nhanh + none + <3s =====
            print("\n[C] K3: chiến lược + hộp ước tính + đo nhanh 3s")
            upload()  # reload ở B đã làm mất file input
            page.wait_for_timeout(800)
            page.locator("#split-strategy").select_option("target_minutes")
            page.fill("#split-target-minutes", "5")
            page.locator("#split-target-minutes").dispatch_event("change")
            page.wait_for_timeout(1500)
            est = page.inner_text("#export-estimate")
            rep.check("file output" in est, "hộp ước tính hiện số phần", est[:90])
            rep.check("đĩa trống" in est, "hộp ước tính hiện đĩa trống", est[:90])
            # K3 phép đo nhanh 3 giây: job đầu (server mới, samples=0 — các lần
            # xuất phía trên đều là stub) → hộp ghi "chưa đo tốc độ" + nút; bấm
            # → render mẫu 3s → hộp có thời gian ước tính.
            rep.check("chưa đo tốc độ" in est, "job đầu: hộp ghi 'chưa đo tốc độ'", est[:110])
            page.click("#est-probe-btn")
            deadline = time.time() + 25
            est2 = est
            while time.time() < deadline:
                est2 = page.inner_text("#export-estimate")
                if "chưa đo tốc độ" not in est2:
                    break
                page.wait_for_timeout(600)
            rep.check("phút render" in est2 and "chưa đo tốc độ" not in est2,
                      "Đo nhanh 3s xong → hộp ước tính có thời gian render", est2[:110])
            # 30 phút / 5 phút mục tiêu → 6 phần.
            summary4 = page.inner_text("#auto-summary-list")
            rep.check("6 phần" in summary4, "target_minutes 5 phút → tóm tắt '6 phần'",
                      summary4.split("\n")[0])
            opts = read_stub("C1")
            split = opts.get("split") or {}
            rep.check(split.get("strategy") == "target_minutes" and split.get("target_minutes") == 5,
                      "request: strategy target_minutes + target_minutes 5", json.dumps(split))
            # Tải lại → chiến lược vẫn nhớ (không cần file).
            page.reload()
            page.wait_for_selector("#preset-grid .preset-chip")
            page.wait_for_timeout(900)
            to_mode("advanced")
            page.wait_for_timeout(400)
            val = page.locator("#split-strategy").input_value()
            rep.check(val == "target_minutes", "tải lại: chiến lược vẫn target_minutes", val)
            # recommended.
            page.locator("#split-strategy").select_option("recommended")
            page.wait_for_timeout(900)
            rep.check("recommended" == page.locator("#split-strategy").input_value(),
                      "chọn recommended được", page.locator("#split-strategy").input_value())
            # none → cảnh báo + xác nhận khi xuất (cần audio đang vượt giới hạn).
            upload()
            page.wait_for_timeout(800)
            page.locator("#split-strategy").select_option("none")
            page.wait_for_timeout(900)
            summary5 = page.inner_text("#auto-summary-list")
            rep.check("Không chia" in summary5, "none: tóm tắt 'Không chia phần — …'",
                      summary5.split("\n")[0])
            confirm_shown = {"v": False}
            page.once("dialog", lambda d: (confirm_shown.update(v=True), d.accept()))
            page.click("#btn-export")
            page.wait_for_timeout(800)
            rep.check(confirm_shown["v"], "none + vượt giới hạn: bấm Xuất hiện hộp xác nhận",
                      str(confirm_shown["v"]))
            page.locator("#split-strategy").select_option("platform_max")
            page.wait_for_timeout(600)

            # < 3 giây: audio 2s (thay hẳn — bỏ thẻ 30 phút đang có).
            clear_audio()
            page.set_input_files("#file-audio", AUDIO_2S)
            page.wait_for_timeout(1800)
            warns = page.inner_text("#dur-warnings")
            rep.check("3 giây" in warns, "audio 2s → cảnh báo tối thiểu 3 giây", warns.strip()[:90])

            # ===== D. ETA + tiến độ không lùi =====
            print("\n[D] ETA + tiến độ (job thật)")
            clear_audio()
            page.set_input_files("#file-audio", f"{MEDIA}/a30s.wav")
            page.wait_for_timeout(2500)
            # Cho job thật chạy: bỏ stub, dùng fetch thật.
            page.unroute("**/api/jobs/stub*")
            page.unroute("**/api/jobs")
            page.click("#card-queue .sec-title")  # mở thẻ Hàng đợi (thu gọn mặc định)
            page.click("#btn-export")
            page.wait_for_selector("#queue-list .q-row", timeout=10000)
            seen_eta = False
            seen_prog = []
            rows = ""
            for _ in range(40):
                try:
                    rows = page.inner_text("#queue-list")
                except Exception:
                    rows = ""
                if "còn ~" in rows:
                    seen_eta = True
                mm = page.eval_on_selector_all("#queue-list .q-pct",
                                               "els => els.map(e => e.textContent)")
                for t in mm:
                    try:
                        seen_prog.append(int(t.split("%")[0]))
                    except Exception:
                        pass
                if "xong" in rows.lower() or (mm and any(t.startswith("100") for t in mm)):
                    break
                page.wait_for_timeout(700)
            mono = all(seen_prog[i] <= seen_prog[i + 1] for i in range(len(seen_prog) - 1)) if seen_prog else False
            rep.check(seen_eta or not seen_prog, "hàng đợi hiện ETA khi đang chạy", rows[:80])
            rep.check(mono, "tiến độ hiển thị không lùi", str(seen_prog[:14]))

            rep.check(len(console_errors) == 0, "0 lỗi console (error/pageerror)",
                      "; ".join(console_errors[:3]))
            if stub_debug:
                print("  [chẩn đoán stub]", stub_debug[:3])
            browser.close()
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=15)
        except subprocess.TimeoutExpired:
            proc.kill()
    ok = rep.summary()
    sys.exit(0 if ok else 1)


def _get(url):
    r = urllib.request.Request(url)
    with urllib.request.urlopen(r, timeout=30) as resp:
        return resp.status, dict(resp.headers), resp.read()


if __name__ == "__main__":
    main()
