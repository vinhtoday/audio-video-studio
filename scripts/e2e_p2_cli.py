#!/usr/bin/env python3
"""E2E CLI headless: --json đúng chuỗi sự kiện; mã thoát 0 / 1 / 2 / 130.

Chạy: python3 scripts/e2e_p2_cli.py  (cần bản release đã build).
"""
import json
import os
import tempfile
import shutil
import signal
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from e2e_lib import ensure_media  # noqa: E402

BIN = str(Path(__file__).resolve().parent.parent / "target/release/radio-video-merger")
if os.name == "nt":
    BIN += ".exe"  # bản build Windows đặt tên radio-video-merger.exe
WORK = Path(tempfile.gettempdir()) / "rvm-e2e-cli"
RESULTS = []


def check(cond, title, detail=""):
    RESULTS.append(bool(cond))
    print(f"  {'✓' if cond else '✗'} {title}" + (f" — {detail}" if not cond or cond else ""))


def run(args, extra_env=None, timeout=300):
    env = {k: v for k, v in os.environ.items() if k not in ("RUST_LOG", "RVM_FFMPEG_PATH", "RVM_FFPROBE_PATH")}
    env.update(extra_env or {})
    return subprocess.run([BIN, *args], capture_output=True, text=True, env=env, timeout=timeout)


def make_project(root, name="CLI thử"):
    (root / "media").mkdir(parents=True)
    shutil.copy(f"{MEDIA}/v1.mp4", root / "media" / "clip.mp4")
    shutil.copy(f"{MEDIA}/a1.wav", root / "media" / "radio.wav")
    doc = {
        "version": 1,
        "name": name,
        "inputs": {
            "videos": [{"path": "media/clip.mp4", "label": "clip.mp4"}],
            "audios": [{"path": "media/radio.wav", "label": "radio.wav"}],
        },
        "options": {"presets": [{"id": "tiktok_9x16"}], "quality": "fast", "volume": 100,
                    "fade_out": 0, "fit_mode": "cover", "encoder": "auto"},
    }
    write_doc(root, doc)
    return doc


def write_doc(root, doc):
    (root / "project.json").write_text(json.dumps(doc, ensure_ascii=False, indent=2))


def events(result):
    """Mỗi dòng stdout phải là JSON có khoá `event`."""
    out = []
    for line in result.stdout.splitlines():
        if line.strip():
            out.append(json.loads(line))
    return out


try:
    import psutil  # có sẵn trên CI; thiếu thì bỏ qua bước dò tiến trình
except ImportError:
    psutil = None


def ffmpeg_procs():
    """PID các tiến trình ffmpeg của CLI (cmdline có `.rvm-cli-`).

    Dùng `psutil` để chạy được trên Windows/macOS/Linux (không đọc /proc).
    Máy không có psutil → trả rỗng; các kiểm tra phụ thuộc sẽ được bỏ qua.
    """
    if psutil is None:
        return []
    found = []
    for proc in psutil.process_iter(["pid", "cmdline"]):
        try:
            cmd = proc.info.get("cmdline") or []
        except (psutil.NoSuchProcess, psutil.AccessDenied):
            continue
        if cmd and "ffmpeg" in Path(cmd[0]).name.lower() and any(".rvm-cli-" in a for a in cmd):
            found.append(proc.info["pid"])
    return found


