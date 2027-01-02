#!/usr/bin/env python3
"""E2E F2 — đối chiếu mục API trong README.md với server thật.

Từ bản 0.9.4 tài liệu API gộp vào README.md (mục API, gộp từ docs/API.md);
mỗi ví dụ trong mục API phải chạy được và trả về đúng như tài liệu mô tả.
Script chạy server release (thư mục dữ liệu tạm) và kiểm tra:

  1. Server mặc định (không token): các ví dụ ở mục 4–12 của tài liệu —
     dạng lỗi, health/version/capabilities, tạo job, trạng thái job, SSE,
     callback, tải/phát file, huỷ/thử lại/xoá, hàng đợi, preview, silence,
     output-names, dự án, template, kho video, cài đặt, giới hạn.
  2. Server bật token + CORS: ví dụ ở mục 2–3 (body 401, header preflight).
  3. Mã nguồn trong tài liệu (bash, python, js) ít nhất phải đúng cú pháp.

Chạy: python3 scripts/e2e_f2_api_doc.py
Cần: target/release/radio-video-merger, ffmpeg, node (phần cú pháp js bỏ qua nếu thiếu).
"""
import http.client
import json
import os
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from e2e_lib import Report, ensure_media, font_src, MEDIA  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/radio-video-merger"
DOC = (ROOT / "README.md").read_text(encoding="utf-8")
WORK = Path(tempfile.gettempdir()) / f"rvm-e2e-doc-{os.getpid()}"
R = Report("F2 — mục API trong README.md khớp server thật")
TOKEN = "doc-token-" + uuid.uuid4().hex[:8]
servers = []
HTTP_METHODS = ("get", "post", "put", "delete", "patch")
DOC_EXAMPLE_JOB = "3f6c2a10-8b1d-4e7a-9c45-2d8f6a1b0c3e"


def note(msg):
    print("  ! " + msg)


# ---------------------------------------------------------------- server
def free_port():
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    port = s.getsockname()[1]
    s.close()
    return port


def start_server(extra_env=None, label="server"):
    port = free_port()
    data = WORK / f"data-{label}"
    data.mkdir(parents=True)
    env = {k: v for k, v in os.environ.items() if not k.startswith("RVM_") and k != "RUST_LOG"}
    env.update({"RVM_DATA_DIR": str(data), "RVM_PORT": str(port), "RVM_HOST": "127.0.0.1"})
    env.update(extra_env or {})
    log = WORK / f"server-{label}.log"
    handle = open(log, "w")
    proc = subprocess.Popen([str(BIN)], env=env, stdout=handle, stderr=subprocess.STDOUT,
                            stdin=subprocess.DEVNULL)
    servers.append((proc, handle))
    base = f"http://127.0.0.1:{port}"
    for _ in range(80):
        time.sleep(0.25)
        try:
            if request(base, "GET", "/api/health")[0] == 200:
                return base
        except Exception:
            pass
    raise RuntimeError(f"server {label} không khởi động được")


def stop_servers():
    for proc, handle in servers:
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=10)
            except subprocess.TimeoutExpired:
                proc.kill()
        handle.close()


# ---------------------------------------------------------------- HTTP
def request(base, method, path, body=None, headers=None, timeout=120):
    """Trả (status, body bytes, headers {tên-thường: giá trị})."""
    req = urllib.request.Request(base + path, data=body, method=method, headers=dict(headers or {}))
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            return resp.status, resp.read(), {k.lower(): v for k, v in resp.getheaders()}
    except urllib.error.HTTPError as e:
        return e.code, e.read(), {k.lower(): v for k, v in e.headers.items()}


def jreq(base, method, path, body=None, headers=None, timeout=120):
    st, raw, hdrs = request(base, method, path, body, headers, timeout)
    try:
        data = json.loads(raw)
    except ValueError:
        data = {"<không phải JSON>": raw[:200].decode("utf-8", "replace")}
    return st, data, hdrs


def post_json(base, path, payload, headers=None):
    return jreq(base, "POST" if path != "/api/settings" else "PUT", path, json.dumps(payload).encode(),
                {"Content-Type": "application/json", **(headers or {})})


def put_json(base, path, payload, headers=None):
    return jreq(base, "PUT", path, json.dumps(payload).encode(),
                {"Content-Type": "application/json", **(headers or {})})


def multipart(fields, files):
    """fields: [(name, value)]; files: [(name, path)] → (body, content-type)."""
    boundary = "----doc" + uuid.uuid4().hex
    out = bytearray()
    for name, value in fields:
        out += f'--{boundary}\r\nContent-Disposition: form-data; name="{name}"\r\n\r\n{value}\r\n'.encode()
    for name, path in files:
        out += (f'--{boundary}\r\nContent-Disposition: form-data; name="{name}"; '
                f'filename="{Path(path).name}"\r\n').encode()
        out += b"Content-Type: application/octet-stream\r\n\r\n"
        out += Path(path).read_bytes() + b"\r\n"
    out += f"--{boundary}--\r\n".encode()
    return bytes(out), f"multipart/form-data; boundary={boundary}"


def upload(base, method, path, fields, files):
    body, ctype = multipart(fields, files)
    return jreq(base, method, path, body, {"Content-Type": ctype})


def wait_status(base, job_id, want=("done", "error", "cancelled"), timeout=600):
    deadline = time.time() + timeout
    last = None
    while time.time() < deadline:
        st, state, _ = jreq(base, "GET", f"/api/jobs/{job_id}")
        if st == 200:
            last = state
            if state.get("status") in want:
                return state
        time.sleep(0.25)
    return last


def keys(obj):
    return sorted(obj) if isinstance(obj, dict) else obj


def has_keys(obj, wanted, label):
    missing = sorted(set(wanted) - set(obj)) if isinstance(obj, dict) else ["<body không phải object>"]
    extra = sorted(set(obj) - set(wanted)) if isinstance(obj, dict) else []
    return R.check(not missing, label, f"thiếu {missing}" if missing else (f"khoá thừa: {extra}" if extra else ""))


