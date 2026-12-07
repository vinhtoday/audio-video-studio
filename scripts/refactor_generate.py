#!/usr/bin/env python3
"""Tái cấu trúc static/index.html (F4) thành static/css/*.css + static/js/*.mjs.

Nguyên tắc KHÔNG đổi hành vi:
- CSS: 4 khối LIÊN TIẾP theo đúng thứ tự gốc (base → layout → components →
  theme); nối 4 file lại == đúng CSS gốc từng ký tự → cascade giữ nguyên.
- JS: giữ NGUYÊN từng dòng code (chỉ thêm tiền tố `export ` cho hàm/hằng cần
  dùng chéo module, và chèn lệnh import ở đầu module). Thứ tự khai báo trong
  module == thứ tự gốc; main.js import theo đúng thứ tự section gốc.
- index.html: giữ nguyên mọi markup/ID/class/aria/thứ tự DOM; thay <style> bằng
  4 thẻ <link> tại đúng vị trí, thay 2 khối <script> inline bằng 2 thẻ
  <script type="module"> cùng vị trí.
"""
import re
import sys
from pathlib import Path

ROOT = Path("/home/z/my-project/radio-video-merger")
HTML = ROOT / "static/index.html"
text = HTML.read_text(encoding="utf-8")
lines = text.split("\n")  # 0-based

# ---- Biên cấu trúc (1-based, đã kiểm bằng tay) ----
STYLE_BEGIN, STYLE_END = 7, 909          # <style>…</style>
MAIN_OPEN, MAIN_CLOSE = 1643, 5851       # <script>…</script> chính
UX_OPEN, UX_CLOSE = 5852, 6121          # <script>…</script> UX
HEAD_END = 6                            # 1..6 = <head> mở
MARKUP_BEGIN, MARKUP_END = 910, 1642    # phần body markup
TAIL_BEGIN = 6122                       # </body></html>

# Module → danh sách khoảng dòng (1-based, inclusive) của script chính.
# Thứ tự các khoảng == thứ tự gốc trong file.
MODULE_RANGES = {
    "api": [(1646, 1795)],
    "ui": [(1796, 1796), (1839, 1920), (3161, 3171), (5801, 5811), (5504, 5565), (5812, 5827)],
    "state": [(1797, 1838), (3172, 3342)],
    "presets": [(1921, 2077), (4035, 4045)],
    "split": [(2078, 2355)],
    "clips": [(2356, 2524), (2883, 3068)],
    "trim": [(2525, 2882)],
    "preview": [(3069, 3160), (3962, 3982), (4046, 4125)],
    "mix": [(3343, 3437), (3983, 4034)],
    "templates": [(3438, 3816)],
    "export": [(3817, 3961), (5566, 5623)],
    "projects": [(4126, 4309)],
    "queue": [(4310, 4388), (4389, 4517)],
    "overlay": [(4518, 4895)],
    "post": [(4896, 5164)],
    "fonts": [(5165, 5503)],
    "library": [(5624, 5800)],
    "main": [(5828, 5849)],
}
# Thứ tự import trong main.js == thứ tự section gốc.
MODULE_ORDER = ["api", "ui", "state", "presets", "split", "clips", "trim", "preview",
                "mix", "templates", "export", "projects", "queue", "overlay", "post",
                "fonts", "library", "main"]
# Lệnh init gọi CHÉO MODULE ở cấp body — dời về main.js (giữ đúng thứ tự
# gốc) vì vòng import khiến module nguồn có thể chưa đánh giá body khi lệnh
# này chạy (TDZ). main.js chạy sau khi mọi module đã xong body.
MOVES = [
    ("preview", "scheduleNamePreview(); // hiện gợi ý mặc định ngay lúc mở trang"),
    ("templates", "loadChannelTemplates();"),
    ("templates", "renderNameTokens();"),
    ("templates", "syncMixControls();"),
    ("overlay", "syncVizControls();"),
    ("overlay", "loadAsrCapabilities();"),
    ("post", "loadCaptionPlatforms();"),
]