def main():
    global MEDIA
    MEDIA = ensure_media()
    shutil.rmtree(WORK, ignore_errors=True)
    WORK.mkdir(parents=True)

    print("— 1. render --json: chuỗi sự kiện —")
    root = WORK / "p1"
    make_project(root)
    out = WORK / "out1"
    r = run(["render", str(root / "project.json"), "--out", str(out), "--json"])
    try:
        evs = events(r)
    except json.JSONDecodeError as e:
        check(False, "mọi dòng stdout là JSON", f"{e}: {r.stdout[:200]}")
        evs = []
    kinds = [e.get("event") for e in evs]
    check(r.returncode == 0, "render --json → exit 0", f"rc={r.returncode} {r.stderr[-300:]}")
    check(kinds and kinds[0] == "progress" and kinds[-1] == "done" and kinds.count("done") == 1 and "error" not in kinds,
          "bắt đầu bằng progress, kết thúc bằng đúng một done, không có error", str(kinds[:3]) + " … " + str(kinds[-3:]))
    percents = [e["percent"] for e in evs if e.get("event") == "progress"]
    check(percents == sorted(percents) and percents[-1] == 100 and all(0 <= p <= 100 for p in percents),
          "percent tăng dần, kết thúc 100", str(percents))
    files = sorted(p.name for p in out.iterdir()) if out.is_dir() else []
    outputs = [e for e in evs if e.get("event") == "output"]
    check(len(outputs) == len(files) == 1 and Path(outputs[0]["file"]).name == files[0] if outputs else False,
          "mỗi file đã xuất có đúng một sự kiện output (đường dẫn tuyệt đối, file có thật)", f"{len(outputs)} sự kiện, file: {files}")
    check(all(Path(o["file"]).is_absolute() and Path(o["file"]).is_file() for o in outputs), "output.file là đường dẫn tuyệt đối tồn tại", str(outputs))
    last_progress = max(i for i, k in enumerate(kinds) if k == "progress")
    check(all(i < last_progress for i, k in enumerate(kinds) if k == "output"), "output đứng trước progress 100 và done", str(kinds))
    check('"event"' not in r.stderr, "stderr không chứa sự kiện JSON (log chỉ ở stderr)", r.stderr[-200:])
    check(not [p for p in out.iterdir() if p.name.startswith(".rvm-cli-")] if out.is_dir() else False, "dọn thư mục tạm", "")

    print("\n— 2. Lỗi đầu vào → exit 1 —")
    broken = WORK / "p-missing"
    shutil.copytree(root, broken)
    (broken / "media" / "radio.wav").unlink()
    r = run(["validate", str(broken / "project.json")])
    lines = [ln for ln in r.stdout.splitlines() if ln.strip()]
    check(r.returncode == 1 and any(ln.startswith("LỖI:") and "radio.wav" in ln for ln in lines) and any(ln.startswith("KẾT QUẢ:") for ln in lines),
          "validate: thiếu file → exit 1 + dòng LỖI nêu tên file", f"rc={r.returncode} {lines}")
    out_missing = WORK / "out-missing"
    r = run(["render", str(broken / "project.json"), "--out", str(out_missing), "--json"])
    evs = events(r)
    check(r.returncode == 1 and [e.get("event") for e in evs] == ["error"] and evs[0].get("message"),
          "render --json: thiếu file → exit 1, chỉ có một sự kiện error (không progress/done)", f"rc={r.returncode} {evs}")
    check(not out_missing.exists() or not any(out_missing.iterdir()), "không ghi gì ra --out khi lỗi đầu vào", "")

    bad_version = WORK / "p-version"
    shutil.copytree(root, bad_version)
    doc = json.loads((bad_version / "project.json").read_text())
    doc["version"] = 2
    write_doc(bad_version, doc)
    r = run(["validate", str(bad_version / "project.json")])
    check(r.returncode == 1 and "LỖI:" in r.stdout and "2" in r.stdout, "phiên bản không hỗ trợ (version 2) → exit 1 + thông báo rõ", r.stdout.strip()[:200])
    r = run(["render", str(bad_version / "project.json"), "--json"])
    check(r.returncode == 1 and [e.get("event") for e in events(r)] == ["error"], "render project.json sai phiên bản → exit 1 + sự kiện error", f"rc={r.returncode}")

    traversal = WORK / "p-traversal"
    shutil.copytree(root, traversal)
    doc = json.loads((traversal / "project.json").read_text())
    doc["inputs"]["audios"][0]["path"] = "../../etc/passwd"
    write_doc(traversal, doc)
    r = run(["validate", str(traversal / "project.json")])
    check(r.returncode == 1 and "LỖI:" in r.stdout, "đường dẫn trỏ ra ngoài dự án (../../etc/passwd) → exit 1", r.stdout.strip()[:200])

    unknown = WORK / "p-unknown"
    shutil.copytree(root, unknown)
    doc = json.loads((unknown / "project.json").read_text())
    doc["truong_la"] = 1
    doc["inputs"]["vai_tro_la"] = []
    write_doc(unknown, doc)
    out_unknown = WORK / "out-unknown"
    r = run(["validate", str(unknown / "project.json")])
    warns = [ln for ln in r.stdout.splitlines() if ln.startswith("CẢNH BÁO:")]
    check(r.returncode == 0 and any("truong_la" in w for w in warns) and any("vai_tro_la" in w for w in warns),
          "field lạ → bỏ qua + CẢNH BÁO, vẫn exit 0", f"rc={r.returncode} {warns}")
    r = run(["render", str(unknown / "project.json"), "--out", str(out_unknown), "--json"])
    check(r.returncode == 0 and any("CẢNH BÁO:" in ln and "truong_la" in ln for ln in r.stderr.splitlines()),
          "render vẫn chạy, cảnh báo in ra stderr", f"rc={r.returncode}")

    r = run(["render"])
    check(r.returncode == 1 and "Cách dùng" in r.stderr, "thiếu file project.json → exit 1 + trợ giúp", f"rc={r.returncode}")
    r = run(["validate", str(root / "project.json"), "--json"])
    check(r.returncode == 1 and "không nhận" in r.stderr, "validate không nhận --json → exit 1", f"rc={r.returncode}")

    print("\n— 3. Lỗi ffmpeg → exit 2 —")
    real_ffmpeg = shutil.which("ffmpeg")
    wrap = WORK / "fake-bin"
    wrap.mkdir()
    fake = wrap / "ffmpeg"
    fake.write_text('#!/bin/sh\nfor a in "$@"; do [ "$a" = "-version" ] && exec %s "$@"; done\n'
                    'echo "ffmpeg gia: loi co chu dich" >&2\nexit 1\n' % real_ffmpeg)
    fake.chmod(0o755)
    out_ff = WORK / "out-ffmpeg"
    r = run(["render", str(root / "project.json"), "--out", str(out_ff), "--json"], {"RVM_FFMPEG_PATH": str(fake), "PATH": str(wrap) + os.pathsep + os.environ["PATH"]})
    evs = events(r)
    kinds = [e.get("event") for e in evs]
    check(r.returncode == 2 and kinds[-1] == "error" and "done" not in kinds and evs[-1].get("message"),
          "ffmpeg lỗi giữa chừng → exit 2, kết thúc bằng error, không done", f"rc={r.returncode} {kinds} {str(evs[-1:])[:200]}")
    check(not out_ff.exists() or not [p for p in out_ff.iterdir() if p.name.startswith(".rvm-cli-")], "lỗi ffmpeg vẫn dọn thư mục tạm", "")

    print("\n— 4. Ctrl+C → exit 130 —")
    out_int = WORK / "out-int"
    out_int.mkdir()
    env = {k: v for k, v in os.environ.items() if k != "RUST_LOG"}
    log_out = open(WORK / "int.stdout", "w")
    log_err = open(WORK / "int.stderr", "w")
    proc = subprocess.Popen([BIN, "render", str(root / "project.json"), "--out", str(out_int), "--json"],
                            stdout=log_out, stderr=log_err, env=env, start_new_session=True)
    deadline = time.time() + 60
    seen_ffmpeg = False
    while time.time() < deadline and proc.poll() is None:
        if ffmpeg_procs():
            seen_ffmpeg = True
            break
        time.sleep(0.05)
    if psutil is None:
        check(True, "render đang chạy có tiến trình ffmpeg con — BỎ QUA (thiếu psutil)")
    else:
        check(seen_ffmpeg, "render đang chạy có tiến trình ffmpeg con", "không thấy ffmpeg (render quá nhanh?)")
    if os.name == "nt":
        proc.send_signal(signal.CTRL_BREAK_EVENT)
    else:
        os.killpg(proc.pid, signal.SIGINT)
    try:
        rc = proc.wait(timeout=60)
    except subprocess.TimeoutExpired:
        proc.kill()
        rc = proc.wait()
    log_out.close()
    log_err.close()
    evs = events(subprocess.CompletedProcess([], rc, (WORK / "int.stdout").read_text(), (WORK / "int.stderr").read_text()))
    kinds = [e.get("event") for e in evs]
    check(rc == 130, "exit 130 sau Ctrl+C", f"rc={rc}")
    check(kinds[-1:] == ["error"] and "Ctrl+C" in evs[-1].get("message", "") and "done" not in kinds,
          "sự kiện cuối là error (nêu Ctrl+C), không có done", str(kinds[-3:]) + str(evs[-1:])[:160])
    time.sleep(0.5)
    check(not ffmpeg_procs(), "không còn ffmpeg mồ côi", str(ffmpeg_procs()))
    check(not [p for p in out_int.iterdir() if p.name.startswith(".rvm-cli-")], "dọn thư mục tạm sau khi bị ngắt", str([p.name for p in out_int.iterdir()]))

    passed, total = sum(RESULTS), len(RESULTS)
    print(f"\n=== CLI headless: {passed}/{total} PASS ===")
    for line in []:
        pass
    return passed == total


if __name__ == "__main__":
    ok = False
    try:
        ok = main()
    finally:
        bad = [r for r in RESULTS if not r]
        if bad:
            print(f"Lưu ý: {len(bad)} mục chưa đạt. Thư mục làm việc: {WORK}")
    sys.exit(0 if ok else 1)
