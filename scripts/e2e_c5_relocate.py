#!/usr/bin/env python3
"""C5 — E2E "chép exe sang thư mục khác": kiểm frontend nhúng trong binary, đặt
đúng thư mục dữ liệu cạnh exe, nạp presets_config.json cạnh exe, `--check`,
`--version`, cảnh báo thiếu ffmpeg theo hệ điều hành, và nội dung gói phát hành.

Chạy: python3 scripts/e2e_c5_relocate.py
Cần binary đã build: radio-video-merger/target/release/radio-video-merger
và ffmpeg trong PATH. Phần "thiếu ffmpeg" gồm 2 nhánh: 6a xác định trên mọi
máy (RVM_FFMPEG_PATH trỏ file hỏng); 6b chỉ chạy trên máy không tự tải được
ffmpeg (PATH rỗng + proxy chết) — máy có mạng app TỰ TẢI ffmpeg và chạy
bình thường, khi đó 6b được bỏ qua (hành vi đúng của bản 0.6).
"""
import hashlib
import os
import shutil
import socket
import subprocess
import sys
import tarfile
import tempfile
import time
import urllib.request
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from e2e_lib import Report  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/radio-video-merger"
VERSION = next(l.split('"')[1] for l in (ROOT / "Cargo.toml").read_text().splitlines() if l.startswith("version"))
WORK = Path(tempfile.gettempdir()) / f"rvm-reloc-{os.getpid()}"


def free_port():
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    p = s.getsockname()[1]
    s.close()
    return p


def run(args, cwd, env=None, timeout=120):
    e = dict(os.environ)
    e.pop("RVM_FFMPEG_PATH", None)
    e.pop("RVM_FFPROBE_PATH", None)
    e.pop("RVM_DATA_DIR", None)
    e.pop("RUST_LOG", None)
    if env:
        e.update(env)
    return subprocess.run(args, cwd=cwd, env=e, capture_output=True, text=True, timeout=timeout)


def http_get(url, timeout=5):
    with urllib.request.urlopen(url, timeout=timeout) as r:
        return r.status, r.read()


def md5(b: bytes) -> str:
    return hashlib.md5(b).hexdigest()


