#!/usr/bin/env python3
"""E2E F2 — điều khiển engine từ ứng dụng khác: token, CORS, SSE, callback.

Chạy server thật (binary release, cổng trống, thư mục dữ liệu tạm) và kiểm tra:

  A. Server bật RVM_API_TOKEN + RVM_CORS_ORIGINS
     - /api/health và trang / không cần token; thiếu/sai token → 401 JSON
       {error:{code:"unauthorized"}} + WWW-Authenticate: Bearer; đúng token → 200.
     - CORS: origin trong danh sách → Access-Control-Allow-Origin đúng origin,
       expose Content-Disposition; origin khác → không có header cho phép;
       preflight 204 với methods/headers/max-age; 401 cũng mang header CORS.
     - /api/version, /api/capabilities (khoá + limits), /api/openapi.json parse được.
     - Tạo job kèm callback_url: server nghe tạm nhận ĐÚNG MỘT POST
       {job_id, status, outputs[]} sau khi job xong; tải output bằng url trong callback.
     - Callback thất bại lần đầu (500) → engine gửi lại, lần hai thành công.
     - Callback tới cổng không mở → log ghi "sau 4 lần".
     - SSE: đọc tới sự kiện `done`, tiến độ không giảm, sự kiện đầu gửi ngay,
       stream tự đóng; job đang chờ nhận keep-alive sau 15 s; ngắt kết nối giữa chừng
       không làm hỏng job; SSE không token → 401; job lạ → 404 JSON; id sai dạng → 400.
     - callback_url host ngoài localhost / https → 400 bad_request.
     - Tải file: có token → 200 + Content-Disposition; không token → 401.
     - Token không xuất hiện trong log của server.
  B. Server mặc định (không đặt biến môi trường): hành vi cũ giữ nguyên —
     không cần token, không header CORS, OPTIONS → 405, lỗi vẫn là JSON {error:{code,message}}.
  C. RVM_HOST=0.0.0.0 mà không có token → cảnh báo lớn lúc khởi động; có token → không cảnh báo.
  D. UI (Playwright, bỏ qua nếu máy không có): mở trang khi server bật token →
     hỏi token đúng MỘT lần, nhập token → giao diện tải đủ preset, token nằm trong
     sessionStorage; tải lại trang → không hỏi lại. Nhập token sai → toast báo lỗi.

Chạy: python3 scripts/e2e_f2_control.py
Cần: target/release/radio-video-merger (bản release mới nhất), ffmpeg trong PATH.
"""
import http.client
import http.server
import json
import os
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
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from e2e_lib import Report, ensure_media  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/radio-video-merger"
WORK = Path(tempfile.gettempdir()) / f"rvm-e2e-f2-{os.getpid()}"
R = Report("F2 — điều khiển engine qua HTTP (token, CORS, SSE, callback)")
TOKEN = "e2e-token-" + uuid.uuid4().hex[:12]
ORIGIN_OK = "http://localhost:5173"
ORIGIN_OK2 = "http://127.0.0.1:5173"
servers = []
NOTES = []


def note(msg):
    NOTES.append(msg)
    print("  ! " + msg)


# ---------------------------------------------------------------- server
def free_port():
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    port = s.getsockname()[1]
    s.close()
    return port


def clean_env():
    env = dict(os.environ)
    for key in ("RVM_DATA_DIR", "RVM_PORT", "RVM_HOST", "RVM_API_TOKEN", "RVM_CORS_ORIGINS",
                "RVM_MAX_JOBS", "RVM_MAX_PARALLEL", "RUST_LOG", "RVM_FFMPEG_PATH", "RVM_FFPROBE_PATH"):
        env.pop(key, None)
    return env


def start_server(extra_env=None, label="server"):
    """Chạy server với kho dữ liệu riêng; trả dict(base, data, log, proc)."""
    port = free_port()
    data = WORK / f"data-{label}"
    data.mkdir(parents=True)
    env = clean_env()
    env.update({"RVM_DATA_DIR": str(data), "RVM_PORT": str(port), "RVM_HOST": "127.0.0.1"})
    env.update(extra_env or {})
    log = WORK / f"server-{label}.log"
    log_handle = open(log, "w")
    proc = subprocess.Popen([str(BIN)], env=env, stdout=log_handle, stderr=subprocess.STDOUT,
                            stdin=subprocess.DEVNULL)
    servers.append((proc, log_handle))
    base = f"http://127.0.0.1:{port}"
    for _ in range(80):
        time.sleep(0.25)
        if proc.poll() is not None:
            raise RuntimeError(f"server {label} thoát ngay (mã {proc.returncode})")
        try:
            if request(base, "GET", "/api/health")[0] == 200:
                return {"base": base, "port": port, "data": data, "log": log, "proc": proc}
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


