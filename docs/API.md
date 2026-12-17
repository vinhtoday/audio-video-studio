# Tài liệu API HTTP

Engine (Radio Video Studio) là một server HTTP duy nhất; mọi tính năng của giao diện đều đi qua các route `/api/*` dưới đây, nên một ứng dụng khác — trình dựng chạy ở `localhost:5173`, script, cron — có thể điều khiển engine y như người dùng bấm trong UI.

- **Base URL mặc định:** `http://127.0.0.1:3000` (đổi bằng `RVM_PORT` / `RVM_HOST`).
- **Dữ liệu:** JSON cho mọi phản hồi và mọi lỗi. Body của `POST /api/jobs`, `POST /api/preview`, template và dự án là `multipart/form-data`.
- **Bản mô tả dành cho máy đọc:** `GET /api/openapi.json` (OpenAPI 3.0), nhúng thẳng vào binary và có unit test khớp từng route của server với tài liệu. File này là bản đọc dành cho người, kèm lệnh `curl` chạy được cho từng nhóm.

Các ví dụ dùng hai biến shell, đặt một lần lúc đầu phiên làm việc:

```bash
BASE=http://127.0.0.1:3000
RVM_TOKEN='<giá trị đã đặt cho RVM_API_TOKEN>'   # chỉ cần khi server bật token
JOB_ID='<job_id trả về bởi POST /api/jobs>'
```

## 1. Bật điều khiển từ ứng dụng khác (mặc định tắt)

Hai biến môi trường dưới đây **mặc định đều tắt**: không đặt gì thì server giữ nguyên hành vi cũ (không CORS, không token).

| Biến | Mặc định | Ý nghĩa |
| --- | --- | --- |
| `RVM_API_TOKEN` | trống = tắt | Khi đặt, mọi route `/api/*` (trừ `/api/health`) yêu cầu header `Authorization: Bearer <token>`. |
| `RVM_CORS_ORIGINS` | trống = tắt | Danh sách origin được phép gọi chéo origin, cách nhau bằng dấu phẩy, vd `http://localhost:5173,http://127.0.0.1:5173`. Không hỗ trợ `*`. |
| `RVM_HOST` | `127.0.0.1` | Địa chỉ bind. Khác loopback (vd `0.0.0.0`) mà chưa đặt `RVM_API_TOKEN` thì server in **cảnh báo lớn** lúc khởi động nhưng vẫn chạy. |

```bash
# Trình dựng Vite ở localhost:5173 gọi engine; engine chỉ nhận request có token.
RVM_API_TOKEN='mot-chuoi-bi-mat-du-dai' \
RVM_CORS_ORIGINS='http://localhost:5173' \
RVM_PORT=3000 ./radio-video-merger
```

Token không bao giờ được ghi vào log. Token là chuỗi tuỳ ý; server so sánh bằng hàm so sánh hằng thời gian (`subtle`), nên thời gian phản hồi không tiết lộ chữ nào của token đúng.

## 2. Xác thực bằng token

Gắn header `Authorization: Bearer <token>` vào mọi request `/api/*`, trừ `GET /api/health`. Thiếu hoặc sai token trả `401` kèm header `WWW-Authenticate: Bearer`:

```bash
# Thiếu token → 401
curl -s $BASE/api/capabilities
# {"error":{"code":"unauthorized","message":"Cần token API: đặt header Authorization: Bearer <token> (token lấy từ RVM_API_TOKEN)."}}

# Sai token → 401
curl -s -H "Authorization: Bearer sai-roi" $BASE/api/capabilities
# {"error":{"code":"unauthorized","message":"Token API không đúng."}}

# Đúng token → 200
curl -s -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/capabilities

# Health không cần token
curl -s $BASE/api/health
```

Trang giao diện (`GET /`) và tài nguyên tĩnh (`GET /static/{*path}` — css/js nhúng sẵn trong binary, MIME đúng, `Cache-Control` + `ETag` theo hash nội dung, hỗ trợ `If-None-Match` → `304`; chép file exe sang thư mục khác vẫn chạy đủ) không cần token.

Trang giao diện (`GET /`) vẫn tải được khi bật token. Nếu UI nhận `401`, nó hỏi token một lần, lưu vào `sessionStorage` (mất khi đóng tab) và gửi kèm mọi request sau đó.

## 3. CORS

Chỉ bật khi `RVM_CORS_ORIGINS` khác rỗng. Origin trong request được so khớp **chính xác** với một origin trong danh sách (scheme + host + cổng, không phân biệt hoa/thường); không có `*`, không có tiền tố.

| Header trên phản hồi | Khi nào có |
| --- | --- |
| `Access-Control-Allow-Origin: <origin đã gửi>` | Request mang `Origin` nằm trong danh sách — kể cả request thường, preflight và cả phản hồi lỗi (401, 404…). |
| `Access-Control-Expose-Headers: Content-Disposition` | Như trên — để JavaScript của origin được phép đọc tên file khi tải về. |
| `Vary: Origin` | Khi CORS bật. |

Preflight (`OPTIONS` + header `Origin`) trả `204` không body:

```bash
curl -s -i -X OPTIONS $BASE/api/jobs \
  -H "Origin: http://localhost:5173" \
  -H "Access-Control-Request-Method: POST" \
  -H "Access-Control-Request-Headers: authorization, content-type"
```

```
HTTP/1.1 204 No Content
Access-Control-Allow-Origin: http://localhost:5173
Access-Control-Allow-Methods: GET, POST, PUT, DELETE, OPTIONS
Access-Control-Allow-Headers: authorization, content-type
Access-Control-Max-Age: 600
Vary: Origin
```

- Origin **không** nằm trong danh sách: phản hồi không có header `Access-Control-*` (trình duyệt sẽ chặn response); preflight vẫn trả `204` nhưng không cấp quyền gì.
- Khi `RVM_CORS_ORIGINS` trống thì `OPTIONS` không được xử lý riêng (trả `405` như trước đây).
- `Access-Control-Allow-Headers` luôn gồm `authorization` và `content-type`, cộng thêm những header an toàn mà preflight hỏi tới (`range`, `accept`, `last-event-id`, `x-requested-with`, `cache-control`).

```bash
# Origin khác danh sách → không có Access-Control-Allow-Origin
curl -s -i -X OPTIONS $BASE/api/jobs -H "Origin: http://example.com" \
  -H "Access-Control-Request-Method: POST"
```

## 4. Mẫu lỗi chung

Mọi lỗi API trả về đúng một dạng JSON, kèm mã HTTP tương ứng:

```json
{ "error": { "code": "bad_request", "message": "job_id không hợp lệ." } }
```

`code` là chuỗi ổn định để chương trình phân nhánh; `message` là lời giải thích bằng tiếng Việt dành cho người dùng.

