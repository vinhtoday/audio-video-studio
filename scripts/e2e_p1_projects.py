#!/usr/bin/env python3
"""E2E kho dự án — API /api/projects và render API vs CLI trên CÙNG project.json.

Kiểm tra:
  1. POST/GET/PUT/DELETE /api/projects: tạo dự án từ multipart (file + options),
     đọc lại, tải file media, đổi tên / thêm file / đổi options / gỡ file, xoá;
     request sai (thiếu audio, vai trò remove lạ, slug không có, path traversal)
     bị từ chối rõ ràng.
  2. Render QUA API (POST /api/projects/{slug}/render) rồi render QUA CLI
     (radio-video-merger render <đúng file project.json của kho>) với dự án có
     trim + split + mix + 2 preset: so sánh số file, tên file, độ dài từng file
     (±0.1 s) và độ phân giải; CLI không ghi gì vào library/ và workspace/ của app.
  3. Giới hạn kho: vượt RVM_PROJECTS_MAX_GB hoặc đủ 50 dự án → từ chối tạo kèm
     thông báo rõ, KHÔNG tự xoá dự án nào.

Chạy: python3 scripts/e2e_p1_projects.py
Cần: target/release/radio-video-merger (đã build release) và ffmpeg trong PATH.
"""
import hashlib
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from e2e_lib import Report, ensure_media  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/radio-video-merger"
WORK = Path(tempfile.gettempdir()) / f"rvm-e2e-projects-{os.getpid()}"
R = Report("Dự án — API + render API vs CLI")
servers = []


def free_port():
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    port = s.getsockname()[1]
    s.close()
    return port


def clean_env():
    env = dict(os.environ)
    for key in ("RVM_DATA_DIR", "RVM_PORT", "RVM_HOST", "RVM_PROJECTS_MAX_GB", "RUST_LOG", "RVM_MAX_JOBS"):
        env.pop(key, None)
    return env