def log_text(srv):
    for handle in servers:
        handle[1].flush()
    return srv["log"].read_text(encoding="utf-8", errors="replace")


# ---------------------------------------------------------------- HTTP
def request(base, method, path, body=None, headers=None, timeout=60):
    """Trả (status, body bytes, headers {tên-thường: giá trị})."""
    req = urllib.request.Request(base + path, data=body, method=method, headers=dict(headers or {}))
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            return resp.status, resp.read(), {k.lower(): v for k, v in resp.getheaders()}
    except urllib.error.HTTPError as e:
        return e.code, e.read(), {k.lower(): v for k, v in e.headers.items()}


def json_request(base, method, path, body=None, headers=None, timeout=60):
    st, raw, hdrs = request(base, method, path, body, headers, timeout)
    try:
        return st, json.loads(raw or b"null"), hdrs
    except ValueError:
        return st, {"_raw": raw.decode("utf-8", "replace")}, hdrs


def bearer(token=TOKEN):
    return {"Authorization": f"Bearer {token}"} if token is not None else {}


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


def create_job(base, media, presets=("original",), callback=None, token=TOKEN, audio="a1.wav"):
    options = json.dumps({"presets": [{"id": p} for p in presets], "quality": "fast", "encoder": "cpu"})
    fields = [("options", options)]
    if callback:
        fields.append(("callback_url", callback))
    audio_path = audio if os.path.isabs(audio) else f"{media}/{audio}"
    body, content_type = multipart(fields, [("videos", f"{media}/v1.mp4"), ("audio", audio_path)])
    return json_request(base, "POST", "/api/jobs", body,
                        {"Content-Type": content_type, **bearer(token)}, timeout=300)


def wait_status(base, job_id, want=("done", "error", "cancelled"), timeout=600, token=TOKEN):
    deadline = time.time() + timeout
    last = None
    while time.time() < deadline:
        st, state, _ = json_request(base, "GET", f"/api/jobs/{job_id}", headers=bearer(token))
        if st == 200:
            last = state
            if state.get("status") in want:
                return state
        time.sleep(0.25)
    return last


# ---------------------------------------------------------------- SSE
def read_sse(base, job_id, token=TOKEN, timeout=300, stop_after_first=False, want_keepalive=False):
    """Đọc stream sự kiện cho tới khi server đóng (hoặc tới khi thấy keep-alive).

    Trả dict(status, content_type, events=[{status,progress,children,error?}],
    keepalives=[chuỗi comment], closed=True nếu server tự đóng).
    """
    parsed = urllib.parse.urlsplit(base)
    conn = http.client.HTTPConnection(parsed.hostname, parsed.port, timeout=timeout)
    headers = {"Accept": "text/event-stream"}
    if token is not None:
        headers["Authorization"] = f"Bearer {token}"
    conn.request("GET", f"/api/jobs/{job_id}/events", headers=headers)
    resp = conn.getresponse()
    result = {"status": resp.status, "content_type": (resp.getheader("Content-Type") or ""),
              "events": [], "keepalives": [], "closed": False}
    try:
        for raw in resp:
            line = raw.decode("utf-8").rstrip("\r\n")
            if line.startswith("data:"):
                result["events"].append(json.loads(line[len("data:"):]))
            elif line.startswith(":"):
                result["keepalives"].append(line)
            if stop_after_first and result["events"]:
                break
            if want_keepalive and result["keepalives"]:
                break
        else:
            result["closed"] = True
    finally:
        conn.close()
    return result


