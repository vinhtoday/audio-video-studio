#!/usr/bin/env python3
"""Kiểm cú pháp các khối <script> nội tuyến của static/index.html bằng `node --check`.
Dùng: python3 scripts/check_index_js.py [đường_dẫn_index.html]"""
import os
import pathlib
import re
import subprocess
import sys

src = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else str(pathlib.Path(__file__).resolve().parent.parent / "static" / "index.html")).read_text(encoding="utf-8")
outdir = pathlib.Path(__file__).resolve().parent.parent / "e2e_run" / "js_check"
outdir.mkdir(parents=True, exist_ok=True)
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
sys.exit(0 if ok else 1)