| HTTP | `code` | Nghĩa |
| --- | --- | --- |
| 400 | `bad_request` | Thiếu field, options sai, file không đọc được, `callback_url` không hợp lệ, id không đúng dạng… |
| 401 | `unauthorized` | Thiếu hoặc sai token API. |
| 403 | `forbidden` | Bị cấm (chỉ do framework sinh ra). |
| 404 | `not_found` | Job/template/dự án/file không tồn tại, hoặc route `/api/…` không có. |
| 405 | `method_not_allowed` | Dùng sai phương thức, vd `GET /api/jobs`. |
| 409 | `conflict` | Kho dự án đã đủ 50 dự án. |
| 413 | `payload_too_large` | Body vượt giới hạn (xem mục 12). |
| 415 | `unsupported_media_type` | `Content-Type` không đúng loại route yêu cầu. |
| 507 | `disk_full` | Không đủ chỗ: đĩa không còn `tổng input × 3` để render, hoặc kho dự án vượt `RVM_PROJECTS_MAX_GB`. |
| 500 | `internal` | Lỗi không lường trước của server. |

Lỗi do framework tự sinh (không qua handler của engine) cũng được đổi về đúng dạng JSON này trên mọi route `/api/*`.

```bash
curl -s $BASE/api/jobs/khong-phai-uuid -H "Authorization: Bearer $RVM_TOKEN"
# {"error":{"code":"bad_request","message":"job_id không hợp lệ."}}

curl -s $BASE/api/jobs/00000000-0000-0000-0000-000000000000 -H "Authorization: Bearer $RVM_TOKEN"
# {"error":{"code":"not_found","message":"Không tìm thấy job."}}
```

Một route `/api/…` không tồn tại cũng trả `404 not_found` với cùng dạng JSON này.

Riêng **job đã xếp hàng nhưng thất bại khi render** không báo bằng HTTP: lỗi nằm trong trạng thái job (mục 6.2) — `error` là thông điệp, `error_code` là `ffmpeg_failed` (render/encoder/hết đĩa giữa chừng) hoặc `invalid_input` (file đầu vào hoặc preset không hợp lệ).

## 5. Khám phá engine

Gọi các route này trước khi gửi job để biết engine có đang chạy, phiên bản nào, hỗ trợ gì và giới hạn bao nhiêu.

| Method | Endpoint | Trả về |
| --- | --- | --- |
| `GET` | `/api/health` | `{ok, version, ffmpeg, encoders[], queue:{running, queued, max_parallel}}` — không cần token. |
| `GET` | `/api/version` | `{name, version}`. |
| `GET` | `/api/capabilities` | Preset, chế độ ghép, các tuỳ chọn được hỗ trợ và mọi giới hạn (mục 12). |
| `GET` | `/api/openapi.json` | Tài liệu OpenAPI 3.0 của chính API này. |

```bash
curl -s $BASE/api/health
# {"ok":true,"version":"0.9.2","ffmpeg":true,"encoders":["libx264"],"queue":{"running":0,"queued":0,"max_parallel":1}}

curl -s -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/version
# {"name":"Radio Video Studio","version":"0.9.2"}

curl -s -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/capabilities
curl -s -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/openapi.json | python3 -m json.tool > openapi.json
```

`ok` bằng `true` khi máy có cả `ffmpeg` và `ffprobe`. `encoders` là tên các encoder video máy này dò được (tuỳ máy). `queue` đếm job đang chạy và đang chờ; `max_parallel` là số job chạy cùng lúc (`RVM_MAX_JOBS`).

`GET /api/capabilities` gồm các khoá: `presets` (danh sách preset đầy đủ), `merge_modes` (`sequential`, `audio_per_video`, `video_per_audio`), `fit_modes` (`cover`, `pad`, `blur`), `qualities` (`fast`, `balanced`, `high`), `split_modes` (`cut`, `split`), `label_positions` (`top`, `middle`, `bottom`), `encoders` (`available[]`, `auto`, `choices[]`) và `limits`.

Ba route phụ trợ cho form nhập liệu:

```bash
curl -s -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/presets      # {presets:[{id,name,ratio,width,height,fps,note,safe_zone,max_duration_sec,tiers,default_tier,recommended_sec,limit_note,verified_at}]}
curl -s -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/encoders     # {available:[{id,label,gpu}], auto}
curl -s -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/fonts        # {fonts:["…"]}
curl -s -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/name-tokens  # {tokens:[{token,desc}], default:"{ten}"}
```

## 6. Tạo job và đọc kết quả

### 6.1 `POST /api/jobs` — tạo job

Body `multipart/form-data`:

| Field | Kiểu | Bắt buộc | Ý nghĩa |
| --- | --- | --- | --- |
| `videos` | file, lặp lại | Có (trừ khi chỉ xuất `audio_only`) | Các clip video theo thứ tự xuất hiện. |
| `audio` | file, lặp lại | Có | File audio radio, tối đa 16 file (nối tiếp nhau). |
| `options` | text (JSON) | Có | Tuỳ chọn xuất. |
| `subtitle` | file | Không | File phụ đề `.srt`. |
| `logo` | file | Không | Logo kênh (png/jpg/webp/gif/bmp). |
| `bgm` | file | Không | Nhạc nền. |
| `font` | file, lặp lại | Không | Font upload dùng cho chữ/phụ đề. |
| `callback_url` | text | Không | URL nhận thông báo khi job kết thúc (mục 6.4). |

`options` tối thiểu chỉ cần `presets`; các trường khác có giá trị mặc định:

```json
{
  "presets": [ { "id": "tiktok_9x16" } ],
  "volume": 80,
  "fade_out": 1,
  "fit_mode": "pad",
  "encoder": "auto"
}
```

Các khoá âm thanh nhận cả hai dạng: phẳng ở gốc (`volume`, `fade_out`, `fast_mode`, `quality` — dạng giao diện gửi lên, như ví dụ trên) hoặc lồng trong `audio: {volume, fade_out, fast_mode, quality, encoder}`; nếu gửi cả hai thì dạng lồng thắng. Khi engine trả `options` trở lại (chi tiết dự án, template) thì luôn ở dạng lồng `audio`. Các khoá còn lại (`fit_mode`, `text`, `subtitle`, `watermark`, `split`, `mix`, `audio_trim`, `output_name`, `output_pattern`…) đúng như giao diện gửi lên; schema nằm trong `GET /api/openapi.json` (`components.schemas.JobUpload`), danh sách preset và encoder nhận được lấy từ `GET /api/capabilities`.

```bash
curl -s -X POST $BASE/api/jobs \
  -H "Authorization: Bearer $RVM_TOKEN" \
  -F "videos=@clip1.mp4" \
  -F "videos=@clip2.mp4" \
  -F "audio=@radio.mp3" \
  -F 'options={"presets":[{"id":"tiktok_9x16"}],"volume":80,"fade_out":1}' \
  -F "callback_url=http://127.0.0.1:5173/api/engine-callback"
```

```json
{
  "job_id": "3f6c2a10-8b1d-4e7a-9c45-2d8f6a1b0c3e",
  "job_ids": ["3f6c2a10-8b1d-4e7a-9c45-2d8f6a1b0c3e"],
  "variants": 1,
  "files": 1,
  "est_bytes": 188743680,
  "over_library_limit": false
}
```