def read_sse(base, job_id, timeout=300):
    """Trả (status, content_type, frames=[dict], closed=True nếu server tự đóng)."""
    parsed = urllib.parse.urlsplit(base)
    conn = http.client.HTTPConnection(parsed.hostname, parsed.port, timeout=timeout)
    conn.request("GET", f"/api/jobs/{job_id}/events", headers={"Accept": "text/event-stream"})
    resp = conn.getresponse()
    frames = []
    closed = False
    try:
        for raw in resp:
            line = raw.decode("utf-8").rstrip("\n")
            if line.startswith("data:"):
                frames.append(json.loads(line[len("data:"):]))
        closed = True
    except (TimeoutError, socket.timeout):
        # Hết thời gian chờ mà server vẫn giữ kết nối (job chưa kết thúc): không phải lỗi.
        pass
    finally:
        conn.close()
    return resp.status, resp.getheader("Content-Type"), frames, closed


# ---------------------------------------------------------------- callback
class Hook(BaseHTTPRequestHandler):
    posts = []

    def do_POST(self):
        length = int(self.headers.get("Content-Length", 0))
        Hook.posts.append((self.path, self.headers.get("Content-Type"), json.loads(self.rfile.read(length))))
        self.send_response(204)
        self.end_headers()

    def log_message(self, *_):
        pass


def start_hook():
    srv = ThreadingHTTPServer(("127.0.0.1", 0), Hook)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    return srv, srv.server_address[1]


