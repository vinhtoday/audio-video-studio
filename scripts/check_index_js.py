#!/usr/bin/env python3
"""Kiểm các khối <script> nội tuyến của static/index.html bằng `node`:
1. cú pháp từng khối (`node --check`);
2. kiểm đơn vị các hàm JS thuần (trích nguồn hàm từ index.html rồi chạy thật).
Dùng: python3 scripts/check_index_js.py [đường_dẫn_index.html]"""
import json
import pathlib
import re
import subprocess
import sys

src = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else str(pathlib.Path(__file__).resolve().parent.parent / "static" / "index.html")).read_text(encoding="utf-8")
outdir = pathlib.Path(__file__).resolve().parent.parent / "e2e_run" / "js_check"
outdir.mkdir(parents=True, exist_ok=True)

# Hàm thuần cần kiểm: tên hàm → [(đầu vào, kết quả mong đợi)]. Mỗi trường hợp
# được chạy thêm một lần với đầu vào ở dạng NFD (tách dấu) và phải ra cùng kết
# quả — tên dán từ macOS có thể ở dạng NFD.
UNIT = {
    # Đ/đ (U+0110/U+0111) không tách được bằng NFD: phải đổi tay thành D/d,
    # nếu không "Kênh Radio Đêm" thành "kenh-radio-em", "Đài Phát Thanh" thành
    # "ai-phat-than".
    "sanitizeSlugCtpl": [
        ("Kênh Radio Đêm", "kenh-radio-dem"),
        ("Đài Phát Thanh", "dai-phat-thanh"),
        ("Kênh TikTok Shop", "kenh-tiktok-shop"),
        ("Đại lý @ #1!", "dai-ly-1"),
        ("../../etc/passwd", "etc-passwd"),
        ("", "template"),
    ],
}

HARNESS = r"""
const fn = %s;
const cases = JSON.parse(process.argv[2]);
let bad = 0;
for (const [input, want] of cases) {
  for (const [tag, s] of [["NFC", input], ["NFD", input.normalize("NFD")]]) {
    const got = fn(s);
    if (got !== want) { bad++; console.log(`  ✗ ${fn.name}(${JSON.stringify(s)}) [${tag}] = ${got} (mong ${want})`); }
    else console.log(`  ✓ ${fn.name}(${JSON.stringify(s)}) [${tag}] = ${got}`);
  }
}
process.exit(bad ? 1 : 0);
"""


def function_source(name):
    """Nguồn của `function name(…) { … }` viết thụt lề 2 cách trong index.html."""
    start = src.find(f"  function {name}(")
    if start < 0:
        return None
    end = src.find("\n  }\n", start)
    if end < 0:
        return None
    return src[start + 2:end + 4]


blocks = re.findall(r"<script(?![^>]*\bsrc=)[^>]*>(.*?)</script>", src, re.S)
ok = True
for i, body in enumerate(blocks):
    p = outdir / f"block_{i}.js"
    p.write_text(body, encoding="utf-8")
    r = subprocess.run(["node", "--check", str(p)], capture_output=True, text=True)
    status = "OK" if r.returncode == 0 else "LỖI"
    ok &= r.returncode == 0
    print(f"khối {i}: {len(body.splitlines())} dòng — {status}")
    if r.returncode != 0:
        print(r.stderr)
print(f"=== {len(blocks)} khối script: {'OK' if ok else 'CÓ LỖI'} ===")

unit_ok = True
for name, cases in UNIT.items():
    code = function_source(name)
    if code is None:
        print(f"✗ không trích được hàm {name}() từ index.html")
        unit_ok = False
        continue
    p = outdir / f"unit_{name}.js"
    p.write_text(code + (HARNESS % name), encoding="utf-8")
    r = subprocess.run(["node", str(p), json.dumps(cases, ensure_ascii=False)], capture_output=True, text=True, encoding="utf-8")
    print(r.stdout, end="")
    if r.returncode != 0:
        print(r.stderr)
        unit_ok = False
print(f"=== kiểm đơn vị {len(UNIT)} hàm: {'OK' if unit_ok else 'CÓ LỖI'} ===")
sys.exit(0 if ok and unit_ok else 1)