- `job_id` là job cha; `job_ids` gồm cả các job anh em khi dùng chế độ ghép — mỗi phần tử là một job độc lập, theo dõi và tải về riêng.
- `variants` là số bộ file của lần xuất này; `files` và `est_bytes` là ước tính số file và dung lượng kết quả.
- `over_library_limit: true` nghĩa là kết quả sẽ vượt giới hạn kho video, nên file cũ nhất trong kho sẽ bị dọn.
- `fast_mode_note` xuất hiện khi engine phải tắt chế độ nhanh (có chữ, phụ đề hoặc watermark).

### 6.2 `GET /api/jobs/{id}` — trạng thái (poll)

```bash
curl -s -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/jobs/$JOB_ID
```

```json
{
  "id": "3f6c2a10-8b1d-4e7a-9c45-2d8f6a1b0c3e",
  "status": "running",
  "progress": 42.5,
  "done_count": 0,
  "total_count": 1,
  "children": [
    {
      "key": "tiktok_9x16",
      "preset_id": "tiktok_9x16",
      "label": "TikTok / Reels / Shorts",
      "status": "running",
      "progress": 85.0
    }
  ],
  "has_zip": false,
  "encoder": "libx264",
  "preview": false,
  "label": "Xuất video",
  "seq": 12
}
```

- `status` của job và của từng job con: `queued`, `running`, `done`, `error`, `cancelled`. `progress` là số thực 0–100 và không bao giờ giảm.
- `done_count`/`total_count` đếm job con đã xong. `key` của job con bằng `preset_id`, hoặc `<preset_id>.phan<N>` khi preset được chia phần (lúc đó có thêm `part: {index, total, start, end}`).
- `children[].filename` chỉ xuất hiện khi job con đã có file kết quả. Không gửi `output_name` thì file mang tên mặc định `radio_<preset_id>_<rộng>x<cao>.mp4` (preset không có kích thước đầu ra cố định, vd `original`, `audio_only`: `radio_<preset_id>.<đuôi>`, như `radio_original.mp4`, `radio_audio_only.mp3`), gom zip thành `radio_outputs.zip`; các ví dụ trên dùng tên mặc định này.
- Khi job lỗi: `error` là thông điệp, `error_code` là `ffmpeg_failed` hoặc `invalid_input`.
- `queue_pos` (vị trí trong hàng đợi, từ 1) chỉ có khi job đang chờ; `notes` là mảng ghi chú, vd encoder GPU không dùng được nên rơi về CPU.

### 6.3 `GET /api/jobs/{id}/events` — Server-Sent Events

Thay vì hỏi lại trạng thái mỗi nửa giây, hãy mở một kết nối SSE: server gửi một sự kiện mỗi khi trạng thái job đổi.

```bash
curl -N -s -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/jobs/$JOB_ID/events
```

```
data: {"status":"running","progress":42.5,"children":[{"key":"tiktok_9x16","preset_id":"tiktok_9x16","label":"TikTok / Reels / Shorts","status":"running","progress":85.0}]}

data: {"status":"done","progress":100.0,"children":[{"key":"tiktok_9x16","preset_id":"tiktok_9x16","label":"TikTok / Reels / Shorts","status":"done","progress":100.0,"filename":"radio_tiktok_9x16_1080x1920.mp4"}]}

```

Mỗi khung có dạng `data: <JSON>\n\n` với các khoá `status`, `progress`, `children[]` (đúng cấu trúc `children` của mục 6.2) và `error` khi job có lỗi.

- Sự kiện đầu tiên được gửi ngay khi mở kết nối; sau đó chỉ gửi khi trạng thái đổi (server kiểm tra mỗi 250 ms).
- Không có gì đổi trong 15 giây thì server gửi dòng comment `: keep-alive` để proxy và trình duyệt không đóng kết nối.
- Server đóng kết nối ngay sau sự kiện có `status` là `done`, `error` hoặc `cancelled`, hoặc khi job bị xoá. Client ngắt kết nối thì tài nguyên phía server được giải phóng ngay.
- Job không tồn tại trả `404`; id sai dạng trả `400`.

Đọc stream bằng Python (`http.client`, không cần thư viện ngoài):

```python
import http.client, json

conn = http.client.HTTPConnection("127.0.0.1", 3000, timeout=60)
conn.request("GET", f"/api/jobs/{JOB_ID}/events",
             headers={"Authorization": f"Bearer {TOKEN}"})
resp = conn.getresponse()
for raw in resp:
    line = raw.decode("utf-8").strip()
    if line.startswith("data:"):
        state = json.loads(line[len("data:"):])
        print(state["status"], state["progress"])
```

### 6.4 `callback_url` — thông báo khi job kết thúc

Gửi kèm field `callback_url` khi tạo job. Khi **mọi job của request đã kết thúc** (xong, lỗi hoặc huỷ), engine POST một lần tới URL đó với `Content-Type: application/json`:

```json
{
  "job_id": "3f6c2a10-8b1d-4e7a-9c45-2d8f6a1b0c3e",
  "status": "done",
  "outputs": [
    {
      "job_id": "3f6c2a10-8b1d-4e7a-9c45-2d8f6a1b0c3e",
      "preset": "tiktok_9x16",
      "file": "radio_tiktok_9x16_1080x1920.mp4",
      "url": "/api/jobs/3f6c2a10-8b1d-4e7a-9c45-2d8f6a1b0c3e/download/tiktok_9x16"
    }
  ],
  "jobs": [
    { "job_id": "3f6c2a10-8b1d-4e7a-9c45-2d8f6a1b0c3e", "status": "done", "progress": 100.0 }
  ]
}
```

- `status` của cả request là `error` nếu có một job lỗi; nếu không là `cancelled` nếu có một job bị huỷ (hoặc bị xoá trước khi xong); nếu không là `done`. Khi có lỗi, thêm khoá `error` với thông điệp của job lỗi đầu tiên.
- `outputs[]` chỉ gồm các job con đã xong và có file; `preset` là `key` của job con. Tải file bằng `GET $BASE<url>` với header token như thường lệ.
- `jobs[]` là trạng thái cuối của từng job trong `job_ids`.

Chỉ chấp nhận URL dạng `http://localhost[:cổng][/đường-dẫn]` hoặc `http://127.0.0.1[:cổng][/đường-dẫn]`. Host khác, `https://`, hay thông tin đăng nhập trong URL bị từ chối ngay lúc tạo job với `400 bad_request`.

Bên nhận cần trả `2xx`. Nếu không nhận được `2xx`, engine gửi lại tối đa 3 lần (tổng tối đa 4 lần, chờ 1 s, 2 s, 4 s giữa các lần); mỗi lần chờ phản hồi tối đa 5 s. Hết lượt, engine ghi một dòng cảnh báo vào log.

Ví dụ server nhận callback, chạy ở `127.0.0.1:5173`:

```python
# hook.py — chạy: python3 hook.py
import json
from http.server import BaseHTTPRequestHandler, HTTPServer

class Hook(BaseHTTPRequestHandler):
    def do_POST(self):
        length = int(self.headers.get("Content-Length", 0))
        event = json.loads(self.rfile.read(length))
        print(json.dumps(event, ensure_ascii=False, indent=2))
        self.send_response(204)
        self.end_headers()

HTTPServer(("127.0.0.1", 5173), Hook).serve_forever()
```