MODULE_DESC = {
    "api": "Gọi server: token API (RVM_API_TOKEN), fetch tự gắn header, đổi lỗi chuẩn hoá, tải file qua blob.",
    "ui": "Tiện ích DOM ($, format…), toast, error box, stats, hero, hộp xem video, theme sáng/tối.",
    "state": "Trạng thái ứng dụng (state) + lưu/nạp/đặt lại cấu hình qua localStorage (M3).",
    "presets": "Danh sách preset khung xuất, chọn/bỏ chọn, preset tuỳ chỉnh, lỗi preset.",
    "split": "Chia phần (B2): chế độ cắt/chia, nhãn Phần i/n, điểm cắt kéo tay, dò im lặng.",
    "clips": "Nguồn: drop zones, danh sách audio nhiều file, danh sách clip video.",
    "trim": "Trim audio (B4): dạng sóng, hai tay kéo, nghe thử đoạn.",
    "preview": "Khung xem trước theo preset + xem thử 10 giây (C3) + lựa chọn preset bản xem thử.",
    "mix": "Âm lượng & ghép: nhạc nền/ducking/loudnorm (C2) + chế độ ghép (C4).",
    "templates": "Template kênh (C2): bộ sưu tập, áp, lưu, xoá.",
    "export": "Xuất video: dựng options/FormData, nút xuất, bộ mã hoá (C3).",
    "queue": "Hàng đợi (C4): polling tiến độ, vẽ thẻ job, nút xem/tải/huỷ.",
    "overlay": "Chữ overlay, phụ đề, watermark, ASR engine + bảng cue (F3).",
    "post": "Đăng bài (F4): ảnh bìa, caption/hashtag, ghi công nguồn audio.",
    "fonts": "Thư viện mẫu chữ: vẽ grid chữ theo font, chọn font upload.",
    "projects": "Dự án xuất (p1): polling tiến độ job đang chọn, gộp kết quả nhiều job khi ghép tuần tự.",
    "library": "Kho video cuối trang: danh sách, xem/tải/xoá, dọn dẹp.",
    "main": "Điểm vào: import đúng thứ tự section gốc + gọi init.",
}

DEC = re.compile(r"^  (?:export )?(async )?(?:function\s*\*?\s*(\w+)|const\s+([A-Za-z_$][\w$]*)|let\s+([A-Za-z_$][\w$]*)|var\s+([A-Za-z_$][\w$]*)|class\s+(\w+))")
IDENT = re.compile(r"[A-Za-z_$][\w$]*")

JSDOC = {
    "$": "Lấy phần tử theo id (getElementById).",
    "formatBytes": "Đổi byte thành chuỗi KB/MB/GB dễ đọc.",
    "formatDuration": "Đổi giây thành chuỗi m:ss.",
    "escapeHtml": "Thoát ký tự đặc biệt để chèn HTML an toàn.",
    "toast": "Hiện thông báo ngắn (ok/err/info), có nút hành động tuỳ chọn.",
    "updateStats": "Cập nhật thanh số liệu (clip, thời lượng, audio, preset).",
    "mediaUrl": "URL media khi có token (fetch + blob URL), giữ URL gốc khi không.",
    "bindAuthDownload": "Gắn tải file có token cho phần tử <a>.",
    "snapshotDefaults": "Chụp giá trị mặc định của các control để dùng cho Đặt lại.",
    "restoreSettings": "Khôi phục cấu hình đã lưu trong localStorage vào control.",
    "saveSettings": "Lưu cấu hình hiện tại vào localStorage.",
    "loadPresets": "Tải danh sách preset từ server và vẽ lưới chọn preset.",
    "loadFonts": "Tải danh sách font hệ thống + font upload cho các ô chọn font.",
    "loadEncoders": "Tải danh sách bộ mã hoá video server dò được (GPU/CPU).",
    "loadLibrary": "Nạp danh sách kho video cuối trang.",
    "pollQueue": "Bắt đầu/nạp lại vòng polling hàng đợi.",
    "renderTplGallery": "Vẽ bộ sưu tập template kênh.",
    "renderChildren": "Vẽ thẻ job con (output từng preset) trong thẻ job cha.",
    "mergeMode": "Chế độ ghép hiện tại ('sequential' | theo file nguồn).",
    "syncMergeControls": "Cập nhật nhãn/bảng đặt tên theo chế độ ghép + số file.",
    "canPreview": "Có đủ điều kiện xuất bản xem thử 10 giây?",
    "startPolling": "Chạy vòng polling tiến độ job đang chọn.",
    "canExport": "Có đủ điều kiện bấm nút Xuất video?",
    "buildOptions": "Dựng đối tượng JobOptions đầy đủ để gửi server.",
    "openVideoModal": "Mở hộp xem video với URL stream/download.",
    "paintSlider": "Tô màu phần đã kéo của input[type=range].",
    "normalizeTagsClient": "Chuẩn hoá hashtag: tự thêm #, lọc ký tự lạ, bỏ trùng (không phân biệt hoa thường).",
    "trimCaptionChars": "Cắt chuỗi về tối đa n ký tự tại ranh giới từ, thêm dấu …",
    "collectCredits": "Gom danh sách ghi công đã nhập (theo file audio + BGM).",
    "renderCaptionPreview": "Vẽ xem trước caption theo từng nền tảng kèm đếm ký tự.",
    "renderCreditRows": "Vẽ hàng ghi công theo từng file audio + nhạc nền.",
    "warnCreditsBeforeExport": "Cảnh báo giấy phép (CC-BY thiếu attribution, NC) trước khi xuất — KHÔNG chặn.",
}