def start_server(extra_env=None, cwd=None):
    """Chạy server với kho dữ liệu riêng; trả (base URL, thư mục dữ liệu)."""
    port = free_port()
    data = WORK / f"data-{port}"
    data.mkdir(parents=True)
    env = clean_env()
    env.update({"RVM_DATA_DIR": str(data), "RVM_PORT": str(port), "RVM_HOST": "127.0.0.1"})
    env.update(extra_env or {})
    log = open(WORK / f"server-{port}.log", "w")
    proc = subprocess.Popen([str(BIN)], cwd=cwd, env=env, stdout=log, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
    servers.append(proc)
    base = f"http://127.0.0.1:{port}"
    for _ in range(60):
        time.sleep(0.5)
        try:
            if request(base, "GET", "/api/presets")[0] == 200:
                return base, data
        except Exception:
            pass
    raise RuntimeError(f"server không khởi động được trên cổng {port}")


def stop_servers():
    for proc in servers:
        proc.terminate()
    for proc in servers:
        try:
            proc.wait(15)
        except Exception:
            proc.kill()
    servers.clear()


def multipart(fields, files):
    """fields: [(name, value)]; files: [(name, path)] → (body, content-type)."""
    boundary = "----e2e" + uuid.uuid4().hex
    out = bytearray()
    for name, value in fields:
        out += f'--{boundary}\r\nContent-Disposition: form-data; name="{name}"\r\n\r\n{value}\r\n'.encode()
    for name, path in files:
        out += f'--{boundary}\r\nContent-Disposition: form-data; name="{name}"; filename="{Path(path).name}"\r\n'.encode()
        out += b"Content-Type: application/octet-stream\r\n\r\n"
        out += Path(path).read_bytes() + b"\r\n"
    out += f"--{boundary}--\r\n".encode()
    return bytes(out), f"multipart/form-data; boundary={boundary}"


def request(base, method, path, body=None, headers=None, raw=False, timeout=60):
    h = dict(headers or {})
    if isinstance(body, (dict, list)):
        body = json.dumps(body).encode()
        h["Content-Type"] = "application/json"
    req = urllib.request.Request(base + path, data=body, method=method, headers=h)
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            payload = resp.read()
            return resp.status, (payload if raw else json.loads(payload or b"null"))
    except urllib.error.HTTPError as e:
        payload = e.read()
        if raw:
            return e.code, payload
        try:
            return e.code, json.loads(payload or b"null")
        except Exception:
            return e.code, payload.decode("utf-8", "replace")


def upload(base, method, path, fields, files=()):
    body, content_type = multipart(fields, files)
    return request(base, method, path, body, {"Content-Type": content_type}, timeout=300)


def md5(path):
    return hashlib.md5(Path(path).read_bytes()).hexdigest()


def probe(path):
    """(độ dài giây, (rộng, cao)) của file output; (None, None) khi không có video."""
    r = subprocess.run(["ffprobe", "-v", "error", "-show_entries",
                        "stream=codec_type,width,height:format=duration", "-of", "json", str(path)],
                       capture_output=True, text=True)
    info = json.loads(r.stdout or "{}")
    video = next((s for s in info.get("streams", []) if s.get("codec_type") == "video"), None)
    duration = float(info.get("format", {}).get("duration") or 0)
    return duration, (video["width"], video["height"]) if video else None


def wait_job(base, job_id, limit=300):
    deadline = time.time() + limit
    status = {}
    while time.time() < deadline:
        _, status = request(base, "GET", f"/api/jobs/{job_id}")
        if status.get("status") in ("done", "error", "cancelled"):
            return status
        time.sleep(1)
    return status


def cli(args, env_extra=None, timeout=300, cwd=None):
    env = clean_env()
    env.update(env_extra or {})
    return subprocess.run([str(BIN), *args], capture_output=True, text=True, env=env, timeout=timeout, cwd=cwd)


def tree(path):
    """Danh sách tương đối mọi file trong `path` (để so sánh trước/sau)."""
    if not Path(path).exists():
        return []
    return sorted(str(p.relative_to(path)) for p in Path(path).rglob("*") if p.is_file())


def main():
    shutil.rmtree(WORK, ignore_errors=True)
    WORK.mkdir(parents=True)
    media = ensure_media()
    video, audio, bgm = f"{media}/v1.mp4", f"{media}/a1.wav", f"{media}/a2.wav"
    tiny = WORK / "tiny.wav"
    subprocess.run(["ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i", "sine=frequency=500:duration=0.4", str(tiny)], check=True)

    # Chia phần chỉ xảy ra khi audio dài hơn giới hạn của preset (B2) nên hạ
    # giới hạn của x_16x9 còn 3 s bằng presets_config.json — server VÀ CLI đều
    # chạy trong cùng thư mục này để nạp cùng một bộ preset.
    cfg = WORK / "cfg"
    cfg.mkdir()
    (cfg / "presets_config.json").write_text(json.dumps({"presets": {"x_16x9": {"max_duration_sec": 3}}}), encoding="utf-8")

    base, data = start_server(cwd=str(cfg))
    print("\n— 1. Tạo dự án qua API —")
    options = {
        "presets": [{"id": "tiktok_9x16"}, {"id": "x_16x9"}],
        "quality": "fast", "volume": 100, "fade_out": 0, "fit_mode": "cover", "encoder": "auto",
        "audio_trim": [{"index": 0, "start": 1, "end": 5}],
        "split": {"mode": "split", "cuts": {"x_16x9": [2.0]}},
        "mix": {"bgm_volume": 15, "ducking": True},
        "output_name": "Chương trình thử",
    }
    st, detail = upload(base, "POST", "/api/projects", [("name", "Kênh đêm"), ("options", json.dumps(options, ensure_ascii=False))],
                        [("videos", video), ("audio", audio), ("bgm", bgm)])
    R.check(st == 201 and detail.get("slug"), "POST /api/projects → 201 {slug}", f"HTTP {st} {str(detail)[:200]}")
    if st != 201:
        return False
    slug = detail["slug"]
    R.check(detail["name"] == "Kênh đêm" and detail["version"] == 1, "tên + version 1", f"{detail.get('name')!r} v{detail.get('version')}")
    R.check(detail["inputs"]["videos"][0]["path"] == "media/video_000.mp4" and detail["inputs"]["audios"][0]["path"] == "media/audio_000.wav"
            and detail["inputs"]["bgm"]["path"].startswith("media/bgm."), "đường dẫn trong project.json là tương đối (media/…)",
            json.dumps(detail["inputs"], ensure_ascii=False))
    roles = sorted(f["role"] for f in detail["files"])
    R.check(roles == ["audios", "bgm", "videos"], "files liệt kê đủ 3 vai trò", str(roles))
    ids = [p["id"] for p in detail["options"]["presets"]]
    R.check(ids == ["tiktok_9x16", "x_16x9"] and detail["options"].get("output_name") == "Chương trình thử"
            and detail["options"].get("audio_trim") == [{"index": 0, "start": 1, "end": 5}], "options giữ nguyên preset, trim, tên sản phẩm",
            json.dumps({k: detail["options"].get(k) for k in ("presets", "output_name", "audio_trim", "split")}, ensure_ascii=False)[:300])
    R.check(detail["errors"] == [] and detail["warnings"] == [] and detail["bytes"] > 0, "không lỗi/cảnh báo, bytes > 0",
            f"errors={detail['errors']} warnings={detail['warnings']} bytes={detail['bytes']}")

    st, listing = request(base, "GET", "/api/projects")
    R.check(st == 200 and [p["slug"] for p in listing["projects"]] == [slug] and listing["max_projects"] == 50 and listing["max_gb"] == 10
            and listing["used_bytes"] == detail["bytes"], "GET /api/projects liệt kê dự án + giới hạn (50 / 10 GB)",
            json.dumps(listing, ensure_ascii=False)[:200])
    st, again = request(base, "GET", f"/api/projects/{slug}")
    R.check(st == 200 and again == detail, "GET /api/projects/{slug} trả đúng dự án", f"HTTP {st}")

    # File media: tải lại đúng từng byte file gốc.
    st, blob = request(base, "GET", detail["files"][0]["url"], raw=True)
    R.check(st == 200 and hashlib.md5(blob).hexdigest() == md5(video), "GET …/media/<file> trả đúng file gốc (md5)", f"HTTP {st} {len(blob)} byte")
    project_file = data / "projects" / slug / "project.json"
    doc = json.loads(project_file.read_text(encoding="utf-8"))
    R.check(doc["version"] == 1 and doc["inputs"]["videos"][0]["path"] == "media/video_000.mp4" and doc["options"]["output_name"] == "Chương trình thử",
            "project.json trên đĩa: version 1, đường dẫn tương đối, có tên sản phẩm", project_file.read_text(encoding="utf-8")[:160].replace("\n", " "))
    media_dir = data / "projects" / slug / "media"
    R.check(sorted(p.name for p in media_dir.iterdir()) == ["audio_000.wav", "bgm.wav", "video_000.mp4"], "media/ đặt tên theo vai trò",
            str(sorted(p.name for p in media_dir.iterdir())))

    # Request sai.
    st, err = upload(base, "POST", "/api/projects",
                     [("name", "Thiếu audio"), ("options", json.dumps({"presets": [{"id": "x_16x9"}]}))], [("videos", video)])
    R.check(st == 400 and "audio" in json.dumps(err, ensure_ascii=False).lower(), "tạo dự án thiếu audio → 400", f"HTTP {st} {err}")
    st, err = request(base, "GET", "/api/projects/khong-co-du-an-nay")
    R.check(st == 404, "slug không có → 404", f"HTTP {st}")
    for bad in ("..%2Fproject.json", "..%2F..%2F..%2Fsettings.json"):
        st, _ = request(base, "GET", f"/api/projects/{slug}/media/{bad}", raw=True)
        R.check(st != 200, f"path traversal ({bad}) không tải được file", f"HTTP {st}")

    print("\n— 2a. Render qua API: POST /api/projects/{slug}/render —")
    st, job_resp = request(base, "POST", f"/api/projects/{slug}/render")
    R.check(st == 200 and job_resp.get("job_id") and job_resp.get("project") == slug, "render → 200 {job_id, project}", f"HTTP {st} {str(job_resp)[:160]}")
    if st != 200:
        return False
    api_job = wait_job(base, job_resp["job_id"])
    children = [c for c in api_job.get("children", []) if c.get("status") == "done" and c.get("filename")]
    R.check(api_job.get("status") == "done", "job render API xong", f"{api_job.get('status')} {api_job.get('error')}")
    # Audio sau trim dài 4 s > giới hạn 3 s của x_16x9 và có điểm cắt tay tại
    # 2 s → x_16x9 thành 2 phần; tiktok_9x16 (giới hạn 600 s) thành 1 file.
    parts = [c["filename"] for c in children if c["preset_id"] == "x_16x9"]
    R.check(len(children) == 3 and len(parts) == 2, "trim 1–5 s + x_16x9 chia tại 2 s + tiktok_9x16 → 3 file",
            str([(c["key"], c["filename"]) for c in api_job.get("children", [])]))
    api_out = WORK / "api-out"
    api_out.mkdir()
    for child in children:
        st, blob = request(base, "GET", f"/api/jobs/{job_resp['job_id']}/download/{urllib.parse.quote(child['key'], safe='')}", raw=True, timeout=300)
        if st == 200:
            (api_out / child["filename"]).write_bytes(blob)
        R.check(st == 200 and (api_out / child["filename"]).stat().st_size > 0, f"tải output API: {child['filename']}", f"HTTP {st}")

    print("\n— 2b. Render qua CLI với CÙNG project.json —")
    before = (tree(data / "library"), tree(data / "workspace"))
    cli_out = WORK / "cli-out"
    env = {"RVM_DATA_DIR": str(data)}
    result = cli(["render", str(project_file), "--out", str(cli_out), "--json"], env, cwd=str(cfg))
    events = []
    for line in result.stdout.splitlines():
        try:
            events.append(json.loads(line))
        except ValueError:
            events.append({"event": "không phải JSON", "raw": line})
    kinds = [e.get("event") for e in events]
    R.check(result.returncode == 0 and kinds[-2:] == ["progress", "done"] and kinds.count("output") == len(children)
            and all(k in ("progress", "output", "done") for k in kinds), "CLI render --json: exit 0, mỗi file một sự kiện output, kết thúc bằng progress 100 + done",
            f"rc={result.returncode} kinds={kinds}")
    cli_files = sorted(p.name for p in cli_out.iterdir() if p.is_file())
    api_files = sorted(p.name for p in api_out.iterdir())
    R.check(cli_files == api_files, "API và CLI tạo cùng số file, cùng tên file", f"API={api_files} CLI={cli_files}")
    for name in sorted(set(cli_files) & set(api_files)):
        d_api, size_api = probe(api_out / name)
        d_cli, size_cli = probe(cli_out / name)
        R.check(abs(d_api - d_cli) <= 0.1, f"độ dài khớp ±0.1 s: {name}", f"API {d_api:.3f}s vs CLI {d_cli:.3f}s")
        R.check(size_api == size_cli and size_api is not None, f"độ phân giải khớp: {name}", f"API {size_api} vs CLI {size_cli}")
    R.check(not [p for p in cli_out.iterdir() if p.name.startswith(".rvm-cli-")], "CLI dọn thư mục tạm trong --out", str([p.name for p in cli_out.iterdir()]))
    R.check(before == (tree(data / "library"), tree(data / "workspace")), "CLI không ghi vào library/ và workspace/ của app",
            f"trước {before[0]} sau {tree(data / 'library')}")

    print("\n— 2c. CLI validate + mặc định thư mục out —")
    result = cli(["validate", str(project_file)], env, cwd=str(cfg))
    R.check(result.returncode == 0 and result.stdout.startswith("OK:"), "validate project.json của kho → exit 0 + dòng OK", f"rc={result.returncode} {result.stdout.strip()[:160]}")
    project_copy = WORK / "copy"
    shutil.copytree(data / "projects" / slug, project_copy)
    result = cli(["render", str(project_copy / "project.json"), "--preset", "ig_feed_1x1", "--quiet"], env, cwd=str(cfg))
    produced = sorted(p.name for p in (project_copy / "out").iterdir()) if (project_copy / "out").is_dir() else []
    # Một preset → tên file là đúng "Tên sản phẩm" (không thêm hậu tố preset).
    R.check(result.returncode == 0 and produced == ["Chương trình thử.mp4"],
            "chép thư mục dự án sang chỗ khác vẫn render được; --preset ghi đè preset; mặc định ra <dự án>/out",
            f"rc={result.returncode} {produced}")
    if produced:
        _, size = probe(project_copy / "out" / produced[0])
        R.check(size == (1080, 1080), "--preset ig_feed_1x1 → 1080×1080", str(size))
    R.check(result.stderr.strip() == "" and "Đã xuất:" in result.stdout, "--quiet: stderr im, stdout vẫn liệt kê file", f"stderr={result.stderr.strip()[:120]!r}")

    print("\n— 3. Sửa dự án (PUT) —")
    st, renamed = upload(base, "PUT", f"/api/projects/{slug}", [("name", "Kênh đêm (đã đổi tên)")])
    R.check(st == 200 and renamed["name"] == "Kênh đêm (đã đổi tên)" and renamed["updated_at"] >= renamed["created_at"],
            "PUT name → đổi tên dự án", f"HTTP {st} {renamed.get('name') if isinstance(renamed, dict) else renamed}")
    st, added = upload(base, "PUT", f"/api/projects/{slug}", [], [("audio", f"{media}/a6.wav")])
    R.check(st == 200 and len(added["inputs"]["audios"]) == 2 and (media_dir / "audio_001.wav").is_file(),
            "PUT thêm 1 file audio → media/audio_001.wav", f"HTTP {st} {str(added.get('inputs'))[:160] if isinstance(added, dict) else added}")
    st, removed = upload(base, "PUT", f"/api/projects/{slug}", [("remove", "audios,bgm")])
    R.check(st == 400, "PUT remove=audios (mất hết audio) → 400, dự án không đổi", f"HTTP {st} {str(removed)[:160]}")
    st, removed = upload(base, "PUT", f"/api/projects/{slug}", [("remove", "bgm")])
    R.check(st == 200 and removed["inputs"].get("bgm") is None and not (media_dir / "bgm.wav").exists() and len(removed["inputs"]["audios"]) == 2,
            "PUT remove=bgm → gỡ nhạc nền + xoá file", f"HTTP {st} bgm={removed.get('inputs', {}).get('bgm') if isinstance(removed, dict) else removed}")
    st, bad = upload(base, "PUT", f"/api/projects/{slug}", [("remove", "khong-co-vai-tro-nay")])
    R.check(st == 400, "PUT remove với vai trò lạ → 400", f"HTTP {st}")
    new_options = {"presets": [{"id": "x_16x9"}], "quality": "fast", "volume": 90, "fade_out": 1, "fit_mode": "cover", "encoder": "auto"}
    st, changed = upload(base, "PUT", f"/api/projects/{slug}", [("options", json.dumps(new_options))])
    R.check(st == 200 and [p["id"] for p in changed["options"]["presets"]] == ["x_16x9"], "PUT options → ghi đè tuỳ chọn", f"HTTP {st} {str(changed)[:220]}")
    st, again = request(base, "GET", f"/api/projects/{slug}")
    R.check(st == 200 and again["name"] == "Kênh đêm (đã đổi tên)" and len(again["inputs"]["audios"]) == 2 and again["inputs"].get("bgm") is None,
            "GET sau các lần PUT phản ánh đủ thay đổi", f"HTTP {st}")

    print("\n— 4. Xoá dự án (DELETE) —")
    st, _ = request(base, "DELETE", f"/api/projects/{slug}")
    R.check(st in (200, 204) and not project_file.exists(), "DELETE xoá project.json + media/", f"HTTP {st}")
    st, _ = request(base, "GET", f"/api/projects/{slug}")
    R.check(st == 404, "GET sau DELETE → 404", f"HTTP {st}")

    print("\n— 5. Giới hạn kho —")
    audio_only = {"presets": [{"id": "audio_only"}], "quality": "fast", "volume": 100, "fade_out": 0, "encoder": "auto"}

    def tiny_project(url, name):
        return upload(url, "POST", "/api/projects", [("name", name), ("options", json.dumps(audio_only))], [("audio", str(tiny))])

    limit_base, limit_data = start_server({"RVM_PROJECTS_MAX_GB": "1"})
    st, first = tiny_project(limit_base, "Dự án nhỏ")
    R.check(st == 201, "RVM_PROJECTS_MAX_GB=1: dự án nhỏ vẫn tạo được", f"HTTP {st} {str(first)[:160]}")
    # "Lắp" một dự án có media 1.2 GB (file thưa — chỉ chiếm vài KB trên đĩa) để
    # tổng kho vượt 1 GB mà không phải upload 1 GB.
    planted = limit_data / "projects" / "zz-du-an-nang"
    planted.mkdir()
    shutil.copy(limit_data / "projects" / first["slug"] / "project.json", planted / "project.json")
    (planted / "media").mkdir()
    with open(planted / "media" / "blob.bin", "wb") as f:
        f.seek(1_200_000_000)
        f.write(b"\0")
    st, over = tiny_project(limit_base, "Dự án bị từ chối")
    message = json.dumps(over, ensure_ascii=False)
    # F2: lỗi API đổi sang {error:{code,message}}; hết dung lượng kho dự án = 507 disk_full.
    R.check(st == 507 and isinstance(over.get("error"), dict) and over["error"].get("code") == "disk_full" and "RVM_PROJECTS_MAX_GB" in message,
            "vượt RVM_PROJECTS_MAX_GB → 507 disk_full + thông báo nêu biến giới hạn", f"HTTP {st} {message[:220]}")
    st, listing = request(limit_base, "GET", "/api/projects")
    slugs = sorted(p["slug"] for p in listing["projects"])
    R.check(slugs == sorted([first["slug"], "zz-du-an-nang"]) and listing["used_bytes"] > 1_000_000_000
            and (planted / "project.json").exists(), "bị từ chối xong: dự án cũ vẫn còn nguyên (không tự xoá), used_bytes phản ánh đúng",
            f"{slugs} used={listing.get('used_bytes')}")
    (planted / "media" / "blob.bin").unlink()

    # Đủ 50 dự án thì dự án thứ 51 bị từ chối.
    made = 0
    for i in range(1, 51):
        st, item = tiny_project(base, f"Dự án số {i}")
        if st != 201:
            R.check(False, f"tạo dự án thứ {i}", f"HTTP {st} {str(item)[:160]}")
            break
        made += 1
    R.check(made == 50, "tạo đủ 50 dự án", f"{made}")
    st, full = tiny_project(base, "Dự án thứ 51")
    message = json.dumps(full, ensure_ascii=False)
    # F2: đủ 50 dự án = 409 conflict (trước đây 400).
    R.check(st == 409 and isinstance(full.get("error"), dict) and full["error"].get("code") == "conflict" and "50" in message,
            "dự án thứ 51 → 409 conflict + thông báo giới hạn 50", f"HTTP {st} {message[:200]}")
    st, listing = request(base, "GET", "/api/projects")
    R.check(len(listing["projects"]) == 50, "sau khi bị từ chối vẫn còn đúng 50 dự án (không tự xoá)", f"{len(listing['projects'])}")
    return True


if __name__ == "__main__":
    ok = False
    try:
        ok = main()
    finally:
        stop_servers()
    ok = R.summary() and ok
    if ok:
        shutil.rmtree(WORK, ignore_errors=True)
    else:
        print(f"\nGiữ thư mục làm việc để xem lại: {WORK}")
    sys.exit(0 if ok else 1)