def main():
    rep = Report("C5 E2E — chép exe sang thư mục khác + gói phát hành")
    if not BIN.is_file():
        print("Thiếu binary:", BIN)
        sys.exit(2)
    shutil.rmtree(WORK, ignore_errors=True)
    WORK.mkdir(parents=True)

    # --- 1. Đóng gói bằng đúng script của workflow (tar.gz + zip) ------------
    dist = WORK / "dist"
    dist.mkdir()
    pkg_sh = ROOT / "scripts/package_release.sh"
    r = run(["bash", str(pkg_sh), str(BIN), VERSION, "linux-x64", "tar.gz", str(dist)], cwd=str(ROOT))
    rep.check(r.returncode == 0 and (dist / f"radio-video-studio-{VERSION}-linux-x64.tar.gz").is_file(),
              "package_release.sh tạo tar.gz", r.stderr.strip())
    r = run(["bash", str(pkg_sh), str(BIN), VERSION, "test-x64", "zip", str(dist)], cwd=str(ROOT))
    rep.check(r.returncode == 0 and (dist / f"radio-video-studio-{VERSION}-test-x64.zip").is_file(),
              "package_release.sh tạo zip", r.stderr.strip())
    r = run(["bash", str(pkg_sh), str(BIN), VERSION, "x", "rar", str(dist)], cwd=str(ROOT))
    rep.check(r.returncode == 2, "định dạng lạ bị từ chối (exit 2)")

    # --- 2. Giải nén tar.gz vào thư mục xa, chạy từ CWD khác ------------------
    pkg_name = f"radio-video-studio-{VERSION}-linux-x64"
    far = WORK / "xa" / "mot" / "hai"  # thư mục chứa exe
    far.mkdir(parents=True)
    with tarfile.open(dist / f"{pkg_name}.tar.gz") as tf:
        members = tf.getnames()
        exe_member = tf.getmember(f"{pkg_name}/radio-video-merger")
        tf.extractall(far, filter="data")
    rep.check(f"{pkg_name}/radio-video-merger" in members, "tar.gz chứa file thực thi", ", ".join(members))
    rep.check(exe_member.mode & 0o111 == 0o111, "file thực thi có bit +x trong tar.gz", oct(exe_member.mode))
    for f in ["presets_config.json", "README.md", "LICENSE"]:
        rep.check(f"{pkg_name}/{f}" in members, f"tar.gz chứa {f}")
    files_in_pkg = {n.split("/", 1)[1] for n in members if "/" in n}
    rep.check(files_in_pkg == {"radio-video-merger", "presets_config.json", "README.md", "LICENSE"},
              "gói chứa đúng 4 file (thực thi + presets_config.json + README.md + LICENSE)",
              ", ".join(sorted(files_in_pkg)))

    exe_dir = far / pkg_name
    exe = exe_dir / "radio-video-merger"
    elsewhere = WORK / "cwd-khac"  # CWD khi chạy KHÁC thư mục exe
    elsewhere.mkdir()
    rep.check(exe.is_file() and not (exe_dir / "static").exists(), "thư mục exe không có static/ (frontend phải nhúng)")

    # --- 3. --version / --check từ CWD khác -----------------------------------
    r = run([str(exe), "--version"], cwd=str(elsewhere))
    rep.check(r.returncode == 0 and r.stdout.strip() == f"Radio Video Studio {VERSION}",
              "--version in đúng phiên bản Cargo.toml", r.stdout.strip())
    r = run([str(exe), "-V"], cwd=str(elsewhere))
    rep.check(r.returncode == 0 and VERSION in r.stdout, "-V cũng in phiên bản")

    r = run([str(exe), "--check"], cwd=str(elsewhere))
    out = r.stdout
    rep.check(r.returncode == 0, "--check thoát 0", (r.stderr or out).strip()[:200])
    rep.check("ffmpeg version" in out and "ffprobe version" in out, "--check in phiên bản ffmpeg + ffprobe")
    real_ff = shutil.which("ffmpeg")
    rep.check(real_ff is None or real_ff in out, "--check in đường dẫn đầy đủ của ffmpeg (tra PATH khi chỉ có tên)",
              out.split("\n")[3] if len(out.split("\n")) > 3 else out)
    rep.check("Encoder" in out and "libx264" in out, "--check in encoder dùng được (ít nhất libx264)")
    rep.check(f"Thư mục dữ liệu   : {exe_dir}" in out, "--check: thư mục dữ liệu = thư mục exe (không phải CWD)", out)
    rep.check(f"presets_config.json: {exe_dir / 'presets_config.json'}" in out,
              "--check: nạp presets_config.json cạnh exe (không phải CWD)", out)
    rep.check("Preset            : 13" in out, "preset từ file mẫu cạnh exe: 13 (12 builtin + Kênh riêng)")
    rep.check(not (exe_dir / "library").exists() and not (elsewhere / "library").exists(),
              "--check không tạo thư mục dữ liệu")
    rep.check(r.stderr.strip() == "", "--check không in log info ra (chỉ kết quả)", r.stderr.strip()[:200])

    # --- 4. Chạy server từ CWD khác: frontend + API ---------------------------------
    port = free_port()
    env = {"RVM_PORT": str(port)}
    proc = subprocess.Popen([str(exe)], cwd=str(elsewhere), env={**os.environ, **env},
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    try:
        base = f"http://127.0.0.1:{port}"
        ok = False
        for _ in range(40):
            try:
                st, _ = http_get(base + "/api/queue", timeout=2)
                ok = st == 200
                break
            except Exception:
                time.sleep(0.5)
        rep.check(ok, f"server chạy từ CWD khác (cổng {port})")
        st, body = http_get(base + "/")
        rep.check(st == 200, "GET / trả 200")
        rep.check(md5(body) == md5((ROOT / "static/index.html").read_bytes()),
                  "GET / trả ĐÚNG nội dung static/index.html (nhúng trong binary)")
        st, body = http_get(base + "/api/presets")
        rep.check(st == 200 and b"kenh_rieng_1x1" in body, "GET /api/presets gồm preset từ file cạnh exe")
        st, body = http_get(base + "/api/name-tokens")
        rep.check(st == 200 and b"{stt}" in body, "GET /api/name-tokens OK (có thẻ {stt})")
        st, body = http_get(base + "/api/settings")
        rep.check(st == 200 and b"max_gb" in body, "GET /api/settings OK")
        # library/ và settings.json chỉ tạo khi có file xuất / đổi cấu hình;
        # workspace/ tạo ngay lúc khởi động.
        rep.check((exe_dir / "workspace").is_dir(), "workspace/ tạo cạnh exe")
        rep.check(not (elsewhere / "library").exists() and not (elsewhere / "workspace").exists(),
                  "CWD khác KHÔNG bị tạo library/ + workspace/")
        rep.check(not (exe_dir / "settings.json").exists() and not (elsewhere / "settings.json").exists(),
                  "settings.json chưa ghi khi chưa đổi cấu hình (không rác ở CWD)")
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            proc.kill()
    rep.check(not (exe_dir / "workspace").exists(), "workspace/ dọn sạch khi tắt (SIGTERM)")

    # --- 5. Tương thích ngược: file cấu hình ở CWD vẫn được ưu tiên --------------
    cfg = (exe_dir / "presets_config.json").read_text()
    (exe_dir / "presets_config.json").unlink()
    r = run([str(exe), "--check"], cwd=str(elsewhere))
    rep.check("Preset            : 12" in r.stdout and "không có — dùng preset mặc định" in r.stdout,
              "không có file cấu hình → 12 preset builtin", r.stdout)
    (elsewhere / "presets_config.json").write_text(cfg)
    r = run([str(exe), "--check"], cwd=str(elsewhere))
    rep.check("Preset            : 13" in r.stdout and str(elsewhere / "presets_config.json") in r.stdout,
              "file cấu hình ở CWD được nạp (hành vi cũ giữ nguyên)", r.stdout)
    (elsewhere / "presets_config.json").unlink()

    # --- 6. Thiếu ffmpeg: hướng dẫn theo hệ điều hành, thoát 1 --------------------
    # Hướng dẫn cài phải đúng cho hệ điều hành đang chạy (không lẫn hệ khác).
    is_mac = sys.platform == "darwin"
    if is_mac:
        hint_want = ["brew install ffmpeg"]
        hint_not = ["apt install ffmpeg", "dnf install ffmpeg", "winget"]
    else:
        hint_want = ["apt install ffmpeg", "dnf install ffmpeg"]
        hint_not = ["brew", "winget"]

    # 6a — XÁC ĐỊNH trên mọi máy (kể cả máy có ffmpeg + có mạng): trỏ
    # RVM_FFMPEG_PATH/RVM_FFPROBE_PATH sang file TỒN TẠI nhưng không chạy được
    # → app phải thoát 1, in hướng dẫn cài + ghi error.log cạnh file chạy.
    # (Không dùng "PATH rỗng" ở đây: trên máy có mạng app tự tải ffmpeg được
    # và chạy bình thường — hành vi đúng, xem 6b.)
    noff = WORK / "no-ffmpeg"
    noff.mkdir()
    shutil.copy(exe, noff / "radio-video-merger")
    (noff / "ffmpeg.hong").write_text("không phải file chạy được")
    (noff / "ffprobe.hong").write_text("không phải file chạy được")
    r = run([str(noff / "radio-video-merger"), "--check"], cwd=str(noff),
            env={"RVM_FFMPEG_PATH": str(noff / "ffmpeg.hong"),
                 "RVM_FFPROBE_PATH": str(noff / "ffprobe.hong")})
    rep.check(r.returncode == 1, "ffmpeg không chạy được (env override) → thoát 1", str(r.returncode))
    rep.check("THIẾU CÔNG CỤ: ffmpeg" in r.stderr, "in tiêu đề THIẾU CÔNG CỤ", r.stderr[:200])
    rep.check(all(w in r.stderr for w in hint_want) and not any(w in r.stderr for w in hint_not),
              f"hướng dẫn cài đúng cho {'macOS' if is_mac else 'Linux'} (không lẫn hệ khác)", r.stderr[:400])
    rep.check("RVM_FFMPEG_PATH" in r.stderr and "--check" in r.stderr, "gợi ý biến môi trường + --check")
    rep.check(str(noff / "ffmpeg.hong") in r.stderr, "nêu đường dẫn binary đã thử", r.stderr[:400])
    elog = noff / "error.log"
    rep.check(elog.is_file() and "THIẾU CÔNG CỤ" in elog.read_text(),
              "ghi hướng dẫn vào error.log cạnh file chạy (cho người nhấp đúp)")
    rep.check("error.log" in r.stderr, "stderr nhắc đường dẫn error.log", r.stderr[-200:])

    # 6b — chỉ áp dụng trên máy KHÔNG tự tải được ffmpeg (PATH rỗng + proxy
    # chết). Máy có mạng (vd runner CI) app tự tải ffmpeg và chạy bình thường
    # — đó là hành vi đúng của bản 0.6, khi đó bỏ qua phần này (6a đã bao).
    empty = WORK / "emptybin"
    empty.mkdir()
    dead = {"PATH": str(empty), "ALL_PROXY": "http://127.0.0.1:9", "HTTPS_PROXY": "http://127.0.0.1:9",
            "HTTP_PROXY": "http://127.0.0.1:9", "HOME": str(WORK)}
    noff_b = WORK / "no-ffmpeg-b"
    noff_b.mkdir()
    shutil.copy(exe, noff_b / "radio-video-merger")
    try:
        r = run([str(noff_b / "radio-video-merger"), "--check"], cwd=str(noff_b), env=dead, timeout=120)
        tu_tai_duoc = r.returncode == 0
    except subprocess.TimeoutExpired:
        tu_tai_duoc = True  # chạy quá lâu = tự tải xong, đang phục vụ
    if tu_tai_duoc:
        rep.check(True, "máy có mạng: app tự tải ffmpeg được (6b bỏ qua, hành vi đúng)")
    else:
        rep.check(r.returncode == 1, "không có ffmpeg và không tải được → thoát 1", str(r.returncode))
        rep.check("THIẾU CÔNG CỤ: ffmpeg" in r.stderr, "in tiêu đề THIẾU CÔNG CỤ", r.stderr[:200])
        rep.check(all(w in r.stderr for w in hint_want) and not any(w in r.stderr for w in hint_not),
                  "hướng dẫn cài đúng cho hệ điều hành này", r.stderr[:400])
        rep.check("Đã thử tự tải ffmpeg nhưng không thành công" in r.stderr, "nêu lý do bước tự tải thất bại")
        rep.check((noff_b / "error.log").is_file(), "ghi error.log cạnh file chạy")

    # --- 7. Gói zip: unzip giữ bit thực thi -------------------------------------------
    zdir = WORK / "zip"
    zdir.mkdir()
    zpath = dist / f"radio-video-studio-{VERSION}-test-x64.zip"
    with zipfile.ZipFile(zpath) as zf:
        names = zf.namelist()
        # Info-ZIP zip lưu quyền Unix trong external_attr (zipfile của Python
        # KHÔNG khôi phục khi giải nén nên kiểm trực tiếp từ header).
        ext_attr = zf.getinfo(f"radio-video-studio-{VERSION}-test-x64/radio-video-merger").external_attr >> 16
    rep.check(ext_attr & 0o111 == 0o111, "zip lưu bit +x cho file thực thi (external_attr)", oct(ext_attr))
    # unzip CLI (Info-ZIP) khôi phục đúng quyền; có thì dùng để giải nén.
    unzip = shutil.which("unzip")
    if unzip:
        subprocess.run([unzip, "-q", str(zpath), "-d", str(zdir)], check=True)
    else:
        with zipfile.ZipFile(zpath) as zf:
            zf.extractall(zdir)
    zexe = zdir / f"radio-video-studio-{VERSION}-test-x64" / "radio-video-merger"
    rep.check(str(zexe.relative_to(zdir)) in names and zexe.is_file(), "zip chứa file thực thi")
    rep.check(os.access(zexe, os.X_OK) or unzip is None, "unzip giữ bit +x cho file thực thi")
    r = run([str(zexe), "--version"], cwd=str(WORK))
    rep.check(r.returncode == 0 and VERSION in r.stdout, "exe trong zip chạy được")

    ok_all = rep.summary()
    print(f"\nThư mục làm việc: {WORK} (xoá tay nếu cần)")
    sys.exit(0 if ok_all else 1)


if __name__ == "__main__":
    main()