def extract(a, b):
    """Lấy các dòng 1-based [a..b] nguyên văn."""
    return lines[a - 1:b]


def main():
    # ---- 0. Kiểm tra biên cấu trúc ----
    assert lines[STYLE_BEGIN - 1].strip() == "<style>", lines[STYLE_BEGIN - 1]
    assert lines[STYLE_END - 1].strip() == "</style>", lines[STYLE_END - 1]
    assert lines[MAIN_OPEN - 1].strip() == "<script>", lines[MAIN_OPEN - 1]
    assert lines[MAIN_CLOSE - 1].strip() == "</script>", lines[MAIN_CLOSE - 1]
    assert lines[UX_OPEN - 1].strip() == "<script>", lines[UX_OPEN - 1]
    assert lines[UX_CLOSE - 1].strip() == "</script>", lines[UX_CLOSE - 1]
    # Bao phủ: các khoảng module phải phủ kín 1646..5849 (trong script chính).
    covered = []
    for rngs in MODULE_RANGES.values():
        covered.extend(rngs)
    covered.sort()
    pos = 1646
    for a, b in covered:
        assert a == pos, f("hở/từ chặp", a, pos)
        pos = b + 1
    assert pos == 5850, ("chưa phủ hết script chính tới 5849", pos)

    # ---- 1. CSS: 4 khối liên tiếp, nối lại == gốc ----
    css_all = lines[STYLE_BEGIN:STYLE_END - 1]  # nội dung giữa <style> và </style>
    css_parts = {
        "base.css": css_all[0:110],            # 8-110: design system + :root + light vars + reset
        "layout.css": css_all[110:209],         # 111-209: hero + shell + cards/sections
        "components.css": css_all[209:590],     # 210-590: mọi thành phần
        "theme.css": css_all[590:901],          # 591-908: toast/stats strip + skin v2 + light
    }
    joined = []
    for name in ["base.css", "layout.css", "components.css", "theme.css"]:
        joined.extend(css_parts[name])
    assert joined == css_all, "CSS tách không nối lại được đúng bản gốc!"
    css_dir = ROOT / "static/css"
    css_dir.mkdir(parents=True, exist_ok=True)
    for name, content in css_parts.items():
        (css_dir / name).write_text("\n".join(content) + "\n", encoding="utf-8")

    # ---- 2. JS: gom nội dung module theo khoảng dòng ----
    modules = {}
    decls = {}  # tên khai báo section-top-level → module
    for mod, rngs in MODULE_RANGES.items():
        body = []
        for a, b in rngs:
            body.extend(extract(a, b))
        # Dời lệnh init chéo module sang main.js (tránh TDZ vòng import).
        moved_here = [t.strip() for m, t in MOVES if m == mod]
        if moved_here:
            body = [ln for ln in body if ln.strip() not in moved_here]
        modules[mod] = body
        for ln in body:
            m = DEC.match(ln)
            if m:
                d = next(g for g in m.groups()[1:] if g)
                decls.setdefault(d, mod)

    # ---- 3. Tính export/import theo dùng chéo module ----
    # usage[mod] = {tên} các định danh khai báo ở module KHÁC mà mod nhắc tới.
    JS_BUILTIN = set("""document window localStorage sessionStorage navigator location
    fetch Request Response Headers URL URLSearchParams Map Set Promise JSON Math Object Array
    Number String Boolean Date RegExp Error TypeError parseInt parseFloat setTimeout
    setInterval clearTimeout clearInterval requestAnimationFrame cancelAnimationFrame
    alert prompt confirm console CustomEvent MutationObserver FileReader Blob File
    Audio AudioContext getComputedStyle matchMedia history performance atob btoa
    isFinite NaN undefined arguments this""".split())
    # main.js chạy cả lệnh init dời từ module → tính usage trước để export đủ.
    main_body_lines = ["  " + m[1] for m in MOVES] + modules["main"]

    usage = {}
    for mod, body in modules.items():
        used = set()
        for ln in body:
            # bỏ .thuộc_tính (giảm false-positive) và bỏ nội dung chuỗi '…'/"…"
            clean = re.sub(r"\.\s*[A-Za-z_$][\w$]*", "", ln)
            clean = re.sub(r"'[^']*'", "''", clean)
            clean = re.sub(r'"[^"]*"', '""', clean)
            used.update(IDENT.findall(clean))
        used -= JS_BUILTIN
        local = set()
        for ln in body:
            m = DEC.match(ln)
            if m:
                local.add(next(g for g in m.groups()[1:] if g))
        usage[mod] = {u for u in used if u in decls and decls[u] != mod}

    # usage của main (body + lệnh dời) — tính riêng vì body main gắn sau.
    main_used = set()
    for ln in main_body_lines:
        clean = re.sub(r"\.\s*[A-Za-z_$][\w$]*", "", ln)
        clean = re.sub(r"'[^']*'", "''", clean)
        clean = re.sub(r'"[^"]*"', '""', clean)
        main_used.update(IDENT.findall(clean))
    main_used -= JS_BUILTIN
    usage["main"] = {u for u in main_used if u in decls and decls[u] != "main"}

    exports = {mod: set() for mod in modules}
    for mod, names in usage.items():
        for n in names:
            exports[decls[n]].add(n)

    # ---- 4. Viết module ----
    js_dir = ROOT / "static/js"
    js_dir.mkdir(parents=True, exist_ok=True)
    total = 0
    for mod in MODULE_ORDER:
        if mod == "main":
            continue
        body = modules[mod][:]
        # Thêm export prefix cho khai báo nằm trong tập export.
        out = []
        for ln in body:
            m = DEC.match(ln)
            if m and next(g for g in m.groups()[1:] if g) in exports[mod]:
                ln = "  export " + ln[2:]
            out.append(ln)
        # Vòng import: hằng arrow `const $ =` không được hoisting qua vòng
        # module (TDZ) → đổi thành khai báo hàm (khởi tạo khi instantiate
        # module) — hành vi gọi hoàn toàn như cũ.
        out = [
            "  export function $(id) { return document.getElementById(id); }"
            if ln.strip() == "export const $ = (id) => document.getElementById(id);"
            else ln
            for ln in out
        ]
        # JSDoc ngắn cho hàm công khai: ưu tiên bản thủ công, không có thì
        # mượn dòng chú thích // gần nhất phía trên (nếu có, bỏ marker mục).
        def doc_for(i, name):
            if name in JSDOC and JSDOC[name]:
                return JSDOC[name]
            for j in range(i - 1, max(-1, i - 6), -1):
                t = out[j].strip()
                if t.startswith("//") and not t.startswith("// ===="):
                    t = t.lstrip("/ ").strip()
                    if t:
                        return t[:110]
                if t and not t.startswith("//"):
                    break
            return None

        withdoc = []
        exp_names = exports[mod]
        for i, ln in enumerate(out):
            m = DEC.match(ln)
            if m:
                d = next(g for g in m.groups()[1:] if g)
                if d in exp_names:
                    prev = out[i - 1].strip() if i > 0 else ""
                    if not prev.startswith("/**"):
                        doc = doc_for(i, d)
                        if doc:
                            withdoc.append("  /** " + doc + " */")
            withdoc.append(ln)
        out = withdoc
        # import theo module nguồn (đúng thứ tự MODULE_ORDER cho ổn định).
        imp_lines = []
        by_src = {}
        for name in sorted(usage[mod]):
            by_src.setdefault(decls[name], []).append(name)
        for src in MODULE_ORDER:
            if src != mod and src in by_src:
                names = ", ".join(by_src[src])
                imp_lines.append(f'import {{ {names} }} from "./{src}.js";')
        header = [f"// {mod}.js — {MODULE_DESC[mod]}", ""]
        head = "\n".join(header + imp_lines) + "\n" if imp_lines else "\n".join(header) + "\n"
        content = head + "\n".join(out) + "\n"
        (js_dir / f"{mod}.js").write_text(content, encoding="utf-8")
        n = content.count("\n")
        total += n
        assert n <= 400, f"module {mod} vượt 400 dòng: {n}"

    # main.js: các lệnh init dời (đúng thứ tự gốc) rồi init gốc; import theo
    # TÊN phần body cần — import cũng kéo module đánh giá đúng thứ tự gốc.
    moved_lines = ["  " + m[1] for m in MOVES]
    by_src = {}
    for name in sorted(main_used):
        if name in decls and decls[name] != "main":
            by_src.setdefault(decls[name], []).append(name)
    main_imports = []
    for src in MODULE_ORDER:
        if src != "main" and src in by_src:
            main_imports.append(f'import {{ {", ".join(by_src[src])} }} from "./{src}.js";')
    main_js = (
        "// main.js — điểm vào: nạp đúng thứ tự section gốc, rồi chạy init"
        "\n// (kể cả lệnh dời từ module để tránh TDZ vòng import).\n"
        + "\n".join(main_imports)
        + "\n\n  // --- init dời từ module, giữ thứ tự gốc ---\n"
        + "\n".join(moved_lines)
        + "\n\n  // --- init gốc (cuối script cũ) ---\n"
        + "\n".join(modules["main"])
        + "\n"
    )
    (js_dir / "main.js").write_text(main_js, encoding="utf-8")
    assert main_js.count("\n") <= 400, "main.js vượt 400 dòng"

    # ux.js: nguyên văn script UX (giữ vỏ IIFE).
    ux_body = lines[UX_OPEN:UX_CLOSE - 1]  # trọn IIFE, trong <script>…</script>
    ux_js = "// ux.js — lớp UX bổ sung (uiverse.io/lucianlabs): chỉ dùng DOM/id/class sẵn có.\n// Hiệu ứng tự tắt khi người dùng chọn prefers-reduced-motion; không đụng luồng xuất.\n" + "\n".join(ux_body) + "\n"
    (js_dir / "ux.js").write_text(ux_js, encoding="utf-8")

    # ---- 5. index.html mới ----
    head = lines[0:HEAD_END]  # 1..6
    links = [
        '<link rel="stylesheet" href="/static/css/base.css">',
        '<link rel="stylesheet" href="/static/css/layout.css">',
        '<link rel="stylesheet" href="/static/css/components.css">',
        '<link rel="stylesheet" href="/static/css/theme.css">',
    ]
    markup = lines[MARKUP_BEGIN - 1:MARKUP_END]
    scripts = [
        '<script type="module" src="/static/js/main.js"></script>',
        '<script type="module" src="/static/js/ux.js"></script>',
    ]
    tail = lines[TAIL_BEGIN - 1:]
    new_html = "\n".join(head + links + markup + scripts + tail)
    HTML.write_text(new_html, encoding="utf-8")

    print("CSS:", {k: len(v) for k, v in css_parts.items()})
    for mod in MODULE_ORDER + ["ux"]:
        p = js_dir / f"{mod}.js"
        print(f"  {p.name}: {p.read_text(encoding='utf-8').count(chr(10))} dòng")
    print("index.html:", new_html.count("\n") + 1, "dòng")
    print("OK")



if __name__ == "__main__":
    main()