### 6.5 Tải và phát file output

```bash
# Zip mọi output (hoặc file duy nhất khi chỉ có 1 file). -OJ lấy tên file từ Content-Disposition.
curl -s -OJ -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/jobs/$JOB_ID/download
# Một file theo khoá preset của job con (`key` trong children[]).
curl -s -OJ -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/jobs/$JOB_ID/download/tiktok_9x16
# Phát inline, hỗ trợ Range (seek được).
curl -s -o /dev/null -D - -H "Authorization: Bearer $RVM_TOKEN" -H "Range: bytes=0-1023" $BASE/api/jobs/$JOB_ID/stream/tiktok_9x16
```

Header `Content-Disposition` có cả `filename` (ASCII) và `filename*` (UTF-8, giữ dấu tiếng Việt); CORS đã phơi bày header này cho JavaScript (mục 3). Tên file thật nằm trong `children[].filename` của trạng thái job. Nếu chưa có file nào để tải, route trả `404`.

### 6.6 Huỷ, thử lại, xoá job

```bash
curl -s -X POST   -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/jobs/$JOB_ID/cancel   # {"cancelled":true}
curl -s -X POST   -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/jobs/$JOB_ID/retry    # {"job_id":"…"}
curl -s -X DELETE -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/jobs/$JOB_ID           # {"deleted":true}
```

- `cancel`: huỷ job đang chờ hoặc đang chạy (kill mọi ffmpeg con). Job đã kết thúc trả `{"cancelled": false, "note": "…"}`.
- `retry`: chạy lại job **đang lỗi** bằng đúng input đã upload; không thử lại được thì `404`.
- `DELETE`: dừng ffmpeg nếu còn và xoá thư mục tạm của job. File đã vào kho video không bị xoá.

### 6.7 `POST /api/asr` — nhận dạng giọng nói thành phụ đề

Engine mặc định là **local** (whisper.cpp chạy trên máy bạn — audio không rời máy). Engine `online` (dịch vụ z.ai) chỉ chạy khi bạn chọn. Job ASR là job riêng: tiến độ qua `GET /api/jobs/{id}` hoặc SSE như mọi job, huỷ bằng `POST /api/jobs/{id}/cancel`.

Body `multipart/form-data`:

| Field | Kiểu | Bắt buộc | Ý nghĩa |
| --- | --- | --- | --- |
| `audio` | file, lặp lại | Có | File audio (tối đa 16), nhận dạng theo đúng trục thời gian sau `audio_trim`. |
| `options` | text (JSON) | Có | Tuỳ chọn nhận dạng. |

`options`:

```json
{
  "engine": "local",
  "model": "small",
  "language": "vi",
  "karaoke": false,
  "karaoke_read_color": "#ffd500",
  "karaoke_unread_color": "#ffffff",
  "max_chars_per_line": 42,
  "max_lines": 2,
  "audio_trim": [ { "index": 0, "start": 0, "end": 120 } ]
}
```

- `engine`: `local` (mặc định) hoặc `online`.
- `model` (local): `tiny` / `base` / `small` (mặc định cho tiếng Việt) / `medium` — lần đầu dùng app tự tải model về thư mục dữ liệu `models/`, kiểm SHA-256, huỷ được và tải tiếp tục được.
- `language`: `vi` (mặc định), `auto` (tự phát hiện) hoặc mã ngôn ngữ khác của whisper.
- `karaoke`: xuất `.ass` karaoke theo từng từ (`\kf`) khi có mốc từ; không có thì tự dùng phụ đề thường và ghi cảnh báo.
- Số luồng CPU của whisper chỉnh bằng biến môi trường `RVM_ASR_THREADS` (mặc định = số lõi).

Tạo job nhận dạng rồi đọc kết quả:

```bash
curl -sS -X POST "$BASE/api/asr" \
  -F "audio=@buoi_sang.mp3" \
  -F 'options={"engine":"local","model":"tiny","language":"vi"};type=application/json'
# → { "id": "…", "status": "queued", "progress": 0.0, "label": "Nhận dạng phụ đề (whisper local)" }

curl -sS "$BASE/api/jobs/$JOB_ID"      # job xong có khoá "asr"
```

Khi `status` là `done`, khoá `asr` của `GET /api/jobs/{id}` chứa:

```json
{
  "asr": {
    "engine": "local",
    "engine_label": "Chạy trên máy bạn",
    "model": "tiny",
    "language": "vi",
    "karaoke": false,
    "has_words": true,
    "warnings": [ "…" ],
    "cues": [ { "start": 0.0, "end": 3.2, "text": "Buổi sáng thứ hai." } ],
    "srt": "1\n00:00:00,000 --> 00:00:03,200\nBuổi sáng thứ hai.\n\n…",
    "ass": "[Script Info]\n…"
  }
}
```

Tải file về: `/api/jobs/{id}/download/asr_srt` (`.srt`) và `/api/jobs/{id}/download/asr_ass` (`.ass`). Lỗi thường gặp: `400` khi `engine`/`model` sai, thiếu file audio, hoặc màu karaoke không đúng dạng `#rrggbb`; `507` khi đĩa không đủ chỗ tải model. Nếu máy chưa cài `whisper-cli`, job lỗi kèm hướng dẫn cài đặt theo hệ điều hành (app KHÔNG tự tải binary không rõ nguồn — chỉ tự tải model).

Danh sách model, tình trạng `whisper-cli`, cờ đã dò và ngôn ngữ mặc định nằm trong `GET /api/capabilities` → khoá `asr`.

### 6.8 Tệp đi kèm khi xuất: ảnh bìa, caption, ghi công

Bật qua `options` của `POST /api/jobs` (tất cả tắt mặc định — job cũ không đổi). Mỗi output video sinh thêm file cùng tên: `<tên>.jpg` (ảnh bìa), `<tên>.txt` (caption + hashtag + ghi công), `<tên>.credits.txt` (ghi công nguồn audio thực dùng sau trim/chia phần). Các file nằm trong zip và kho video.

```json
{
  "thumbnail": {
    "enabled": true,
    "at_sec": null,
    "title": "{ten} — Buổi sáng",
    "font_size": 52,
    "color": "#FFFFFF",
    "outline_color": "#000000",
    "position": "middle"
  },
  "caption": {
    "enabled": true,
    "platform": "tiktok",
    "title": "{ten} — {ngay}",
    "description": "Nghe radio {kenh} mỗi sáng",
    "hashtags": "nhacviet, buoisang",
    "common_hashtags": "#radio"
  },
  "credits": [
    { "audio_index": 0, "title": "Nhạc A", "author": "X", "license": "CC-BY 4.0", "url": "https://example.com/a", "attribution_text": "Bởi X" },
    { "bgm": true, "title": "Nhạc nền", "license": "CC0" }
  ]
}
```

