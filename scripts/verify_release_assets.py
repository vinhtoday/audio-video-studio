#!/usr/bin/env python3
"""Kiểm chứng các gói phát hành đã tải về (dùng bởi job `verify` của
release.yml, chạy tay được trên máy local).

Dùng: python3 scripts/verify_release_assets.py <thư_mục_chứa_gói> <version>

Với mỗi gói radio-video-studio-<version>-{linux-x64,macos-arm64,macos-x64,
windows-x64} trong thư mục:
1. đủ đúng 5 file: file thực thi (radio-video-merger[.exe]),
   presets_config.json, README.md, LICENSE, RELEASE-<version>.md;
2. file thực thi còn bit +x (tar.gz đọc mode; zip đọc external_attr như
   Info-ZIP lưu).

Exit 0 khi mọi gói pass; exit 1 kèm lý do khi có gói thiếu/lỗi.
"""
import os
import sys
import tarfile
import zipfile

# Console Windows mặc định cp1252 không in được "✓"/tiếng Việt (bị
# UnicodeEncodeError như job verify của release.yml từng gặp) — ép UTF-8,
# ký tự lạ thay bằng "?" thay vì chết.
if hasattr(sys.stdout, "reconfigure"):
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
if hasattr(sys.stderr, "reconfigure"):
    sys.stderr.reconfigure(encoding="utf-8", errors="replace")

PLATFORMS = ["linux-x64", "macos-arm64", "macos-x64", "windows-x64"]


def check_package(d: str, v: str, platform: str) -> str | None:
    pkg = f"radio-video-studio-{v}-{platform}"
    exe = "radio-video-merger.exe" if platform == "windows-x64" else "radio-video-merger"
    need = {exe, "presets_config.json", "README.md", "LICENSE", f"RELEASE-{v}.md"}
    if platform == "windows-x64":
        path = os.path.join(d, f"{pkg}.zip")
        with zipfile.ZipFile(path) as z:
            names = [n for n in z.namelist() if not n.endswith("/")]
            exec_ok = (z.getinfo(f"{pkg}/{exe}").external_attr >> 16) & 0o111 == 0o111
    else:
        path = os.path.join(d, f"{pkg}.tar.gz")
        with tarfile.open(path) as t:
            names = t.getnames()
            exec_ok = t.getmember(f"{pkg}/{exe}").mode & 0o111 == 0o111
    files = {n.split("/", 1)[1] for n in names if "/" in n}
    missing = need - files
    if missing:
        return f"{pkg}: thiếu {sorted(missing)} (có {sorted(files)})"
    if not exec_ok:
        return f"{pkg}: file thực thi không có bit +x"
    return None


def main() -> int:
    if len(sys.argv) != 3:
        print(__doc__)
        return 2
    d, v = sys.argv[1], sys.argv[2]
    bad = 0
    for p in PLATFORMS:
        err = check_package(d, v, p)
        if err:
            print(f"  ✗ {err}")
            bad += 1
        else:
            print(f"  ✓ radio-video-studio-{v}-{p}: đủ 5 file, bit +x OK")
    print(f"=== {len(PLATFORMS) - bad}/{len(PLATFORMS)} gói PASS ===")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