def main():
    WORK.mkdir(parents=True)
    ensure_media()
    # Cùng thư mục media với e2e_lib (tôn trọng RVM_E2E_MEDIA) — ensure_media đã
    # sinh đủ file ở đó, không phụ thuộc thư mục repo.
    media = Path(MEDIA)
    version = re.search(r'^version = "([^"]+)"', (ROOT / "Cargo.toml").read_text(encoding="utf-8"), re.M).group(1)

    # ============================================================ 1. server mặc định
    print("1. Server mặc định — các ví dụ mục 4–12")
    base = start_server(label="default")

    # --- mục 4: mẫu lỗi
    st, body, _ = jreq(base, "GET", "/api/jobs/khong-phai-uuid")
    R.check(st == 400 and body == {"error": {"code": "bad_request", "message": "job_id không hợp lệ."}},
            "mục 4: GET /api/jobs/khong-phai-uuid → 400 đúng body ví dụ", f"HTTP {st} {body}")
    st, body, _ = jreq(base, "GET", f"/api/jobs/{DOC_EXAMPLE_JOB}")
    R.check(st == 404 and body == {"error": {"code": "not_found", "message": "Không tìm thấy job."}},
            "mục 4: GET /api/jobs/<uuid không tồn tại> → 404 đúng body ví dụ", f"HTTP {st} {body}")
    st, body, _ = jreq(base, "GET", "/api/route-khong-co")
    R.check(st == 404 and isinstance(body.get("error"), dict) and body["error"].get("code") == "not_found",
            "mục 4: route /api/ không tồn tại → 404 not_found JSON", f"HTTP {st} {body}")
    st, body, _ = jreq(base, "GET", "/api/jobs")
    R.check(st == 405 and body.get("error", {}).get("code") == "method_not_allowed",
            "mục 4: GET /api/jobs → 405 method_not_allowed", f"HTTP {st} {body}")

    # --- mục 5: khám phá
    st, health, _ = jreq(base, "GET", "/api/health")
    has_keys(health, ["ok", "version", "ffmpeg", "encoders", "queue"], "mục 5: /api/health đủ khoá {ok,version,ffmpeg,encoders,queue}")
    R.check(st == 200 and health.get("ok") is True and health.get("ffmpeg") is True
            and health.get("version") == version and isinstance(health.get("encoders"), list)
            and keys(health.get("queue")) == ["max_parallel", "queued", "running"],
            "mục 5: health ok/ffmpeg=true, version khớp Cargo.toml, queue{running,queued,max_parallel}",
            f"HTTP {st} {health}")
    R.check(str(health.get("version")) in DOC, "mục 5: phiên bản trong tài liệu khớp Cargo.toml", str(health.get("version")))

    st, ver, _ = jreq(base, "GET", "/api/version")
    R.check(st == 200 and ver == {"name": "Radio Video Studio", "version": version},
            "mục 5: /api/version → {name, version} đúng ví dụ", f"HTTP {st} {ver}")

    st, caps, _ = jreq(base, "GET", "/api/capabilities")
    has_keys(caps, ["presets", "merge_modes", "fit_modes", "qualities", "split_modes", "label_positions",
                    "encoders", "limits"], "mục 5: /api/capabilities đủ 8 khoá đã ghi")
    enums = {
        "merge_modes": ["sequential", "audio_per_video", "video_per_audio"],
        "fit_modes": ["cover", "pad", "blur"],
        "qualities": ["fast", "balanced", "high"],
        "split_modes": ["cut", "split"],
        "label_positions": ["top", "middle", "bottom"],
    }
    for key, want in enums.items():
        got = caps.get(key)
        got_ids = [x.get("id") if isinstance(x, dict) else x for x in got] if isinstance(got, list) else got
        R.check(sorted(got_ids or []) == sorted(want) if isinstance(got_ids, list) else got == want,
                f"mục 5: capabilities.{key} = {want}", str(got))
    R.check(isinstance(caps.get("encoders"), dict) and keys(caps["encoders"]) == ["auto", "available", "choices"],
            "mục 5: capabilities.encoders gồm {available, auto, choices}", str(caps.get("encoders")))

    lim = caps.get("limits", {})
    want_limits = {
        "max_body_bytes": 8 * 1024 ** 3, "max_audio_files": 16, "max_presets_per_job": 8,
        "max_jobs_parallel": 1, "max_projects": 50, "projects_max_gb": 10, "library_max_gb": 5,
        "library_max_files": 200, "library_max_gb_range": [1, 500], "library_max_files_range": [10, 5000],
        "max_cuts_per_preset": 200, "preview_seconds": 10,
    }
    for key, want in want_limits.items():
        R.check(lim.get(key) == want, f"mục 12: limits.{key} = {want!r}", repr(lim.get(key)))
    R.check(isinstance(lim.get("max_duration_sec"), list) and all(
        set(x) == {"preset", "max_duration_sec"} for x in lim["max_duration_sec"]),
        "mục 12: limits.max_duration_sec = [{preset, max_duration_sec}]", str(lim.get("max_duration_sec")))

    st, data, _ = jreq(base, "GET", "/api/presets")
    # width/height/safe_zone/max_duration_sec chỉ có khi preset có giá trị đó (serde bỏ qua khi None);
    # K2: tiers/default_tier/recommended_sec/limit_note/verified_at cũng tuỳ chọn.
    preset_keys = {"id", "name", "ratio", "width", "height", "fps", "note", "safe_zone", "max_duration_sec",
                  "tiers", "default_tier", "recommended_sec", "limit_note", "verified_at"}
    ok = st == 200 and isinstance(data.get("presets"), list) and data["presets"] and all(
        {"id", "name", "ratio", "fps", "note"} <= set(p) <= preset_keys for p in data["presets"])
    R.check(ok, "mục 5: /api/presets → {presets:[{id,name,ratio,fps,note, width?,height?,safe_zone?,max_duration_sec?,tiers?,default_tier?,recommended_sec?,limit_note?,verified_at?}]}",
            f"HTTP {st} {sorted(data['presets'][0]) if isinstance(data, dict) and data.get('presets') else data}")
    R.check(ok and [p["id"] for p in data["presets"]] == [p["id"] for p in caps["presets"]],
            "mục 5: preset của /api/presets và /api/capabilities giống nhau", "")

    st, data, _ = jreq(base, "GET", "/api/encoders")
    ok = st == 200 and isinstance(data.get("available"), list) and all(
        set(e) >= {"id", "label", "gpu"} for e in data["available"]) and "auto" in data
    R.check(ok, "mục 5: /api/encoders → {available:[{id,label,gpu}], auto}", f"HTTP {st} {data}")

    st, data, _ = jreq(base, "GET", "/api/fonts")
    R.check(st == 200 and isinstance(data.get("fonts"), list) and all(isinstance(f, str) for f in data["fonts"]),
            "mục 5: /api/fonts → {fonts:[…]}", f"HTTP {st} {len(data.get('fonts', [])) if isinstance(data, dict) else data}")

    st, data, _ = jreq(base, "GET", "/api/name-tokens")
    ok = st == 200 and data.get("default") == "{ten}" and [t["token"] for t in data.get("tokens", [])] == [
        "{ten}", "{preset}", "{ngay}", "{phan}", "{stt}"] and all(set(t) == {"token", "desc"} for t in data["tokens"])
    R.check(ok, "mục 5: /api/name-tokens → {tokens:[{token,desc}], default:\"{ten}\"}", f"HTTP {st} {data}")

    st, spec, _ = jreq(base, "GET", "/api/openapi.json")
    on_disk = json.loads((ROOT / "docs" / "openapi.json").read_text(encoding="utf-8"))
    ops = sum(1 for item in spec.get("paths", {}).values() for m in item if m in HTTP_METHODS)
    R.check(st == 200 and spec == on_disk and str(spec.get("openapi", "")).startswith("3.0") and ops == 57
            and len(spec.get("paths", {})) == 47,
            "mục 5: /api/openapi.json == docs/openapi.json (47 path, 57 thao tác)", f"HTTP {st} thao_tác={ops}")

    # --- mục 6.1: tạo job (2 video + audio, tiktok_9x16)
    options = json.dumps({"presets": [{"id": "tiktok_9x16"}], "volume": 80, "fade_out": 1})
    st, created, _ = upload(base, "POST", "/api/jobs",
                            [("options", options)],
                            [("videos", media / "v1.mp4"), ("videos", media / "v2.mp4"), ("audio", media / "a1.wav")])
    has_keys(created, ["job_id", "job_ids", "variants", "files", "est_bytes", "over_library_limit"],
             "mục 6.1: POST /api/jobs → {job_id, job_ids, variants, files, est_bytes, over_library_limit}")
    R.check(st == 200 and created.get("job_ids") == [created.get("job_id")] and created.get("variants") == 1
            and created.get("files") == 1 and created.get("over_library_limit") is False,
            "mục 6.1: một preset → job_ids=[job_id], variants=1, files=1", f"HTTP {st} {created}")
    job_id = created.get("job_id")

    # --- mục 6.2: trạng thái
    state = wait_status(base, job_id)
    has_keys(state, ["id", "status", "progress", "done_count", "total_count", "children", "has_zip", "encoder",
                     "preview", "label"], "mục 6.2: GET /api/jobs/{id} đủ các khoá trong ví dụ")
    child = (state.get("children") or [{}])[0]
    has_keys(child, ["key", "preset_id", "label", "status", "progress", "filename"],
             "mục 6.2: children[] = {key, preset_id, label, status, progress, filename}")
    R.check(state.get("status") == "done" and state.get("progress") == 100 and state.get("done_count") == 1
            and state.get("total_count") == 1 and state.get("has_zip") is False and state.get("preview") is False
            and state.get("label") == "Xuất video" and isinstance(state.get("seq"), int),
            "mục 6.2: job xong: progress 100, done_count=total_count=1, has_zip=false, preview=false, label, seq",
            str({k: state.get(k) for k in ("status", "progress", "done_count", "total_count", "has_zip", "preview", "label", "seq")}))
    R.check(child.get("key") == "tiktok_9x16" and child.get("preset_id") == "tiktok_9x16"
            and child.get("label") == "TikTok / Reels / Shorts" and child.get("status") == "done",
            "mục 6.2: job con tiktok_9x16 đúng key/preset_id/label", str(child))
    fname = child.get("filename", "")
    # Không gửi output_name → tên mặc định radio_<preset>_<rộng>x<cao>.mp4 (xem mục 6.2 tài liệu).
    R.check(fname == "radio_tiktok_9x16_1080x1920.mp4",
            "mục 6.2/6.3: không có output_name → radio_<preset>_<CxR>.mp4, đúng tên trong ví dụ", fname)

    # --- mục 6.3: SSE (job đã xong → một sự kiện done rồi đóng)
    st, ctype, frames, closed = read_sse(base, job_id)
    R.check(st == 200 and (ctype or "").startswith("text/event-stream") and closed and frames
            and frames[-1].get("status") == "done" and frames[-1].get("progress") == 100,
            "mục 6.3: SSE của job đã xong → một sự kiện done rồi server đóng", f"HTTP {st} {ctype} {len(frames)} khung")
    last = frames[-1] if frames else {}
    has_keys(last, ["status", "progress", "children"], "mục 6.3: khung SSE = {status, progress, children[]}")
    R.check(bool(last.get("children")) and last["children"][0].get("filename") == fname,
            "mục 6.3: sự kiện done mang children[].filename", str(last.get("children")))

    # --- mục 6.4: callback
    hook, hook_port = start_hook()
    body, ctype = multipart([("options", json.dumps({"presets": [{"id": "audio_only"}], "quality": "fast"})),
                             ("callback_url", f"http://localhost:{hook_port}/api/engine-callback")],
                            [("audio", media / "a1.wav")])
    st, cb_job, _ = jreq(base, "POST", "/api/jobs", body, {"Content-Type": ctype})
    cb_job_id = cb_job.get("job_id")
    R.check(st == 200 and cb_job_id, "mục 6.4: POST /api/jobs kèm callback_url (http://localhost) → 200", f"HTTP {st} {cb_job}")
    wait_status(base, cb_job_id)
    deadline = time.time() + 20
    while time.time() < deadline and not Hook.posts:
        time.sleep(0.2)
    has_keys(Hook.posts[0][2], ["job_id", "status", "outputs", "jobs"],
             "mục 6.4: body callback = {job_id, status, outputs[], jobs[]}") if Hook.posts else \
        R.check(False, "mục 6.4: nhận được callback", "không có request nào sau 20 s")
    if Hook.posts:
        path, ct, event = Hook.posts[0]
        R.check(path == "/api/engine-callback" and (ct or "").startswith("application/json"),
                "mục 6.4: callback POST tới đúng đường dẫn với Content-Type: application/json", f"{path} {ct}")
        out = (event.get("outputs") or [{}])[0]
        R.check(event.get("job_id") == cb_job_id and event.get("status") == "done"
                and set(out) >= {"job_id", "preset", "file", "url"}
                and out.get("job_id") == cb_job_id and out.get("preset") == "audio_only"
                and out.get("url") == f"/api/jobs/{cb_job_id}/download/audio_only",
                "mục 6.4: outputs[0] = {job_id, preset, file, url=/api/jobs/<id>/download/<preset>}", str(event))
        R.check(event.get("jobs") == [{"job_id": cb_job_id, "status": "done", "progress": 100.0}],
                "mục 6.4: jobs[] = trạng thái cuối của từng job", str(event.get("jobs")))
        st_out, raw_out, hdr_out = request(base, "GET", out.get("url", "/"))
        R.check(st_out == 200 and "attachment" in hdr_out.get("content-disposition", ""),
                "mục 6.4: GET <url trong callback> → 200 attachment", f"HTTP {st_out}")
    time.sleep(1.5)
    R.check(len(Hook.posts) == 1, "mục 6.4: callback chỉ gửi MỘT lần khi thành công", f"{len(Hook.posts)} request")
    hook.shutdown()

    # --- mục 6.5: tải và phát
    st, raw, hdrs = request(base, "GET", f"/api/jobs/{job_id}/download")
    cd = hdrs.get("content-disposition", "")
    R.check(st == 200 and "attachment" in cd and 'filename="' in cd and "filename*=UTF-8''" in cd,
            "mục 6.5: /download → 200, Content-Disposition có filename và filename*", f"HTTP {st} {cd}")
    R.check(cd.startswith(f'attachment; filename="{fname}"'), "mục 6.5: tên file trong Content-Disposition = children[].filename", cd)
    st, raw, hdrs = request(base, "GET", f"/api/jobs/{job_id}/download/tiktok_9x16")
    R.check(st == 200 and len(raw) > 1000 and fname in hdrs.get("content-disposition", ""),
            "mục 6.5: /download/tiktok_9x16 → 200 file mp4", f"HTTP {st} {len(raw)} byte")
    st, raw, hdrs = request(base, "GET", f"/api/jobs/{job_id}/stream/tiktok_9x16", headers={"Range": "bytes=0-1023"})
    R.check(st == 206 and len(raw) == 1024 and hdrs.get("content-range", "").startswith("bytes 0-1023/"),
            "mục 6.5: /stream/tiktok_9x16 với Range → 206, 1024 byte", f"HTTP {st} {len(raw)} {hdrs.get('content-range')}")

    # --- mục 6.6: huỷ, thử lại, xoá
    st, data, _ = jreq(base, "POST", f"/api/jobs/{job_id}/cancel")
    R.check(st == 200 and data.get("cancelled") is False and isinstance(data.get("note"), str),
            "mục 6.6: cancel job đã xong → {cancelled:false, note}", f"HTTP {st} {data}")
    st, data, _ = jreq(base, "POST", f"/api/jobs/{job_id}/retry")
    R.check(st == 404, "mục 6.6: retry job không lỗi → 404", f"HTTP {st} {data}")
    st, data, _ = jreq(base, "DELETE", f"/api/jobs/{job_id}")
    R.check(st == 200 and data == {"deleted": True}, "mục 6.6: DELETE /api/jobs/{id} → {deleted:true}", f"HTTP {st} {data}")

    # job đang chờ: chưa có file → /download trả 404; cancel → {cancelled:true}
    long_audio = WORK / "long.wav"
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-f", "lavfi", "-i", "sine=frequency=440:duration=60",
                    str(long_audio)], check=True)
    heavy_opts = json.dumps({"presets": [{"id": "fb_yt_16x9"}, {"id": "tiktok_9x16"}], "quality": "fast", "encoder": "cpu"})
    st, heavy, _ = upload(base, "POST", "/api/jobs", [("options", heavy_opts)],
                          [("videos", media / "v1.mp4"), ("audio", long_audio)])
    st, queued, _ = upload(base, "POST", "/api/jobs", [("options", json.dumps({"presets": [{"id": "audio_only"}]}))],
                           [("audio", media / "a1.wav")])
    qid = queued.get("job_id")
    time.sleep(1.0)
    st, state, _ = jreq(base, "GET", f"/api/jobs/{qid}")
    R.check(state.get("status") == "queued" and state.get("queue_pos") == 1,
            "mục 6.2: job đang chờ có queue_pos = 1", str({k: state.get(k) for k in ("status", "queue_pos")}))
    st, data, _ = jreq(base, "GET", f"/api/jobs/{qid}/download")
    R.check(st == 404, "mục 6.5: job chưa có file → /download trả 404", f"HTTP {st} {data}")
    st, ctype_q, frames_q, closed_q = read_sse(base, qid, timeout=5)
    R.check(st == 200 and frames_q and frames_q[0].get("status") == "queued" and not closed_q,
            "mục 6.3: job đang chờ: SSE gửi sự kiện queued đầu tiên ngay rồi giữ kết nối",
            f"HTTP {st} {len(frames_q)} khung đóng={closed_q}")
    st, data, _ = jreq(base, "POST", f"/api/jobs/{qid}/cancel")
    R.check(st == 200 and data == {"cancelled": True}, "mục 6.6: cancel job đang chờ → {cancelled:true}", f"HTTP {st} {data}")

    # --- mục 7: hàng đợi
    st, queue, _ = jreq(base, "GET", "/api/queue")
    ok = st == 200 and isinstance(queue.get("jobs"), list) and queue.get("max_jobs") == 1
    R.check(ok, "mục 7: GET /api/queue → {jobs[], max_jobs:1}", f"HTTP {st} max_jobs={queue.get('max_jobs')}")
    R.check(ok and all(set(j) >= {"id", "status", "progress", "children"} for j in queue["jobs"]),
            "mục 7: mỗi phần tử của queue.jobs đúng dạng GET /api/jobs/{id}", "")
    st, data, _ = jreq(base, "POST", "/api/queue/cancel-all")
    R.check(st == 200 and data.get("cancelled") == 1, "mục 7: POST /api/queue/cancel-all → {cancelled: 1} (job đang chạy)",
            f"HTTP {st} {data}")
    wait_status(base, heavy.get("job_id"))

    # --- mục 8: preview, silence, output-names
    body, ctype = multipart([("options", json.dumps({"presets": [{"id": "tiktok_9x16"}]})),
                             ("preset", "tiktok_9x16"), ("start_sec", "2")],
                            [("videos", media / "v1.mp4"), ("audio", media / "a1.wav")])
    st, prev, _ = jreq(base, "POST", "/api/preview", body, {"Content-Type": ctype})
    has_keys(prev, ["job_id", "preset", "start_sec", "seconds"], "mục 8.1: POST /api/preview → {job_id, preset, start_sec, seconds}")
    R.check(st == 200 and prev.get("preset") == "tiktok_9x16" and prev.get("start_sec") == 2 and prev.get("seconds") == 10,
            "mục 8.1: preview đúng preset, start_sec, seconds=10", f"HTTP {st} {prev}")
    prev_state = wait_status(base, prev.get("job_id"))
    R.check(prev_state.get("status") == "done" and prev_state.get("preview") is True,
            "mục 8.1: job preview chạy xong, preview=true", str(prev_state.get("status")) if prev_state else "None")
    st, _, _ = jreq(base, "GET", f"/api/jobs/{prev.get('job_id')}/stream/tiktok_9x16", headers={"Range": "bytes=0-99"})
    R.check(st in (200, 206), "mục 8.1: phát bản xem thử qua /stream/{preset}", f"HTTP {st}")

    body, ctype = multipart([], [("audio", media / "a1.wav")])
    st, sil, _ = jreq(base, "POST", "/api/audio-silence", body, {"Content-Type": ctype})
    has_keys(sil, ["duration", "silences", "start", "end"], "mục 8.2: POST /api/audio-silence → {duration, silences, start, end}")
    R.check(st == 200 and isinstance(sil.get("silences"), list) and all(
        isinstance(p, list) and len(p) == 2 for p in sil["silences"]) and sil.get("duration") == 8.0,
            "mục 8.2: duration=8.0, silences = [[bắt đầu, kết thúc], …]", f"HTTP {st} {sil}")

    st, names, _ = post_json(base, "/api/output-names",
                             {"output_name": "Buổi sáng", "strip": True, "presets": ["tiktok_9x16", "x_16x9"]})
    # strip: true → bỏ dấu, khoảng trắng thành "-": "Buổi sáng" → "Buoi-sang".
    want_names = {
        "stem": "Buoi-sang", "preview": "Buoi-sang", "fallback": False, "pattern": "{ten}",
        "files": [{"preset_id": "tiktok_9x16", "name": "Buoi-sang_tiktok_9x16.mp4", "parts": []},
                  {"preset_id": "x_16x9", "name": "Buoi-sang_x_16x9.mp4", "parts": []}],
        "zip": "Buoi-sang.zip",
    }
    R.check(st == 200 and names == want_names, "mục 8.3: POST /api/output-names → đúng nguyên ví dụ trong tài liệu",
            json.dumps(names, ensure_ascii=False))
    st, names, _ = post_json(base, "/api/output-names", {"output_name": "Buổi sáng", "strip": False, "presets": ["tiktok_9x16"]})
    R.check(st == 200 and names.get("stem") == "Buổi sáng" and names.get("files", [{}])[0].get("name") == "Buổi sáng.mp4",
            "mục 8.3: strip=false giữ dấu và khoảng trắng; một preset → <tên>.mp4", json.dumps(names, ensure_ascii=False))

    # --- mục 9: dự án (đủ các vai trò để kiểm role của files[])
    logo = WORK / "logo.png"
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-f", "lavfi", "-i", "color=red:s=64x64", "-frames:v", "1", str(logo)],
                   check=True)
    srt = WORK / "phu-de.srt"
    srt.write_text("1\n00:00:00,000 --> 00:00:02,000\nXin chào\n", encoding="utf-8")
    st, proj, _ = upload(base, "POST", "/api/projects",
                         [("name", "Buổi sáng"),
                          ("options", json.dumps({"presets": [{"id": "tiktok_9x16"}], "volume": 80}))],
                         [("videos", media / "v1.mp4"), ("audio", media / "a1.wav"), ("bgm", media / "a2.wav"),
                          ("subtitle", srt), ("logo", logo)])
    slug = proj.get("slug") if isinstance(proj, dict) else None
    R.check(st == 201 and slug == "buoi-sang", "mục 9: POST /api/projects → 201, slug \"buoi-sang\"", f"HTTP {st} {proj}")

    st, listing, _ = jreq(base, "GET", "/api/projects")
    has_keys(listing, ["projects", "max_projects", "max_gb", "used_bytes", "warnings"],
             "mục 9: GET /api/projects → {projects[], max_projects, max_gb, used_bytes, warnings}")
    item = (listing.get("projects") or [{}])[0]
    has_keys(item, ["slug", "name", "created_at", "updated_at", "bytes", "videos", "audios", "bgm", "subtitle", "logo", "font"],
             "mục 9: phần tử projects[] = {slug,name,created_at,updated_at,bytes,videos,audios,bgm,subtitle,logo,font}")
    R.check(listing.get("max_projects") == 50 and listing.get("max_gb") == 10 and item.get("slug") == "buoi-sang"
            and item.get("name") == "Buổi sáng" and item.get("videos") == 1 and item.get("audios") == 1
            and item.get("bgm") is True and item.get("subtitle") is True and item.get("logo") is True
            and item.get("font") is False,
            "mục 9: max_projects=50, max_gb=10, đếm videos/audios, cờ bgm/subtitle/logo/font", str(listing))

    st, detail, _ = jreq(base, "GET", "/api/projects/buoi-sang")
    has_keys(detail, ["slug", "name", "created_at", "updated_at", "inputs", "options", "bytes", "files", "errors", "warnings"],
             "mục 9: chi tiết dự án = {slug,name,created_at,updated_at,inputs,options,bytes,files[],errors,warnings}")
    files = detail.get("files") or []
    R.check(sorted({f.get("role") for f in files}) == ["audios", "bgm", "logo", "subtitle", "videos"],
            "mục 9: role của files[] là tên vai trò số nhiều (videos, audios, bgm, subtitle, logo)",
            str(sorted({f.get("role") for f in files})))
    fixed = {f.get("role"): f.get("media") for f in files if f.get("role") in ("bgm", "subtitle", "logo")}
    R.check(fixed == {"bgm": "bgm.wav", "subtitle": "subtitle.srt", "logo": "logo.png"},
            "mục 9: vai trò một file giữ phần tên theo vai trò + đuôi gốc: bgm.wav, subtitle.srt, logo.png", str(fixed))
    audio_file = next((f for f in files if f.get("url", "").endswith(".wav")), files[0] if files else {})
    has_keys(audio_file, ["role", "index", "label", "url", "bytes", "media"],
             "mục 9: files[] = {role, index, label, url, bytes, media}")
    R.check(audio_file.get("url") == "/api/projects/buoi-sang/media/audio_000.wav",
            "mục 9: url file audio đầu tiên = /api/projects/<slug>/media/audio_000.wav (đánh số từ 0)",
            str(audio_file.get("url")))
    st, raw, hdrs = request(base, "GET", audio_file.get("url", "/"))
    R.check(st == 200 and len(raw) > 1000 and "content-disposition" not in hdrs,
            "mục 9: GET url trong files[] → 200, trả file trực tiếp (không có Content-Disposition)",
            f"HTTP {st} {len(raw)} byte disposition={hdrs.get('content-disposition')}")

    st, updated, _ = upload(base, "PUT", "/api/projects/buoi-sang",
                            [("name", "Buổi sáng (v2)"), ("remove", "media/audio_000.wav")],
                            [("audio", media / "a2.wav")])
    R.check(st == 200, "mục 9: PUT đổi tên + thêm audio mới + gỡ file cũ (remove=media/audio_000.wav) → 200",
            f"HTTP {st} {str(updated)[:200]}")
    st, detail, _ = jreq(base, "GET", "/api/projects/buoi-sang")
    names = [f.get("media") for f in detail.get("files", []) if f.get("role") == "audios"]
    R.check(detail.get("name") == "Buổi sáng (v2)" and len(names) == 1,
            "mục 9: sau PUT còn đúng một file audio (role = \"audios\")", str(names))
    st, data, _ = upload(base, "PUT", "/api/projects/buoi-sang", [("remove", "audios")], [])
    R.check(st == 400 and data.get("error", {}).get("code") == "bad_request"
            and "Thiếu file audio" in data.get("error", {}).get("message", ""),
            "mục 9: remove gỡ file audio cuối cùng → 400 bad_request", f"HTTP {st} {data}")

    st, rendered, _ = jreq(base, "POST", "/api/projects/buoi-sang/render")
    has_keys(rendered, ["job_id", "job_ids", "variants", "files", "est_bytes", "over_library_limit", "project"],
             "mục 9: POST /api/projects/{slug}/render → dạng POST /api/jobs + khoá project")
    wait_status(base, rendered.get("job_id"))
    st, data, _ = jreq(base, "DELETE", "/api/projects/buoi-sang")
    R.check(st == 200, "mục 9: DELETE /api/projects/{slug}", f"HTTP {st} {data}")

    # --- mục 10: template (logo.png đã sinh ở mục 9)
    font = font_src()
    files = [("logo", logo)] + ([("font", font)] if font else [])
    st, tmpl, _ = upload(base, "PUT", "/api/templates/kenh-am-nhac",
                         [("template", json.dumps({"version": 1, "name": "Kênh Âm nhạc",
                                                   "options": {"presets": [{"id": "tiktok_9x16"}], "volume": 90}}))], files)
    R.check(st in (200, 201), "mục 10: PUT /api/templates/{slug} → 2xx", f"HTTP {st} {str(tmpl)[:160]}")
    st, listing, _ = jreq(base, "GET", "/api/templates")
    has_keys(listing, ["templates", "warnings"], "mục 10: GET /api/templates → {templates[], warnings}")
    titem = (listing.get("templates") or [{}])[0]
    has_keys(titem, ["slug", "name", "version", "created_at", "updated_at", "has_logo", "has_font"],
             "mục 10: templates[] = {slug,name,version,created_at,updated_at,has_logo,has_font}")
    R.check(titem.get("slug") == "kenh-am-nhac" and titem.get("name") == "Kênh Âm nhạc" and titem.get("version") == 1
            and titem.get("has_logo") is True and titem.get("has_font") is bool(font),
            "mục 10: template lưu đúng tên, version, has_logo, has_font", str(titem))
    st, tdetail, _ = jreq(base, "GET", "/api/templates/kenh-am-nhac")
    # summary được serde flatten: các trường của templates[] nằm ngang cấp với font_name, options.
    has_keys(tdetail, ["slug", "name", "version", "created_at", "updated_at", "has_logo", "has_font",
                       "font_name", "options"],
             "mục 10: GET /api/templates/{slug} = templates[] + font_name + options (ngang cấp)")
    R.check(tdetail.get("slug") == "kenh-am-nhac" and tdetail.get("options", {}).get("audio", {}).get("volume") == 90.0
            and "volume" not in tdetail.get("options", {}) and (tdetail.get("font_name") is not None) == bool(font),
            "mục 10: slug, options theo dạng lồng (options.audio.volume=90), font_name",
            str({k: tdetail.get(k) for k in ("slug", "font_name")}) + f" audio={tdetail.get('options', {}).get('audio')}")
    st, raw, hdrs = request(base, "GET", "/api/templates/kenh-am-nhac/logo")
    R.check(st == 200 and raw[:8] == b"\x89PNG\r\n\x1a\n" and hdrs.get("content-type", "").startswith("image/png")
            and "content-disposition" not in hdrs,
            "mục 10: GET /api/templates/{slug}/logo → trả png trực tiếp (không có Content-Disposition)",
            f"HTTP {st} {len(raw)} byte {hdrs.get('content-type')}")
    if font:
        st, raw, hdrs = request(base, "GET", "/api/templates/kenh-am-nhac/font")
        R.check(st == 200 and len(raw) > 1000 and Path(font).name in hdrs.get("content-disposition", ""),
                "mục 10: GET /api/templates/{slug}/font → file font, tên gốc trong Content-Disposition",
                f"HTTP {st} {len(raw)} byte {hdrs.get('content-disposition')}")
    st, data, _ = jreq(base, "DELETE", "/api/templates/kenh-am-nhac")
    R.check(st == 200, "mục 10: DELETE /api/templates/{slug}", f"HTTP {st} {data}")
    st, _, _ = jreq(base, "GET", "/api/templates/kenh-am-nhac")
    R.check(st == 404, "mục 10: template đã xoá → 404", f"HTTP {st}")

    # --- mục 11: kho video và cài đặt
    st, lib, _ = jreq(base, "GET", "/api/library")
    has_keys(lib, ["items", "total"], "mục 11: GET /api/library → {items[], total}")
    litem = next((i for i in lib.get("items", []) if i.get("preset_id") == "audio_only"), (lib.get("items") or [{}])[0])
    has_keys(litem, ["job_id", "preset_id", "file", "display_name", "size", "modified", "url_stream", "url_download"],
             "mục 11: items[] = {job_id,preset_id,file,display_name,size,modified,url_stream,url_download}")
    R.check(litem.get("file") == f"{litem.get('preset_id')}__{litem.get('display_name')}",
            "mục 11: file = <preset_id>__<display_name>", str(litem.get("file")))
    st, raw, hdrs = request(base, "GET", litem.get("url_download", "/"))
    R.check(st == 200 and len(raw) > 1000 and "attachment" in hdrs.get("content-disposition", ""),
            "mục 11: GET url_download → 200 attachment", f"HTTP {st}")
    st, _, hdrs = request(base, "GET", litem.get("url_stream", "/"), headers={"Range": "bytes=0-99"})
    R.check(st in (200, 206), "mục 11: GET url_stream (Range) → 200/206", f"HTTP {st}")
    st, data, _ = jreq(base, "DELETE",
                       f"/api/library/{litem.get('job_id')}/{litem.get('preset_id')}?file={urllib.parse.quote(litem.get('file', ''))}")
    R.check(st == 200 and data == {"deleted": True}, "mục 11: DELETE file trong kho → {deleted:true}", f"HTTP {st} {data}")
    st, cleanup, _ = jreq(base, "POST", "/api/library/cleanup")
    has_keys(cleanup, ["deleted", "freed_bytes", "kept_bytes", "kept_files", "warnings"],
             "mục 11: POST /api/library/cleanup → {deleted,freed_bytes,kept_bytes,kept_files,warnings}")

    st, settings, _ = jreq(base, "GET", "/api/settings")
    has_keys(settings, ["library_max_gb", "library_max_files", "library_used_bytes", "library_used_files"],
             "mục 11: GET /api/settings → 4 khoá")
    st, data, _ = put_json(base, "/api/settings", {"library_max_gb": 10, "library_max_files": 500})
    R.check(st == 200 and data == {"ok": True, "library_max_gb": 10, "library_max_files": 500},
            "mục 11: PUT /api/settings → đúng ví dụ", f"HTTP {st} {data}")

    # ============================================================ 2. server bật token + CORS
    print("\n2. Server bật RVM_API_TOKEN + RVM_CORS_ORIGINS — các ví dụ mục 2–3")
    tbase = start_server({"RVM_API_TOKEN": TOKEN, "RVM_CORS_ORIGINS": "http://localhost:5173"}, label="token")
    auth = {"Authorization": f"Bearer {TOKEN}"}

    st, body, hdrs = jreq(tbase, "GET", "/api/capabilities")
    R.check(st == 401 and body == {"error": {"code": "unauthorized",
                                             "message": "Cần token API: đặt header Authorization: Bearer <token> (token lấy từ RVM_API_TOKEN)."}}
            and hdrs.get("www-authenticate", "").startswith("Bearer"),
            "mục 2: thiếu token → 401 đúng body ví dụ + WWW-Authenticate: Bearer", f"HTTP {st} {body}")
    st, body, _ = jreq(tbase, "GET", "/api/capabilities", headers={"Authorization": "Bearer sai-roi"})
    R.check(st == 401 and body == {"error": {"code": "unauthorized", "message": "Token API không đúng."}},
            "mục 2: sai token → 401 đúng body ví dụ", f"HTTP {st} {body}")
    st, body, _ = jreq(tbase, "GET", "/api/capabilities", headers=auth)
    R.check(st == 200 and isinstance(body.get("presets"), list), "mục 2: đúng token → 200", f"HTTP {st}")
    st, body, _ = jreq(tbase, "GET", "/api/health")
    R.check(st == 200 and body.get("ok") is True, "mục 2: /api/health không cần token", f"HTTP {st}")
    st, raw, hdrs = request(tbase, "GET", "/")
    R.check(st == 200 and "text/html" in hdrs.get("content-type", ""), "mục 2: GET / (trang giao diện) tải được không cần token", f"HTTP {st}")

    st, raw, hdrs = request(tbase, "OPTIONS", "/api/jobs", headers={
        "Origin": "http://localhost:5173", "Access-Control-Request-Method": "POST",
        "Access-Control-Request-Headers": "authorization, content-type"})
    want_hdrs = {
        "access-control-allow-origin": "http://localhost:5173",
        "access-control-allow-methods": "GET, POST, PUT, DELETE, OPTIONS",
        "access-control-allow-headers": "authorization, content-type",
        "access-control-max-age": "600", "vary": "Origin",
    }
    got = {k: hdrs.get(k) for k in want_hdrs}
    R.check(st == 204 and not raw and got == want_hdrs, "mục 3: preflight → 204, đúng 5 header trong ví dụ",
            f"HTTP {st} {got}")
    st, raw, hdrs = request(tbase, "GET", "/api/capabilities", headers={**auth, "Origin": "http://localhost:5173"})
    R.check(st == 200 and hdrs.get("access-control-allow-origin") == "http://localhost:5173"
            and hdrs.get("access-control-expose-headers") == "Content-Disposition" and hdrs.get("vary") == "Origin",
            "mục 3: request thường từ origin được phép → ACAO, Expose Content-Disposition, Vary", str(hdrs.get("access-control-allow-origin")))
    st, raw, hdrs = request(tbase, "OPTIONS", "/api/jobs", headers={
        "Origin": "http://example.com", "Access-Control-Request-Method": "POST"})
    R.check(st == 204 and "access-control-allow-origin" not in hdrs,
            "mục 3: origin ngoài danh sách → preflight 204 nhưng không có Access-Control-Allow-Origin", f"HTTP {st} {hdrs.get('access-control-allow-origin')}")

    # ============================================================ 3. cú pháp mã nguồn trong tài liệu
    print("\n3. Mã nguồn trong tài liệu")
    blocks = re.findall(r"^```(\w+)\n(.*?)^```", DOC, re.S | re.M)
    bash_blocks = [b for lang, b in blocks if lang == "bash"]
    py_blocks = [b for lang, b in blocks if lang == "python"]
    js_blocks = [b for lang, b in blocks if lang == "js"]
    ok_bash = True
    for i, block in enumerate(bash_blocks):
        path = WORK / f"block-{i}.sh"
        path.write_text(block, encoding="utf-8")
        res = subprocess.run(["bash", "-n", str(path)], capture_output=True, text=True)
        if res.returncode != 0:
            ok_bash = False
            print("    bash lỗi:", res.stderr.strip()[:200])
    R.check(ok_bash and len(bash_blocks) >= 10, f"bash: {len(bash_blocks)} khối lệnh curl đều đúng cú pháp (bash -n)", "")
    ok_py = True
    for i, block in enumerate(py_blocks):
        path = WORK / f"block-{i}.py"
        path.write_text(block, encoding="utf-8")
        res = subprocess.run([sys.executable, "-m", "py_compile", str(path)], capture_output=True, text=True)
        if res.returncode != 0:
            ok_py = False
            print("    python lỗi:", res.stderr.strip()[:200])
    R.check(ok_py and len(py_blocks) == 2, f"python: {len(py_blocks)} khối (đọc SSE, server nhận callback) đều biên dịch được", "")
    if shutil.which("node"):
        ok_js = True
        for i, block in enumerate(js_blocks):
            path = WORK / f"block-{i}.js"
            path.write_text(block, encoding="utf-8")
            res = subprocess.run(["node", "--check", str(path)], capture_output=True, text=True)
            if res.returncode != 0:
                ok_js = False
                print("    js lỗi:", res.stderr.strip()[:200])
        R.check(ok_js and len(js_blocks) == 2, f"js: {len(js_blocks)} khối (fetch + SSE, tải file) đều đúng cú pháp (node --check)", "")
    else:
        note("máy không có node: bỏ qua kiểm cú pháp khối js")

    # mọi route trong bảng mục 14 và các ví dụ curl đều có trong openapi.json
    paths = set(on_disk["paths"])
    curl_paths = set()
    for block in bash_blocks:
        for m in re.finditer(r"\$BASE(/[\w/{}/.-]*)", block):
            p = m.group(1)
            if p and not p.endswith("/") and "$" not in p.split("/")[-1]:
                curl_paths.add(p)
    strange = sorted(p for p in curl_paths if p not in paths and p.split("/")[2] not in ("jobs", "projects", "templates", "library"))
    R.check(not strange and len(curl_paths) >= 20, "mọi đường dẫn $BASE/… trong lệnh curl đều là route có thật",
            f"{len(curl_paths)} đường dẫn, lạ: {strange}")

    ok = R.summary()
    stop_servers()
    shutil.rmtree(WORK, ignore_errors=True)
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    try:
        main()
    finally:
        stop_servers()