- `thumbnail`: chọn khung tại `at_sec`, hoặc bỏ trống để tự chọn — lấy mẫu ~12 khung rải đều, chấm điểm độ nét bằng Laplacian (khung nét nhất, bỏ khung quá tối/cháy); ảnh đúng kích thước video/preset; `title` vẽ chữ lên ảnh bằng `drawtext` (tự xuống dòng tiếng Việt).
- `caption`: biến `{ten}` `{kenh}` `{ngay}` `{preset}` `{phan}` `{tong_phan}`; hashtag nhập tự do (tự thêm `#`, bỏ trùng, gộp với `common_hashtags`); cắt gọn theo giới hạn nền tảng lấy từ `captions_config.json` trong thư mục dữ liệu (sửa được) — bị cắt thì job có ghi chú cảnh báo. Chia phần: mỗi phần một file `.txt` kèm dòng `PHẦN x/y`. Danh sách nền tảng + giới hạn có trong `GET /api/capabilities` → `caption_platforms`.
- `credits`: mục `audio_index` (file audio thứ mấy theo thứ tự upload) hoặc `bgm: true`; chỉ những nguồn THỰC SỬ DÙNG trong video đó (sau trim, theo cửa sổ chia phần, BGM chỉ khi được trộn) mới vào `.credits.txt` và cuối `.txt`. Giấy phép có `by` (CC-BY…) mà thiếu `attribution_text`, hoặc giấy phép `NC` (không dùng thương mại) → job có ghi chú cảnh báo, KHÔNG chặn xuất.

## 7. Hàng đợi

```bash
curl -s -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/queue
# {"jobs":[ …mỗi phần tử đúng dạng của GET /api/jobs/{id}… ], "max_jobs":1}

curl -s -X POST -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/queue/cancel-all
# {"cancelled":2}
```

`GET /api/queue` trả mọi job, mới nhất trước, cùng `max_jobs` — số job chạy cùng lúc (`RVM_MAX_JOBS`, mặc định 1, tối đa 4). `POST /api/queue/cancel-all` huỷ mọi job đang chờ và đang chạy, trả số job đã huỷ.

## 8. Bản xem thử và các tiện ích

### 8.1 `POST /api/preview` — bản xem thử 10 giây

```bash
curl -s -X POST $BASE/api/preview \
  -H "Authorization: Bearer $RVM_TOKEN" \
  -F "videos=@clip1.mp4" -F "audio=@radio.mp3" \
  -F 'options={"presets":[{"id":"tiktok_9x16"}]}' \
  -F "preset=tiktok_9x16" -F "start_sec=12"
# {"job_id":"…","preset":"tiktok_9x16","start_sec":12,"seconds":10}
```

Các field giống `POST /api/jobs`, thêm `preset` (id của một preset có trong `options.presets`, chọn preset nào được dựng bản xem thử) và `start_sec` (thời điểm bắt đầu trong audio, mặc định 0). Từ 0.9.2: `"options": {"…", "preview": {"part": 2}}` đặt cửa sổ vào **đầu phần chia thứ N** theo đúng kế hoạch chia của bản xuất (đúng điểm tay/im lặng), video nền dịch đúng pha và nhạc nền đúng pha tại điểm đó — `start_sec` bị bỏ qua khi có `part`; phần không tồn tại → job lỗi với thông báo rõ. Kết quả đọc như một job thường (`GET /api/jobs/{id}` hoặc SSE); file phát qua `/api/jobs/{id}/stream/{preset}`. Bản xem thử không vào kho video.

### 8.2 `POST /api/audio-silence` — dò đoạn im lặng

```bash
curl -s -X POST $BASE/api/audio-silence \
  -H "Authorization: Bearer $RVM_TOKEN" -F "audio=@radio.mp3"
# {"duration":3721.4,"silences":[[0.0,0.8],[3717.9,3721.4]],"start":0.8,"end":3717.9}
```

`silences` là các đoạn im lặng `[bắt đầu, kết thúc]` tính bằng giây; `start`/`end` là đoạn nên giữ sau khi bỏ im lặng đầu/cuối (bằng `0` và `duration` nếu không cần cắt).

### 8.3 `POST /api/split-preview` — xem trước điểm chia phần

```bash
curl -s -X POST $BASE/api/split-preview \
  -H "Authorization: Bearer $RVM_TOKEN" -F "audio=@radio.mp3" \
  -F "max_duration_sec=10" \
  -F 'audio_trim=[{"index":0,"start":5,"end":17}]'
# {"duration":25.0,"max_duration_sec":10,"cuts":[8.0,16.5],
#  "silence_snapped":[true,false],
#  "parts":[{"start":0,"end":8},{"start":8,"end":16.5},{"start":16.5,"end":25}]}
```

Dùng **cùng** `plan_splits` và bộ dò `silencedetect` mà job xuất dùng, nên `cuts` trùng điểm job thật cắt (sai số ≤ 0.05 giây). `audio` nhận một hoặc nhiều file (đúng thứ tự upload); `audio_trim` là JSON cùng dạng field của `POST /api/jobs` (bỏ qua nếu không trim). `silence_snapped[i]` bằng `true` khi điểm cắt thứ `i` nằm trong một đoạn im lặng đã dò được. File tạm được xoá ngay sau khi dò.

### 8.4 `POST /api/output-names` — xem trước tên file

```bash
curl -s -X POST $BASE/api/output-names \
  -H "Authorization: Bearer $RVM_TOKEN" -H "Content-Type: application/json" \
  -d '{"output_name":"Buổi sáng","strip":true,"presets":["tiktok_9x16","x_16x9"]}'
```

```json
{
  "stem": "Buoi-sang",
  "preview": "Buoi-sang",
  "fallback": false,
  "pattern": "{ten}",
  "files": [
    { "preset_id": "tiktok_9x16", "name": "Buoi-sang_tiktok_9x16.mp4", "parts": [] },
    { "preset_id": "x_16x9", "name": "Buoi-sang_x_16x9.mp4", "parts": [] }
  ],
  "zip": "Buoi-sang.zip"
}
```

Body: `output_name` (tên sản phẩm), `strip` (bỏ dấu), `presets` (id, tối đa 8), `pattern` (mẫu đặt tên, mặc định `{ten}`), `parts` (số phần nếu chia phần). `strip: true` bỏ dấu tiếng Việt và đổi mỗi khoảng trắng thành gạch nối (`Buổi sáng` → `Buoi-sang`, `Kem chống nắng` → `Kem-chong-nang`); `strip: false` giữ nguyên dấu và khoảng trắng. Với mẫu mặc định, một preset ra `<tên>.mp4`, nhiều preset ra `<tên>_<preset_id>.mp4`. `fallback: true` nghĩa là tên rỗng với mẫu mặc định, nên engine sẽ dùng tên mặc định theo preset. Danh sách thẻ hợp lệ: `GET /api/name-tokens`.

## 9. Dự án

Một dự án là một lần xuất đã được lưu (file media + `options`) trong `<thư mục dữ liệu>/projects/<slug>/`; mở lại để sửa rồi render mà không cần upload lần nữa.

