#!/usr/bin/env python3
"""Kiểm JavaScript của giao diện (sau khi tách module) bằng `node`:
1. cú pháp từng module ES trong `static/js/` (`node --check`, qua bản .mjs);
2. kiểm đơn vị các hàm JS thuần (trích nguồn hàm từ module rồi chạy thật).
Dùng: python3 scripts/check_index_js.py [thư_mục_static]"""
import json
import pathlib
import re
import subprocess
import sys

static = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else str(pathlib.Path(__file__).resolve().parent.parent / "static"))
js_dir = static / "js"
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
    # 0.8: backend dùng GB = 1 000 000 000 byte → UI phải dùng hệ 1000.
    "formatBytes": [
        (784300, "784.3 KB"),
        (5e9, "5 GB"),
        (999, "999 B"),
        (1000, "1 KB"),
        (0, "0 B"),
    ],
    # Làm tròn TỔNG giây TRƯỚC khi tách phút/giờ — không bao giờ ra "x:60";
    # từ 1 giờ đổi sang "h:mm:ss". 4 ca của yêu cầu + biên.
    "formatDuration": [
        (59.5, "1:00"),
        (179.99, "3:00"),
        (3599.6, "1:00:00"),
        (0, "0:00"),
        (59.4, "0:59"),
        (119.5, "2:00"),
        (3599.4, "59:59"),
        (3723.9, "1:02:04"),
        (-5, "0:00"),
        ("abc", "0:00"),
    ],
    "clock": [
        (59.5, "1:00"),
        (179.99, "3:00"),
        (3599.6, "1:00:00"),
        (0, "0:00"),
        (1800, "30:00"),
        (3723, "1:02:03"),
    ],
    # Đồng hồ 0,1s của ô trim / bảng cue — làm tròn về 0,1s trước khi tách.
    "clockTenths": [
        (59.96, "01:00.0"),
        (3599.96, "1:00:00.0"),
        (0, "00:00.0"),
        (59.94, "00:59.9"),
        (125.47, "02:05.5"),
    ],
}

HARNESS = r"""
const fn = %s;
const cases = JSON.parse(process.argv[2]);
let bad = 0;
for (const [input, want] of cases) {
  for (const [tag, s] of [["NFC", input], ["NFD", typeof input === "string" ? input.normalize("NFD") : input]]) {
    const got = fn(s);
    if (got !== want) { bad++; console.log(`  ✗ ${fn.name}(${JSON.stringify(s)}) [${tag}] = ${got} (mong ${want})`); }
    else console.log(`  ✓ ${fn.name}(${JSON.stringify(s)}) [${tag}] = ${got}`);
  }
}
process.exit(bad ? 1 : 0);
"""

modules = sorted(js_dir.glob("*.js"))
if not modules:
    print(f"✗ không tìm thấy module nào trong {js_dir}")
    sys.exit(1)

# Nguồn hàm `function name(…) { … }` viết thụt lề 2 cách trong một module.
def function_source(name):
    for p in modules:
        src = p.read_text(encoding="utf-8")
        # Hàm xuất (`export function`) hoặc hàm thường, thụt lề 2 khoảng trắng.
        start = src.find(f"function {name}(")
        if start < 0:
            continue
        end = src.find("\n  }\n", start)
        if end < 0:
            return None
        return src[start:end + 4]
    return None

# 1. Cú pháp: node --check với phần mở rộng .mjs (module ES).
ok = True
for p in modules:
    dst = outdir / (p.stem + ".mjs")
    dst.write_text(p.read_text(encoding="utf-8"), encoding="utf-8")
    r = subprocess.run(["node", "--check", str(dst)], capture_output=True, text=True)
    status = "OK" if r.returncode == 0 else "LỖI"
    ok &= r.returncode == 0
    n = len(p.read_text(encoding="utf-8").splitlines())
    print(f"{p.name}: {n} dòng — {status}")
    if r.returncode != 0:
        print(r.stderr)
print(f"=== {len(modules)} module ES: {'OK' if ok else 'CÓ LỖI'} ===")

# 2. Kiểm đơn vị hàm thuần.
unit_ok = True
for name, cases in UNIT.items():
    code = function_source(name)
    if code is None:
        print(f"✗ không trích được hàm {name}() từ static/js/")
        unit_ok = False
        continue
    p = outdir / f"unit_{name}.mjs"
    # Hàm có thể ủy quyền sang auto.js (formatDuration → clock): nạp auto.js
    # thật (module thuần, không import gì) thay vì chép công thức sang test —
    # trừ đúng tên hàm đang kiểm (khai báo lại thì trùng tên).
    aliases = "".join(f"const {n} = A.{n};\n" for n in ("clock", "clockTenths") if n != name)
    prelude = f'import * as A from {(js_dir / "auto.js").resolve().as_uri()!r};\n' + aliases
    p.write_text(prelude + code + (HARNESS % name), encoding="utf-8")
    r = subprocess.run(["node", str(p), json.dumps(cases, ensure_ascii=False)], capture_output=True, text=True, encoding="utf-8")
    print(r.stdout, end="")
    if r.returncode != 0:
        print(r.stderr)
        unit_ok = False
print(f"=== kiểm đơn vị {len(UNIT)} hàm: {'OK' if unit_ok else 'CÓ LỖI'} ===")
sys.exit(0 if ok and unit_ok else 1)