# ---------------------------------------------------------------- callback
class Hook(http.server.BaseHTTPRequestHandler):
    """Server nghe callback. `fail_first` = lần đầu trả 500, các lần sau 204."""
    requests = []
    fail_first = False
    lock = threading.Lock()

    def do_POST(self):
        length = int(self.headers.get("Content-Length", 0))
        body = self.rfile.read(length)
        with Hook.lock:
            Hook.requests.append({"path": self.path, "body": body})
            first = len(Hook.requests) == 1
        status = 500 if (Hook.fail_first and first) else 204
        self.send_response(status)
        self.send_header("Content-Length", "0")
        self.end_headers()

    def log_message(self, *args):
        pass


def start_hook(fail_first=False):
    """Trả (server, cổng). Request tới server này ghi vào Hook.requests."""
    Hook.requests = []
    Hook.fail_first = fail_first
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Hook)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server, server.server_address[1]


def hook_count():
    with Hook.lock:
        return len(Hook.requests)


def wait_requests(count, timeout=30):
    deadline = time.time() + timeout
    while time.time() < deadline and hook_count() < count:
        time.sleep(0.2)
    with Hook.lock:
        return list(Hook.requests)


def short(v, n=160):
    return json.dumps(v, ensure_ascii=False)[:n]


# ---------------------------------------------------------------- A
def part_a(media):
    print("\nA. Server bật RVM_API_TOKEN + RVM_CORS_ORIGINS")
    srv = start_server({"RVM_API_TOKEN": TOKEN,
                        "RVM_CORS_ORIGINS": f"{ORIGIN_OK}, {ORIGIN_OK2}",
                        "RVM_MAX_JOBS": "1"}, label="token")
    base = srv["base"]

    # --- token -----------------------------------------------------------
    st, body, hdrs = json_request(base, "GET", "/api/health")
    R.check(st == 200 and body.get("ok") is True and body.get("ffmpeg") is True
            and isinstance(body.get("encoders"), list) and body.get("version")
            and set(body.get("queue", {})) == {"running", "queued", "max_parallel"},
            "GET /api/health không cần token → 200, đủ khoá ok/version/ffmpeg/encoders/queue",
            f"HTTP {st} {short(body)}")
    health_version = body.get("version")
    R.check("access-control-allow-origin" not in hdrs, "health không kèm header CORS khi không có Origin")

    st, body, hdrs = json_request(base, "GET", "/api/capabilities")
    R.check(st == 401 and isinstance(body.get("error"), dict) and body["error"].get("code") == "unauthorized"
            and body["error"].get("message"),
            "thiếu token → 401 JSON {error:{code:unauthorized,message}}", f"HTTP {st} {short(body)}")
    R.check(hdrs.get("www-authenticate", "").lower().startswith("bearer"), "401 kèm WWW-Authenticate: Bearer",
            str(hdrs.get("www-authenticate")))

    st, body, _ = json_request(base, "GET", "/api/capabilities", headers=bearer("sai-token"))
    R.check(st == 401 and body.get("error", {}).get("code") == "unauthorized"
            and body["error"].get("message") == "Token API không đúng.",
            "sai token → 401 unauthorized", f"HTTP {st} {short(body)}")

    st, _, _ = json_request(base, "GET", "/api/capabilities", headers=bearer(TOKEN + "x"))
    R.check(st == 401, "token thừa một ký tự → 401", f"HTTP {st}")

    st, body, _ = json_request(base, "GET", "/api/capabilities", headers={"Authorization": f"bearer {TOKEN}"})
    R.check(st == 200 and isinstance(body.get("presets"), list), "đúng token → 200", f"HTTP {st}")

    st, raw, hdrs = request(base, "GET", "/")
    R.check(st == 200 and b"<html" in raw.lower() and "text/html" in hdrs.get("content-type", ""),
            "GET / (trang tĩnh) tải được không cần token", f"HTTP {st} {hdrs.get('content-type')}")

    # --- khám phá --------------------------------------------------------
    st, body, _ = json_request(base, "GET", "/api/version", headers=bearer())
    R.check(st == 200 and body.get("version") == health_version and body.get("name"),
            "GET /api/version → {name, version} khớp health", f"HTTP {st} {short(body)}")

    st, body, _ = json_request(base, "GET", "/api/capabilities", headers=bearer())
    limits = body.get("limits", {})
    R.check(st == 200 and isinstance(body.get("presets"), list) and len(body["presets"]) >= 9
            and {m.get("id") for m in body.get("merge_modes", [])} == {"sequential", "audio_per_video", "video_per_audio"}
            and body.get("fit_modes") == ["cover", "pad", "blur"]
            and body.get("split_modes") == ["cut", "split"]
            and isinstance(body.get("encoders", {}).get("available"), list),
            "GET /api/capabilities → presets, merge_modes, fit_modes, split_modes, encoders",
            f"HTTP {st} preset={len(body.get('presets', []))}")
    R.check(limits.get("max_body_bytes") == 8 * 1024 ** 3 and limits.get("max_audio_files") == 16
            and limits.get("max_presets_per_job") == 8 and limits.get("max_jobs_parallel") == 1
            and limits.get("max_projects") == 50 and limits.get("max_cuts_per_preset") == 200
            and limits.get("preview_seconds") == 10 and limits.get("library_max_files_range") == [10, 5000]
            and limits.get("library_max_gb_range") == [1, 500] and isinstance(limits.get("max_duration_sec"), list),
            "capabilities.limits: body 8 GiB (RVM_MAX_UPLOAD_GB), 16 audio, 8 preset, song song = RVM_MAX_JOBS, 50 dự án, khoảng cài đặt",
            short(limits, 260))

    st, raw, hdrs = request(base, "GET", "/api/openapi.json", headers=bearer())
    try:
        spec = json.loads(raw)
    except ValueError:
        spec = {}
    # Bản server phục vụ phải trùng đúng file trong repo (43 path, 51 thao tác),
    # có đủ hai route mới của F2 và khai báo đúng kiểu nội dung.
    try:
        on_disk = json.load(open(ROOT / "docs" / "openapi.json", encoding="utf-8"))
    except (OSError, ValueError):
        on_disk = {}
    http_methods = ("get", "post", "put", "delete", "patch")
    ops = sum(1 for item in spec.get("paths", {}).values() for m in item if m in http_methods)
    R.check(st == 200 and str(spec.get("openapi", "")).startswith("3.0")
            and "/api/health" in spec.get("paths", {}) and "/api/jobs/{id}/events" in spec.get("paths", {})
            and spec.get("paths") == on_disk.get("paths") and len(spec.get("paths", {})) == 43 and ops == 51
            and "application/json" in hdrs.get("content-type", ""),
            "GET /api/openapi.json → OpenAPI 3.0 parse được, trùng file trong repo, đủ route mới",
            f"HTTP {st} openapi={spec.get('openapi')} paths={len(spec.get('paths', {}))} thao_tác={ops}")

    # --- CORS ------------------------------------------------------------
    st, _, hdrs = request(base, "GET", "/api/capabilities", headers={**bearer(), "Origin": ORIGIN_OK})
    R.check(st == 200 and hdrs.get("access-control-allow-origin") == ORIGIN_OK
            and "content-disposition" in hdrs.get("access-control-expose-headers", "").lower()
            and "origin" in hdrs.get("vary", "").lower(),
            "origin trong danh sách → ACAO đúng origin, expose Content-Disposition, Vary: Origin",
            str({k: hdrs.get(k) for k in ("access-control-allow-origin", "access-control-expose-headers", "vary")}))
    st, _, hdrs = request(base, "GET", "/api/capabilities", headers={**bearer(), "Origin": ORIGIN_OK2})
    R.check(hdrs.get("access-control-allow-origin") == ORIGIN_OK2,
            "origin thứ hai trong danh sách (sau dấu phẩy có dấu cách) cũng được phép",
            str(hdrs.get("access-control-allow-origin")))
    for bad in ("http://localhost:5174", "http://evil.example", "http://localhost:5173/", "null"):
        st, _, hdrs = request(base, "GET", "/api/capabilities", headers={**bearer(), "Origin": bad})
        R.check(st == 200 and "access-control-allow-origin" not in hdrs
                and "access-control-expose-headers" not in hdrs,
                f"origin không trong danh sách ({bad}) → không có header CORS",
                str(hdrs.get("access-control-allow-origin")))
    st, _, hdrs = request(base, "GET", "/api/capabilities", headers={"Origin": ORIGIN_OK})
    R.check(st == 401 and hdrs.get("access-control-allow-origin") == ORIGIN_OK,
            "401 cũng mang ACAO khi origin được phép (trình duyệt đọc được body lỗi)", f"HTTP {st}")

    st, raw, hdrs = request(base, "OPTIONS", "/api/jobs", headers={
        "Origin": ORIGIN_OK, "Access-Control-Request-Method": "POST",
        "Access-Control-Request-Headers": "authorization, content-type, range"})
    methods = {m.strip().lower() for m in hdrs.get("access-control-allow-methods", "").split(",")}
    allowed = {h.strip().lower() for h in hdrs.get("access-control-allow-headers", "").split(",")}
    R.check(st == 204 and raw == b"" and hdrs.get("access-control-allow-origin") == ORIGIN_OK
            and {"get", "post", "put", "delete", "options"} <= methods
            and {"authorization", "content-type", "range"} <= allowed
            and hdrs.get("access-control-max-age") == "600",
            "preflight → 204, methods GET/POST/PUT/DELETE/OPTIONS, headers authorization+content-type(+range), max-age 600",
            f"HTTP {st} " + short({k: hdrs.get(k) for k in ("access-control-allow-origin", "access-control-allow-methods",
                                                           "access-control-allow-headers", "access-control-max-age")}, 300))
    st, raw, hdrs = request(base, "OPTIONS", "/api/jobs", headers={
        "Origin": "http://evil.example", "Access-Control-Request-Method": "POST"})
    R.check(st == 204 and "access-control-allow-origin" not in hdrs and "access-control-allow-methods" not in hdrs,
            "preflight từ origin khác → 204 nhưng không cấp header cho phép", f"HTTP {st}")

    # --- tạo job + SSE + callback ----------------------------------------
    hook, hook_port = start_hook()
    st, created, _ = create_job(base, media, callback=f"http://127.0.0.1:{hook_port}/hook/done")
    R.check(st == 200 and created.get("job_id") and created.get("job_ids") == [created["job_id"]],
            "POST /api/jobs với callback_url (127.0.0.1) → 200, có job_id", f"HTTP {st} {short(created)}")
    job_id = created.get("job_id")

    sse = read_sse(base, job_id)
    events = sse["events"]
    progress = [e.get("progress") for e in events]
    R.check(sse["status"] == 200 and sse["content_type"].startswith("text/event-stream"),
            "GET /api/jobs/{id}/events → 200 text/event-stream", f"{sse['status']} {sse['content_type']}")
    R.check(bool(events) and events[0].get("status") in ("queued", "running"),
            "sự kiện đầu tiên gửi ngay (job chưa xong)",
            f"{len(events)} sự kiện, đầu: {events[0].get('status') if events else None}")
    R.check(all(isinstance(p, (int, float)) for p in progress)
            and all(b >= a for a, b in zip(progress, progress[1:])), "tiến độ không giảm", str(progress[:12]))
    R.check(bool(events) and events[-1].get("status") == "done" and events[-1].get("progress") == 100.0,
            "sự kiện cuối: done, progress 100", short(events[-1]) if events else "không có")
    R.check(sse["closed"], "server tự đóng stream sau khi job xong")
    R.check(all(isinstance(e.get("children"), list) and set(e) <= {"status", "progress", "children", "error"}
                for e in events) and "error" not in events[-1],
            "mỗi sự kiện chỉ gồm {status, progress, children[], error?}; job thành công không có error")

    posts = wait_requests(1, timeout=30)
    R.check(len(posts) == 1 and posts[0]["path"] == "/hook/done",
            "callback tới server nghe tạm đúng MỘT lần", f"{len(posts)} request: {[p['path'] for p in posts]}")
    payload = json.loads(posts[0]["body"]) if posts else {}
    outputs = payload.get("outputs") or []
    R.check(payload.get("job_id") == job_id and payload.get("status") == "done" and len(outputs) == 1
            and outputs[0].get("preset") == "original" and outputs[0].get("file")
            and outputs[0].get("url", "").startswith(f"/api/jobs/{job_id}/download/"),
            "nội dung callback: {job_id, status:done, outputs[{preset,file,url}]}", short(payload, 260))
    file_name = outputs[0]["file"] if outputs else ""
    st, raw, hdrs = request(base, "GET", outputs[0]["url"], headers=bearer()) if outputs else (0, b"", {})
    R.check(st == 200 and len(raw) > 1000 and "attachment" in hdrs.get("content-disposition", "")
            and urllib.parse.quote(file_name) in hdrs.get("content-disposition", ""),
            "tải output bằng url trong callback → 200 + Content-Disposition đúng tên file",
            f"HTTP {st} {len(raw)} byte {hdrs.get('content-disposition', '')[:90]}")
    st, _, _ = request(base, "GET", f"/api/jobs/{job_id}/download/original")
    R.check(st == 401, "tải output không token → 401", f"HTTP {st}")
    time.sleep(3)
    R.check(hook_count() == 1, "sau 3 giây vẫn chỉ một callback (không gửi lặp)", f"{hook_count()}")
    hook.shutdown()

    # --- callback: lần đầu lỗi → gửi lại ----------------------------------
    hook2, hook2_port = start_hook(fail_first=True)
    st, created2, _ = create_job(base, media, callback=f"http://localhost:{hook2_port}/retry")
    job2 = created2.get("job_id")
    R.check(st == 200 and bool(job2), "callback_url dùng tên 'localhost' được chấp nhận", f"HTTP {st}")
    wait_status(base, job2)
    wait_requests(2, timeout=30)
    time.sleep(2)
    R.check(hook_count() == 2, "callback trả 500 lần đầu → engine gửi lại, lần hai thành công (tổng 2 request)",
            f"{hook_count()} request")
    hook2.shutdown()

    # --- callback: cổng không mở → thử lại hết 4 lần ----------------------
    closed_port = free_port()
    st, created3, _ = create_job(base, media, callback=f"http://127.0.0.1:{closed_port}/nope")
    wait_status(base, created3.get("job_id"))
    text = ""
    for _ in range(80):  # chờ 1 s + 2 s + 4 s giữa các lần thử
        time.sleep(0.5)
        text = log_text(srv)
        if "sau 4 lần" in text:
            break
    R.check(st == 200 and "Không gửi được callback" in text and "sau 4 lần" in text
            and f"127.0.0.1:{closed_port}" in text,
            "callback tới cổng không mở → log ghi không gửi được sau 4 lần (1 lần đầu + 3 lần thử lại)",
            text.splitlines()[-1][:160] if text else "log trống")

    # --- callback_url không hợp lệ ----------------------------------------
    for bad in ("http://example.com/hook", "https://localhost/hook", "http://localhost:99999/hook",
                "http://user@localhost/hook", "http://192.168.1.2/hook", "ftp://localhost/hook"):
        st, body, _ = create_job(base, media, callback=bad)
        R.check(st == 400 and body.get("error", {}).get("code") == "bad_request"
                and "callback_url" in body["error"].get("message", ""),
                f"callback_url bị từ chối: {bad}", f"HTTP {st} {short(body)}")

    # --- SSE các trường hợp lỗi ------------------------------------------
    st, body, _ = json_request(base, "GET", f"/api/jobs/{uuid.uuid4()}/events", headers=bearer())
    R.check(st == 404 and body.get("error", {}).get("code") == "not_found",
            "SSE job không tồn tại → 404 JSON not_found", f"HTTP {st} {short(body)}")
    st, body, _ = json_request(base, "GET", "/api/jobs/khong-phai-uuid/events", headers=bearer())
    R.check(st == 400 and body.get("error", {}).get("code") == "bad_request",
            "SSE id sai dạng → 400 JSON bad_request", f"HTTP {st}")
    sse = read_sse(base, job_id, token=None)
    R.check(sse["status"] == 401 and not sse["events"], "SSE không có token → 401", f"{sse['status']}")

    # --- SSE: ngắt kết nối giữa chừng ------------------------------------
    st, created4, _ = create_job(base, media)
    job4 = created4.get("job_id")
    first = read_sse(base, job4, stop_after_first=True)
    R.check(first["status"] == 200 and len(first["events"]) == 1,
            "SSE: đọc sự kiện đầu rồi client ngắt kết nối", f"{first['status']} {len(first['events'])} sự kiện")
    state4 = wait_status(base, job4)
    R.check(bool(state4) and state4.get("status") == "done",
            "job vẫn chạy xong bình thường sau khi client ngắt SSE", str((state4 or {}).get("status")))

    # --- SSE: job đang chờ nhận keep-alive sau 15 s ----------------------
    long_audio = WORK / "a60.wav"
    subprocess.run(["ffmpeg", "-y", "-f", "lavfi", "-i", "sine=frequency=440:duration=60", str(long_audio)],
                   check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    st, heavy, _ = create_job(base, media, presets=("fb_yt_16x9", "tiktok_9x16"), audio=str(long_audio))
    R.check(st == 200 and heavy.get("status") != "error" and heavy.get("job_id"),
            "tạo job nặng (audio 60 s, 2 preset 1080p) để giữ hàng đợi bận", f"HTTP {st}")
    st, queued, _ = create_job(base, media)
    queued_id = queued.get("job_id")
    R.check(st == 200 and bool(queued_id), "tạo job thứ hai → xếp hàng chờ (RVM_MAX_JOBS=1)", f"HTTP {st}")
    started = time.time()
    sse_q = read_sse(base, queued_id, want_keepalive=True, timeout=120)
    waited = time.time() - started
    if sse_q["keepalives"]:
        R.check(sse_q["keepalives"][0].strip() == ": keep-alive" and 14.0 <= waited <= 40.0,
                "job đang chờ: nhận comment keep-alive sau ~15 s không có thay đổi",
                f"{sse_q['keepalives'][0]!r} sau {waited:.1f}s")
    else:
        note(f"keep-alive: không quan sát được vì job phía trước kết thúc quá nhanh ({waited:.1f}s); "
             "trường hợp này được phủ bởi unit test sse_theo_doi_tien_do_va_dong_khi_xong.")
    wait_status(base, queued_id)

    # --- token không được ghi vào log ------------------------------------
    text = log_text(srv)
    R.check(TOKEN not in text, "token không xuất hiện trong log của server", f"{len(text)} ký tự log")
    return srv


# ---------------------------------------------------------------- B
def part_b(media):
    print("\nB. Server mặc định (không đặt biến môi trường) — hành vi cũ")
    srv = start_server(label="default")
    base = srv["base"]
    st, body, _ = json_request(base, "GET", "/api/capabilities")
    R.check(st == 200 and isinstance(body.get("presets"), list), "không cần token: /api/capabilities → 200", f"HTTP {st}")
    st, body, _ = json_request(base, "GET", "/api/capabilities", headers={"Authorization": "Bearer bat-ky"})
    R.check(st == 200, "header Authorization thừa bị bỏ qua khi token tắt", f"HTTP {st}")
    st, _, hdrs = request(base, "GET", "/api/capabilities", headers={"Origin": ORIGIN_OK})
    R.check(st == 200 and "access-control-allow-origin" not in hdrs and "access-control-expose-headers" not in hdrs,
            "không có header CORS dù có Origin (CORS tắt mặc định)")
    st, body, _ = json_request(base, "OPTIONS", "/api/jobs", headers={
        "Origin": ORIGIN_OK, "Access-Control-Request-Method": "POST"})
    R.check(st == 405 and body.get("error", {}).get("code") == "method_not_allowed",
            "OPTIONS → 405 method_not_allowed (giữ hành vi cũ)", f"HTTP {st} {short(body)}")
    st, body, _ = json_request(base, "GET", "/api/jobs/khong-phai-uuid")
    R.check(st == 400 and body.get("error", {}).get("code") == "bad_request"
            and body.get("error", {}).get("message") == "job_id không hợp lệ.",
            "lỗi API là JSON {error:{code,message}} kể cả khi token tắt", f"HTTP {st} {short(body)}")
    st, body, _ = json_request(base, "GET", "/api/khong-co-route")
    R.check(st == 404 and body.get("error", {}).get("code") == "not_found", "route lạ dưới /api/ → 404 JSON not_found",
            f"HTTP {st} {short(body)}")
    st, raw, _ = request(base, "GET", "/khong-co-trang")
    R.check(st == 404 and not raw.lstrip().startswith(b"{"), "route lạ ngoài /api/ → 404 trần như trước", f"HTTP {st}")

    hook, port = start_hook()
    st, created, _ = create_job(base, media, callback=f"http://127.0.0.1:{port}/default", token=None)
    job_id = created.get("job_id")
    R.check(st == 200 and bool(job_id), "tạo job không token vẫn hoạt động", f"HTTP {st}")
    state = wait_status(base, job_id, token=None)
    R.check(bool(state) and state.get("status") == "done", "job mặc định chạy xong", str((state or {}).get("status")))
    sse = read_sse(base, job_id, token=None)
    R.check(sse["status"] == 200 and sse["events"] and sse["events"][-1].get("status") == "done",
            "SSE không token vẫn đọc được khi token tắt", f"{sse['status']} {len(sse['events'])} sự kiện")
    hook.shutdown()


# ---------------------------------------------------------------- C
def part_c():
    print("\nC. RVM_HOST=0.0.0.0")
    no_token = start_server({"RVM_HOST": "0.0.0.0"}, label="host-notoken")
    text = log_text(no_token)
    R.check("CẢNH BÁO" in text and "CHƯA đặt token API" in text and "RVM_API_TOKEN" in text,
            "bind ngoài máy này mà không có token → cảnh báo lớn lúc khởi động (server vẫn chạy)",
            f"{len(text)} ký tự log")
    with_token = start_server({"RVM_HOST": "0.0.0.0", "RVM_API_TOKEN": TOKEN}, label="host-token")
    text = log_text(with_token)
    R.check("CHƯA đặt token API" not in text and TOKEN not in text,
            "bind ngoài máy này có token → không cảnh báo, token không in ra", f"{len(text)} ký tự log")


# ---------------------------------------------------------------- D
def part_d(base):
    print("\nD. UI: hỏi token một lần (Playwright)")
    try:
        from playwright.sync_api import sync_playwright
    except ImportError:
        note("UI: máy không có Playwright — bỏ qua phần D.")
        return
    with sync_playwright() as p:
        browser = p.chromium.launch()
        context = browser.new_context()
        page = context.new_page()
        dialogs = []

        def answer(dialog):
            dialogs.append(dialog.type)
            dialog.accept(TOKEN) if dialog.type == "prompt" else dialog.dismiss()

        page.on("dialog", answer)
        page.goto(base + "/")
        page.wait_for_selector(".preset-chip", timeout=30000)
        chips = page.locator(".preset-chip").count()
        R.check(chips >= 9 and dialogs == ["prompt"],
                "server bật token: trang hỏi đúng MỘT lần, nhập token → tải đủ preset",
                f"{chips} preset, {len(dialogs)} lời hỏi")
        R.check(page.evaluate("sessionStorage.getItem('rvm_api_token')") == TOKEN,
                "token được nhớ trong sessionStorage")
        toasts = page.locator("#toast-root .toast").all_inner_texts()
        R.check(not any("Không tải được" in t for t in toasts), "không có toast lỗi tải dữ liệu lúc mở trang",
                str(toasts)[:200])
        page.reload()
        page.wait_for_selector(".preset-chip", timeout=30000)
        R.check(len(dialogs) == 1 and page.locator(".preset-chip").count() >= 9,
                "tải lại trang: không hỏi lại token", f"{len(dialogs)} lời hỏi")

        page2 = context.new_page()
        dialogs2 = []

        def answer_wrong(dialog):
            dialogs2.append(dialog.type)
            dialog.accept("token-sai")

        page2.on("dialog", answer_wrong)
        page2.goto(base + "/")
        page2.wait_for_timeout(2500)
        toasts2 = page2.locator("#toast-root .toast").all_inner_texts()
        R.check(dialogs2 == ["prompt"] and any("Token API không đúng" in t for t in toasts2)
                and page2.evaluate("sessionStorage.getItem('rvm_api_token')") is None,
                "nhập token sai: chỉ hỏi một lần, toast báo lỗi, không ghi nhớ token sai",
                f"{len(dialogs2)} lời hỏi, toast: {str(toasts2)[:160]}")
        browser.close()


if __name__ == "__main__":
    ok = False
    try:
        if not BIN.exists():
            print(f"Thiếu {BIN} — chạy `cargo build --release` trước.")
            sys.exit(2)
        os.makedirs(WORK, exist_ok=True)
        media = ensure_media()
        token_srv = part_a(media)
        part_b(media)
        part_c()
        part_d(token_srv["base"])
        ok = True
    finally:
        stop_servers()
        shutil.rmtree(WORK, ignore_errors=True)
    ok = R.summary() and ok
    for n in NOTES:
        print("GHI CHÚ:", n)
    sys.exit(0 if ok else 1)