```bash
# Lưu dự án mới → 201. Các field giống POST /api/jobs, thêm `name`.
curl -s -X POST $BASE/api/projects \
  -H "Authorization: Bearer $RVM_TOKEN" \
  -F "name=Buổi sáng" -F "videos=@clip1.mp4" -F "audio=@radio.mp3" \
  -F 'options={"presets":[{"id":"tiktok_9x16"}],"volume":80}'

curl -s -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/projects
# {"projects":[{"slug":"buoi-sang","name":"Buổi sáng","created_at":"…","updated_at":"…","bytes":123456,
#   "videos":1,"audios":1,"bgm":false,"subtitle":false,"logo":false,"font":false}],
#  "max_projects":50,"max_gb":2,"used_bytes":123456,"warnings":[]}

curl -s -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/projects/$SLUG
```

Chi tiết dự án gồm `slug`, `name`, `created_at`, `updated_at`, `inputs` (file theo vai trò), `options`, `bytes`, `files[]` (`role`, `index`, `label`, `url`, `bytes`, `media`), `errors` và `warnings`. `role` của `files[]` là tên vai trò dạng số nhiều: `videos`, `audios`, `bgm`, `subtitle`, `logo`, `font`. `errors` liệt kê file dự án đang tham chiếu nhưng không còn trên đĩa (vd bị xoá tay) hoặc dự án không còn file audio; khi `errors` không rỗng thì dự án không render được cho tới khi gửi lại file còn thiếu. Tên file trong `media/` ghép từ vai trò và số thứ tự **tính từ 0**, giữ đuôi file gốc đã chuyển về chữ thường: `video_000.mp4`, `audio_000.wav`, `audio_001.mp3`…; các vai trò chỉ có một file giữ phần tên theo vai trò kèm đuôi file gốc: `bgm.wav` hoặc `bgm.mp3`, `subtitle.srt`, `logo.png`, `font.<đuôi>`.

```bash
# Sửa: mọi phần đều tuỳ chọn — file theo vai trò (videos/audio: thêm vào sau file cũ;
# bgm/subtitle/logo/font: thay file cũ), `options` (ghi đè), `name` (đổi tên),
# remove=<vai trò> (gỡ cả vai trò) hoặc remove=media/<tên file> (gỡ đúng một file).
curl -s -X PUT $BASE/api/projects/$SLUG -H "Authorization: Bearer $RVM_TOKEN" \
  -F "name=Buổi sáng (v2)" -F "audio=@radio2.mp3" -F "remove=media/audio_000.wav"

# Render lại: phản hồi đúng dạng của POST /api/jobs, thêm khoá `project`.
curl -s -X POST -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/projects/$SLUG/render

# Xoá dự án (job đang render không bị ảnh hưởng).
curl -s -X DELETE -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/projects/$SLUG

# Tải một file media của dự án (url trong files[]; server trả file trực tiếp nên tự đặt tên file).
curl -s -o audio_000.wav -H "Authorization: Bearer $RVM_TOKEN" "$BASE/api/projects/$SLUG/media/audio_000.wav"
```

Lỗi giới hạn: đủ 50 dự án trả `409 conflict`; vượt `RVM_PROJECTS_MAX_GB` trả `507 disk_full`. Engine không bao giờ tự xoá dự án để nhường chỗ. Một dự án luôn phải có ít nhất 1 file audio và 1 file video (trừ khi `options` chỉ xuất `audio_only`); `remove` làm mất file cuối cùng của vai trò bắt buộc trả `400 bad_request` (vd `"Thiếu file audio (cần ít nhất 1)."`).

## 10. Template kênh

```bash
curl -s -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/templates
# {"templates":[{"slug":"kenh-am-nhac","name":"Kênh Âm nhạc","version":1,"created_at":"…","updated_at":"…",
#   "has_logo":false,"has_font":false}],"warnings":[]}

curl -s -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/templates/$SLUG
# Các trường của templates[] (slug, name, version, created_at, updated_at, has_logo,
# has_font) nằm ngang cấp với font_name và options:
# {"slug":"kenh-am-nhac","name":"Kênh Âm nhạc","version":1,"created_at":"…","updated_at":"…",
#  "has_logo":false,"has_font":false,"font_name":null,"options":{…}}
```

Tạo hoặc cập nhật template (multipart): field `template` là JSON `{version, name, options}`; thêm `logo` (ảnh) và `font` (file font) khi cần. Không gửi lại logo hoặc font thì bản đã lưu được giữ nguyên.

```bash
curl -s -X PUT $BASE/api/templates/kenh-am-nhac \
  -H "Authorization: Bearer $RVM_TOKEN" \
  -F 'template={"version":1,"name":"Kênh Âm nhạc","options":{"presets":[{"id":"tiktok_9x16"}],"volume":90}}' \
  -F "logo=@logo.png"

# Logo được trả về trực tiếp để hiển thị (không kèm Content-Disposition) — tự đặt tên file.
curl -s -o logo.png -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/templates/kenh-am-nhac/logo
# Font tải về với tên file gốc của font (-OJ lấy tên từ Content-Disposition).
curl -s -OJ -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/templates/kenh-am-nhac/font
curl -s -X DELETE -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/templates/kenh-am-nhac
```

## 11. Kho video và cài đặt

```bash
# Liệt kê kho, mới nhất trước.
curl -s -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/library
# {"items":[{"job_id":"…","preset_id":"tiktok_9x16","file":"tiktok_9x16__radio_tiktok_9x16_1080x1920.mp4",
#   "display_name":"radio_tiktok_9x16_1080x1920.mp4","size":123456,"modified":1700000000,
#   "url_stream":"/api/library/…/tiktok_9x16/stream?file=…","url_download":"/api/library/…/tiktok_9x16/download?file=…"}],
#  "total":1}
```

```bash
# Tải / xoá một file của kho. `file` = giá trị trường `file` của item.
curl -s -OJ -H "Authorization: Bearer $RVM_TOKEN" \
  "$BASE/api/library/$JOB_ID/tiktok_9x16/download?file=tiktok_9x16__radio_tiktok_9x16_1080x1920.mp4"
curl -s -X DELETE -H "Authorization: Bearer $RVM_TOKEN" \
  "$BASE/api/library/$JOB_ID/tiktok_9x16?file=tiktok_9x16__radio_tiktok_9x16_1080x1920.mp4"
# {"deleted":true}

# Dọn kho về 70% giới hạn (xoá file cũ nhất trước, không đụng file của job đang chạy).
curl -s -X POST -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/library/cleanup
# {"deleted":3,"freed_bytes":123456789,"kept_bytes":987654321,"kept_files":17,"warnings":[]}
```

```bash
# Đọc giới hạn kho và mức sử dụng.
curl -s -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/settings
# {"library_max_gb":5,"library_max_files":200,"library_used_bytes":123456,"library_used_files":2}

# Đổi giới hạn (GB: 1–500, file: 10–5000).
curl -s -X PUT $BASE/api/settings -H "Authorization: Bearer $RVM_TOKEN" \
  -H "Content-Type: application/json" -d '{"library_max_gb":10,"library_max_files":500}'
# {"ok":true,"library_max_gb":10,"library_max_files":500}
```

Khi giới hạn mới chặt hơn, engine dọn kho về dưới ngưỡng mới ngay sau khi lưu.

### K2 — giới hạn nền tảng theo cấu hình

Tier / số phút tuỳ chỉnh của từng nền tảng lưu trong `settings.json` (đổi qua
`/api/preset-limits`, không sửa `presets_config.json`). `GET` trả object
`{preset_id: {tier?, custom_sec?}}`; `PUT` thay TOÀN BỘ lựa chọn — preset có
object rỗng (hoặc vắng mặt) là đang dùng mặc định:

```bash
curl -s $BASE/api/preset-limits -H "Authorization: Bearer $RVM_TOKEN"
# {"tiktok_9x16":{"tier":"60m"},"threads_4x5":{"custom_sec":60}}

curl -s -X PUT $BASE/api/preset-limits -H "Authorization: Bearer $RVM_TOKEN" \
  -H "Content-Type: application/json" \
  -d '{"tiktok_9x16": {"tier": "60m"}, "threads_4x5": {"custom_sec": 60}, "fb_yt_16x9": {}}'
# {"ok":true,"limits":{"tiktok_9x16":{"tier":"60m"},"threads_4x5":{"custom_sec":60}}}
```

`tier` là id tier của chính preset đó (xem `tiers` trong `GET /api/presets`);
`custom_sec` là số giây 0–86400 (0 = không giới hạn, có giá trị thì thắng
tier). Lỗi 400 khi preset không có thật, tier lạ, hoặc `custom_sec` ngoài
khoảng.

Chia phần + thẻ tiêu đề (M3): `options.part_title` khi chia ≥ 2 phần —
`{enabled, seconds (1–10, mặc định 3), fade (0–1.5), position
("top"/"middle"/"bottom"), text_template ("{ten} — Phần {phan}/{tong_phan}";
biến: {ten} {phan} {tong_phan} {phan_truoc} {phan_sau} {tieu_de_phan}),
bg: {kind: "image"|"blur_frame"|"color", color}, end_card: {enabled,
seconds, text ("Xem tiếp Phần {phan_sau}")}, auto_titles: "off"|"first_cue"
(câu phụ đề đầu của phần, ≤ 60 ký tự), per_part: [{index, title?,
image_ref: "part_image_<n>"}]}`. Nền ảnh upload qua field `part_title_image`
(dùng chung) và `part_image_<index>` (riêng từng phần; PNG/JPG/WEBP ≤ 10
MB); kiểu chữ dùng đúng bộ chữ overlay (`options.text`); ảnh bìa từng phần:
`thumbnail.per_part` (lấy khung giữa thẻ); caption có thêm biến
`{tieu_de_phan}` `{phan_truoc}` `{phan_sau}` `{danh_sach_phan}`.

Audio dài (K3): chiến lược chia gửi qua `options.split.strategy`
(`platform_max` mặc định / `recommended` / `target_minutes` + `target_minutes`
1–600 / `none`); từ 0.9.2, `options.split.continuous_background` (mặc định
`true`, trường cũ thiếu vẫn đọc ra `true`) bật **video nền nối tiếp giữa các
phần**: phần k đọc chuỗi/lặp từ pha `s_k mod U` (U = độ dài chuỗi trừ
crossfade điểm nối khi có) — như một video nền lặp liên tục bị cắt ra;
`false` = hành vi cũ (mỗi phần nền lại từ đầu). Thanh tiến độ khi chia phần
có phạm vi `options.visuals.progress_scope` = `part` (mặc định) / `overall`
(chạy theo vị trí trên cả bài); `GET /api/render-stats` cho tốc độ đã đo để UI ước tính số
phần + dung lượng + thời gian; chưa có số đo (job đầu) thì `POST
/api/render-stats/probe` chạy phép đo nhanh 3 giây (render mẫu đúng thông số
phổ biến rồi ghi vào render_stats.json); đĩa trống < 3× ước tính (file render + bản kho + zip) → job bị
từ chối với thông báo rõ. Job chia phần ghi `parts.json` trong workspace; sau
khi huỷ/tắt app/lỗi, `POST /api/jobs/{id}/resume` chỉ render lại phần dở
dang (phần xong còn hợp lệ bỏ qua, kiểm bằng ffprobe; input đổi → 400).

Mỗi job mang giới hạn đã chốt trong `options.presets[i].max_duration_sec`
(kèm `recommended_sec`): server dùng đúng giá trị gửi lên, KHÔNG đọc lại file
cấu hình lúc chạy → project.json tự đủ thông tin, render CLI cho kết quả giống
UI. Project/template cũ thiếu trường thì dùng giới hạn mặc định của preset.

## 12. Giới hạn

Khoá `asr` của phản hồi cho biết engine local đã sẵn sàng chưa (`local_available`), cờ thật của `whisper-cli` đã dò được, danh sách model kèm SHA-256 và ngôn ngữ mặc định.

`GET /api/capabilities` trả các giới hạn trong khoá `limits`:

| Khoá | Nghĩa |
| --- | --- |
| `max_body_bytes` | Dung lượng body tối đa của một request, tính cả file upload (8 GiB = `RVM_MAX_UPLOAD_GB`); vượt mức này server chặn SỚM qua `Content-Length` rồi trả `413`, không stream body. |
| `max_json_body_bytes` | Trần body của request JSON, ví dụ `POST /api/output-names`, `PUT /api/settings` (1 MiB). |
| `part_parallel` | Số phần render song song trong 1 job (`RVM_PART_PARALLEL`, mặc định `max(1, ncpu/4)`, tối đa 4). |
| `max_upload_gb` | Trần tổng dung lượng upload (`RVM_MAX_UPLOAD_GB`, mặc định 8 GB). |
| `max_preset_limit_sec` | Trần giá trị giới hạn nền tảng (86400 giây). |
| `max_text_field_bytes` | Trần mỗi trường text trong multipart: `options`, `name`, `callback_url`… (1 MiB); file upload không bị giới hạn này. |
| `max_multipart_preamble_bytes` | Trần phần đầu body multipart trước delimiter `--<boundary>` đầu tiên (64 KiB). |
| `max_audio_files` | Số file audio tối đa mỗi job (16). |
| `max_presets_per_job` | Số preset tối đa mỗi job (8). |
| `max_jobs_parallel` | Số job chạy cùng lúc (`RVM_MAX_JOBS`). |
| `max_projects` | Số dự án tối đa trong kho (50). |
| `projects_max_gb` | Dung lượng kho dự án tối đa (`RVM_PROJECTS_MAX_GB`). |
| `library_max_gb`, `library_max_files` | Giới hạn kho video (đổi qua `/api/settings`). |
| `library_max_gb_range`, `library_max_files_range` | Khoảng giá trị hợp lệ của hai giới hạn trên. |
| `max_cuts_per_preset` | Số điểm cắt tối đa của một preset (200). |
| `preview_seconds` | Độ dài bản xem thử (10 giây). |
| `max_duration_sec` | Giới hạn độ dài theo từng preset: `[{preset, max_duration_sec}]`; preset không giới hạn không có trong danh sách. |

Vượt bất kỳ trần nào ở trên đều trả `413 payload_too_large` và server vẫn phục vụ request kế tiếp: body JSON quá `max_json_body_bytes`, một trường text quá `max_text_field_bytes`, phần đầu multipart quá `max_multipart_preamble_bytes`, hoặc upload vượt `max_body_bytes` (server ngừng nhận body, các file đã upload của request đó không tạo job).

## 13. Gọi từ JavaScript trong trình duyệt

`EventSource` và thẻ `<a href>`/`<video src>` không gắn được header `Authorization`, nên khi engine bật token hãy dùng `fetch` cho cả stream sự kiện lẫn tải file (chuyển thành blob URL cho `<video>` và cho nút tải).

```js
const BASE = "http://127.0.0.1:3000";
const token = sessionStorage.getItem("rvm_api_token");

async function api(path, init = {}) {
  const res = await fetch(BASE + path, {
    ...init,
    headers: { Authorization: `Bearer ${token}`, ...(init.headers || {}) },
  });
  const data = await res.json();
  if (!res.ok) throw new Error(data.error?.message || res.statusText);
  return data;
}

// Đọc SSE bằng fetch: EventSource không gửi được header Authorization.
async function watchJob(jobId, onUpdate) {
  const res = await fetch(`${BASE}/api/jobs/${jobId}/events`, {
    headers: { Authorization: `Bearer ${token}` },
  });
  if (!res.ok) throw new Error((await res.json()).error?.message || res.statusText);
  const reader = res.body.getReader();
  const decoder = new TextDecoder();
  let buffer = "";
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    buffer += decoder.decode(value, { stream: true });
    let cut;
    while ((cut = buffer.indexOf("\n\n")) >= 0) {
      const frame = buffer.slice(0, cut);
      buffer = buffer.slice(cut + 2);
      const line = frame.split("\n").find((l) => l.startsWith("data: "));
      if (line) onUpdate(JSON.parse(line.slice(6)));
    }
  }
}
```

```js
// Tải file output có token: fetch → blob → tải với tên lấy từ Content-Disposition.
function fileNameFrom(disposition, fallback) {
  if (!disposition) return fallback;
  const star = /filename\*=UTF-8''([^;]+)/i.exec(disposition);
  if (star) return decodeURIComponent(star[1]);
  const plain = /filename="?([^";]+)"?/i.exec(disposition);
  return plain ? plain[1] : fallback;
}

async function download(url) {
  const res = await fetch(BASE + url, { headers: { Authorization: `Bearer ${token}` } });
  if (!res.ok) throw new Error((await res.json()).error?.message || res.statusText);
  const blob = await res.blob();
  const name = fileNameFrom(res.headers.get("Content-Disposition"), "output");
  const href = URL.createObjectURL(blob);
  const a = Object.assign(document.createElement("a"), { href, download: name });
  a.click();
  URL.revokeObjectURL(href);
}
```

## 14. Toàn bộ endpoint

| Method | Endpoint | Chức năng |
| --- | --- | --- |
| `GET` | `/` | Giao diện web nhúng (không cần token). |
| `GET` | `/api/health` | Tình trạng engine (không cần token). |
| `GET` | `/api/version` | Tên và phiên bản engine. |
| `GET` | `/api/capabilities` | Preset, chế độ ghép, tuỳ chọn hỗ trợ và mọi giới hạn. |
| `GET` | `/api/openapi.json` | Tài liệu OpenAPI 3.0. |
| `GET` | `/api/presets` | Danh sách preset. |
| `GET` | `/api/encoders` | Encoder video máy này dò thấy. |
| `GET` | `/api/fonts` | Font hệ thống. |
| `GET` | `/api/name-tokens` | Thẻ đặt tên file output. |
| `POST` | `/api/asr` | Job nhận dạng giọng nói thành phụ đề (local mặc định). |
| `POST` | `/api/jobs` | Tạo job xuất video. |
| `GET` | `/api/jobs/{id}` | Trạng thái job. |
| `GET` | `/api/jobs/{id}/events` | Server-Sent Events của job. |
| `POST` | `/api/jobs/{id}/cancel` | Huỷ job. |
| `POST` | `/api/jobs/{id}/retry` | Thử lại job lỗi. |
| `DELETE` | `/api/jobs/{id}` | Xoá job. |
| `GET` | `/api/jobs/{id}/download` | Tải zip mọi output (hoặc file duy nhất). |
| `GET` | `/api/jobs/{id}/download/{preset}` | Tải một file output. |
| `GET` | `/api/jobs/{id}/stream/{preset}` | Phát một file output (Range). |
| `POST` | `/api/preview` | Tạo bản xem thử 10 giây. |
| `POST` | `/api/audio-silence` | Dò đoạn im lặng đầu/cuối. |
| `POST` | `/api/split-preview` | Xem trước điểm chia phần (khớp job thật). |
| `POST` | `/api/output-names` | Xem trước tên file output. |
| `GET` | `/api/queue` | Toàn bộ job và số job chạy song song tối đa. |
| `POST` | `/api/queue/cancel-all` | Huỷ mọi job đang chờ/đang chạy. |
| `GET` | `/api/templates` | Danh sách template kênh. |
| `GET` | `/api/templates/{slug}` | Chi tiết template. |
| `PUT` | `/api/templates/{slug}` | Tạo/cập nhật template. |
| `DELETE` | `/api/templates/{slug}` | Xoá template. |
| `GET` | `/api/templates/{slug}/logo` | File logo của template. |
| `GET` | `/api/templates/{slug}/font` | File font của template. |
| `GET` | `/api/settings` | Giới hạn kho video và mức sử dụng. |
| `PUT` | `/api/settings` | Đổi giới hạn kho video. |
| `GET` | `/api/preset-limits` | Tier / số phút tuỳ chỉnh giới hạn theo nền tảng. |
| `GET` | `/api/render-stats` | Tốc độ render đã đo (cho hộp ước tính). |
| `POST` | `/api/render-stats/probe` | Đo nhanh 3 giây tốc độ render khi chưa có số đo. |
| `POST` | `/api/jobs/{id}/resume` | Tiếp tục các phần chưa xong của job huỷ/lỗi. |
| `PUT` | `/api/preset-limits` | Đổi lựa chọn giới hạn nền tảng. |
| `GET` | `/api/library` | Kho video đã xuất. |
| `POST` | `/api/library/cleanup` | Dọn kho về 70% giới hạn. |
| `GET` | `/api/library/{job}/{preset}/stream` | Phát file trong kho. |
| `GET` | `/api/library/{job}/{preset}/download` | Tải file trong kho. |
| `DELETE` | `/api/library/{job}/{preset}` | Xoá một file khỏi kho. |
| `GET` | `/api/projects` | Danh sách dự án. |
| `POST` | `/api/projects` | Lưu dự án mới. |
| `GET` | `/api/projects/{slug}` | Chi tiết dự án. |
| `PUT` | `/api/projects/{slug}` | Sửa dự án. |
| `DELETE` | `/api/projects/{slug}` | Xoá dự án. |
| `POST` | `/api/projects/{slug}/render` | Render lại dự án. |
| `GET` | `/api/projects/{slug}/media/{file}` | Tải một file media của dự án. |
