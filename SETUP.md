# Hướng dẫn cài đặt & vận hành — Radio Video Studio

Tài liệu này là **hướng dẫn setup duy nhất** của dự án: cài bản chạy sẵn, cài FFmpeg, build từ source, cấu hình, kiểm tra, khắc phục sự cố và gỡ cài đặt. Tổng quan tính năng, kiến trúc, API và lịch sử phiên bản nằm trong [README.md](README.md).

- Phiên bản tài liệu: **0.10.0**
- Trang phát hành: <https://github.com/vinhtoday/audio-video-studio/releases/latest>
- Repo: <https://github.com/vinhtoday/audio-video-studio>

---

## 1. Bạn cần chuẩn bị gì

| Thành phần | Yêu cầu | Ghi chú |
| --- | --- | --- |
| Hệ điều hành | Windows 10/11 64-bit, macOS 12+ (Apple Silicon hoặc Intel), Linux x64 (glibc ≥ 2.39) | Linux build trên Ubuntu 24.04; distro cũ hơn hãy build từ source. |
| CPU / RAM | 2 lõi / 4 GB trở lên | Render 1080×1920 dùng nhiều luồng; máy 8 GB chạy ổn ở preset Cân bằng. |
| Đĩa trống | Tối thiểu vài GB cho input + output | App kiểm `tổng input × 3` trước khi render; audio vài giờ có thể cần hàng chục GB. |
| FFmpeg + FFprobe | **Bắt buộc** | App tự tải bản chính thức ở lần chạy đầu nếu có mạng; hoặc cài theo mục 3. |
| Trình duyệt | Chrome / Edge / Firefox / Safari mới | UI chạy tại `http://127.0.0.1:3000`, không cần Internet. |
| Rust | **Chỉ khi build từ source** | 1.78+ (Cargo.lock v4); khuyến nghị dùng `rustup` bản stable mới nhất. |

> Toàn bộ xử lý video/audio chạy **trên máy bạn**. Ngoại lệ duy nhất gửi dữ liệu ra ngoài là phụ đề tự động (ASR) nếu bạn chủ động chọn engine **online**; mặc định ASR chạy local bằng whisper.cpp.

---

## 2. Cài bản chạy sẵn (không cần Rust)

### 2.1 Tải gói

Vào <https://github.com/vinhtoday/audio-video-studio/releases/latest>, chọn đúng máy:

| Máy | File tải về |
| --- | --- |
| Windows 64-bit | `radio-video-studio-<phiên bản>-windows-x64.zip` |
| macOS Apple Silicon (M1/M2/M3/M4) | `…-macos-arm64.tar.gz` |
| macOS Intel | `…-macos-x64.tar.gz` |
| Linux x64 | `…-linux-x64.tar.gz` |

Mỗi gói gồm một thư mục cùng tên chứa: file thực thi, `presets_config.json` (mẫu — xoá cũng được), `README.md`, `LICENSE`. Frontend **được nhúng sẵn trong binary** nên chỉ cần chép file thực thi là chạy được.

Nên đối chiếu `SHA256SUMS.txt` kèm release trước khi chạy:

```bash
# Linux / macOS
shasum -a 256 radio-video-studio-*-linux-x64.tar.gz
# macOS có thể dùng: openssl dgst -sha256 <file>
```

```powershell
# Windows PowerShell
Get-FileHash .\radio-video-studio-<phiên bản>-windows-x64.zip -Algorithm SHA256
```

### 2.2 Windows

1. Giải nén zip ra một thư mục cố định, vd `C:\radio-video-studio` (tránh thư mục `Program Files` nếu không có quyền ghi — app cần ghi `settings.json`, `library/`, `workspace/`).
2. SmartScreen hiện "Windows đã bảo vệ máy bạn" → **Thêm thông tin → Vẫn chạy**. Binary chưa ký số; mã nguồn và workflow build công khai.
3. Nếu chưa có FFmpeg: `winget install --id Gyan.FFmpeg -e` (hoặc `choco install ffmpeg`), rồi **mở lại PowerShell** để PATH cập nhật. Máy có mạng mà không muốn cài: app tự tải ffmpeg về cạnh file chạy ở lần đầu.
4. Kiểm tra: `.\radio-video-merger.exe --check` — in phiên bản, ffmpeg/ffprobe, encoder, preset, thư mục dữ liệu; thiếu ffmpeg sẽ in lệnh cài và thoát mã 1.
5. Chạy `.\radio-video-merger.exe` rồi mở <http://127.0.0.1:3000>. Không muốn tự mở trình duyệt: đặt `RVM_NO_OPEN=1`.

```powershell
cd C:\radio-video-studio
.\radio-video-merger.exe --check
.\radio-video-merger.exe
```

### 2.3 macOS

```bash
tar -xzf radio-video-studio-<phiên bản>-macos-arm64.tar.gz
cd radio-video-studio-<phiên bản>-macos-arm64
xattr -d com.apple.quarantine ./radio-video-merger   # Gatekeeper: app chưa ký
chmod +x ./radio-video-merger
./radio-video-merger --check
./radio-video-merger
```

Nếu macOS chặn: **System Settings → Privacy & Security → Open anyway**. Muốn chạy từ bất kỳ đâu, copy binary vào `/usr/local/bin` hoặc thêm thư mục vào `PATH`.

### 2.4 Linux

```bash
tar -xzf radio-video-studio-<phiên bản>-linux-x64.tar.gz
cd radio-video-studio-<phiên bản>-linux-x64
chmod +x radio-video-merger
./radio-video-merger --check
./radio-video-merger
```

- Bản Linux build trên Ubuntu 24.04, cần **glibc ≥ 2.39**. Distro cũ hơn (Ubuntu 22.04, Debian 12…) → build từ source (mục 5).
- Không có GUI / chạy trên server: đặt `RVM_NO_OPEN=1`, truy cập qua SSH tunnel hoặc `RVM_HOST=0.0.0.0` + tường lửa.

---

## 3. Cài FFmpeg + FFprobe

App cần **cả hai** `ffmpeg` và `ffprobe` trong `PATH` (hoặc cạnh file chạy).

| Hệ điều hành | Lệnh | Ghi chú |
| --- | --- | --- |
| Windows 10/11 | `winget install --id Gyan.FFmpeg -e` | hoặc `choco install ffmpeg`; hoặc tải `ffmpeg-release-essentials.zip` tại <https://www.gyan.dev/ffmpeg/builds/>, giải nén rồi thêm thư mục `bin` vào PATH. |
| macOS (Homebrew) | `brew install ffmpeg` | MacPorts: `sudo port install ffmpeg`. |
| Ubuntu / Debian / Mint | `sudo apt install ffmpeg` | Bản distro thường đủ. |
| Fedora / RHEL / Alma | `sudo dnf install ffmpeg` | RHEL cần bật kho RPM Fusion. |
| Arch / Manjaro | `sudo pacman -S ffmpeg` | |

Sau khi cài, **mở cửa sổ terminal mới** rồi kiểm:

```bash
ffmpeg -version
ffprobe -version
./radio-video-merger --check
```

Dùng bản ffmpeg riêng không muốn đưa vào PATH? Đặt `ffmpeg` + `ffprobe` cạnh file chạy (hoặc trong thư mục `bin/` cạnh đó), hoặc chỉ đường dẫn:

```bash
RVM_FFMPEG_PATH=/opt/ffmpeg/bin/ffmpeg \
RVM_FFPROBE_PATH=/opt/ffmpeg/bin/ffprobe \
./radio-video-merger
```

> Phải đặt **cả hai** biến và file phải tồn tại; thiếu một biến app sẽ báo lỗi khi khởi động.

---

## 4. Chạy & cấu hình

### 4.1 Lệnh

```bash
./radio-video-merger                 # mở UI tại http://127.0.0.1:3000
./radio-video-merger --check         # chẩn đoán rồi thoát (không mở trình duyệt)
./radio-video-merger --version       # in phiên bản
./radio-video-merger --help          # trợ giúp
./radio-video-merger render project.json --out out/ --json
./radio-video-merger validate project.json
./radio-video-merger batch tap-01/project.json tap-02/project.json --dry-run
./radio-video-merger batch tap-01/project.json tap-02/project.json --out out/ --json
```

Khi xuất nhiều dự án, `batch` dùng một thư mục đích chung và mặc định tiếp tục sau lỗi. Xem [các cờ, sự kiện JSON và mã thoát](README.md#xuất-nhiều-dự-án-bằng-cli) để tích hợp vào script.

### 4.2 Biến môi trường

| Biến | Mặc định | Ý nghĩa |
| --- | --- | --- |
| `RVM_PORT` | `3000` | Cổng nghe. Cổng bị chiếm → `RVM_PORT=8080`. |
| `RVM_HOST` | `127.0.0.1` | Địa chỉ bind. `0.0.0.0` = mở cho máy khác trong LAN (URL in ra + trình duyệt vẫn dùng 127.0.0.1). |
| `RVM_DATA_DIR` | thư mục chứa file chạy | Nơi đặt `settings.json`, `library/`, `workspace/`, `templates/`, `projects/`, cache. |
| `RVM_LIBRARY_MAX_GB` | `5` (hoặc giá trị đã lưu trong UI) | Giới hạn dung lượng kho video, 1–500 GB; ghi đè UI. Ngoài khoảng → bỏ qua + cảnh báo log. |
| `RVM_LIBRARY_MAX_FILES` | `200` (hoặc UI) | Giới hạn số file kho, 10–5000. |
| `RVM_MAX_JOBS` | `1` | Số job chạy cùng lúc, 1–4. Vượt 4 → kẹp về 4; giá trị sai → 1 (kèm cảnh báo log). |
| `RVM_PART_PARALLEL` | `max(1, ncpu/4)`, tối đa 4 | Số **phần** render song song trong 1 job. Mỗi ffmpeg dùng nhiều luồng CPU + RAM; mặc định thấp để máy ít RAM không bị swap. |
| `RVM_MAX_UPLOAD_GB` | `8` | Trần tổng dung lượng upload (multipart). Vượt → 413 với thông báo rõ. 1–512 GB. |
| `RVM_ASR_THREADS` | số lõi CPU | Số luồng CPU cho `whisper-cli` khi nhận dạng phụ đề (ASR local). |
| `RVM_FAKE_GPU_ENCODERS` | — | **Chỉ để test** trên máy không GPU: giả bộ dò thấy encoder (vd `h264_nvenc`). |
| `RVM_PROJECTS_MAX_GB` | `10` | Giới hạn dung lượng kho dự án (`projects/`), 1–1000 GB; ngoài khoảng → dùng mặc định + cảnh báo log. Tối đa 50 dự án. |
| `RVM_FFMPEG_PATH` / `RVM_FFPROBE_PATH` | — | Đường dẫn ffmpeg/ffprobe đặt chỗ khác; phải đặt **cả hai** và file phải tồn tại. |
| `RVM_NO_OPEN` | tắt | `=1` → không tự mở trình duyệt lúc khởi động (server, CI, docker). |
| `RVM_API_TOKEN` | tắt | Bật bảo mật API: mọi request (trừ health) phải có `Authorization: Bearer <token>`; đi kèm `RVM_CORS_ORIGINS` nếu dùng từ trang khác. |
| `RVM_CORS_ORIGINS` | tắt | Danh sách origin được phép gọi API khi bật token (phân tách bằng dấu phẩy). |
| `RUST_LOG` | `radio_video_merger=info` | Bộ lọc log, vd `debug`, `radio_video_merger=debug`. |
| `RVM_WHISPER_CLI_PATH` | — | Đường dẫn/thư mục chứa `whisper-cli` cho ASR local (thứ tự dò: biến này → thư mục dữ liệu → PATH). |
| `RVM_WORKSPACE` | — | **Cũ, giữ tương thích (M8):** gốc của `workspace/` + `fonts.conf`; không đặt thì dùng thư mục dữ liệu chuẩn (`RVM_DATA_DIR` / cạnh exe). |

Ví dụ chạy trên LAN:

```bash
RVM_HOST=0.0.0.0 RVM_PORT=8080 RVM_NO_OPEN=1 ./radio-video-merger
```

Ví dụ chạy server không GUI:

```bash
RVM_NO_OPEN=1 RVM_DATA_DIR=/var/lib/radio-video-studio ./radio-video-merger
```

### 4.3 Thư mục dữ liệu

```
<RVM_DATA_DIR hoặc thư mục chứa exe>/
├── settings.json          # giới hạn kho + lựa chọn giới hạn nền tảng (K2)
├── render_stats.json      # tốc độ render đã đo (K3)
├── presets_config.json    # cấu hình preset (mẫu, có thể xoá)
├── library/               # kho video đã xuất: library/<job_id>/<preset>__<tên>
├── workspace/             # file trung gian của job đang chạy
├── templates/             # template kênh đã lưu
├── projects/              # dự án đã lưu (project.json)
└── cache/silence/         # cache dò im lặng theo hash nội dung (K3)
```

Quy tắc chọn thư mục dữ liệu: `RVM_DATA_DIR` nếu đặt; nếu không, app kiểm thư mục hiện hành đã có `library/` hoặc `workspace/` từ bản cũ chưa (tương thích ngược) rồi mới dùng thư mục chứa file exe. Đường dẫn đang dùng được in ra lúc khởi động và trong `--check`.

---

## 5. Build từ source

### 5.1 Yêu cầu

- Git, Rust 1.78+ (`rustup` stable), `build-essential`/`clang` tuỳ nền tảng.
- FFmpeg + FFprobe trong `PATH`.

```bash
git clone https://github.com/vinhtoday/audio-video-studio.git
cd audio-video-studio
cargo build --release --locked
./target/release/radio-video-merger --check
./target/release/radio-video-merger
```

Windows:

```powershell
git clone https://github.com/vinhtoday/audio-video-studio.git
cd audio-video-studio
cargo build --release --locked
.\target\release\radio-video-merger.exe --check
.\target\release\radio-video-merger.exe
```

Build mất vài phút lần đầu (tải dependency + LTO). Muốn build nhanh khi phát triển: `cargo build` (không `--release`).

### 5.2 Kiểm thử

```bash
cargo test --release --locked        # 559 test (558 pass; golden 449 vector lệnh ffmpeg)
cargo clippy --all-targets -- -D warnings
node scripts/auto_test.mjs           # test hàm thuần auto.js (không cần npm)
python3 scripts/e2e_k3.py            # E2E K2/K3 (tự khởi server, cần ffmpeg)
```

E2E tính năng theo bản (tự khởi server riêng, cần binary release + ffmpeg):
`scripts/e2e_ui_front.py` (0.9.1 + 0.10 — giao diện Cơ bản, nút Tiếp tục +
toast), `scripts/e2e_m2_tiep_noi.py` / `scripts/e2e_m2_ui.py` (0.9.2 — nền
nối tiếp), `scripts/e2e_m3_the_tieu_de.py` / `scripts/e2e_m3_ui.py` (0.9.3 —
thẻ tiêu đề từng phần), `scripts/e2e_k5_batch_dashboard.py` / `e2e_k5_ui.py`
/ `e2e_resources.py` (lô dự án, tài nguyên khi xuất nhiều phần); các script
UI cần `pip install playwright && playwright install chromium`. Bảng mô tả
từng script nằm trong README.md, mục *Kiểm thử*.

E2E cần media mẫu trong `e2e_media/` (hoặc đặt `RVM_E2E_MEDIA`) — các script
UI tự sinh khi thiếu (gọi `scripts/make_media.py`), clone sạch chạy được ngay.

### 5.3 Chạy bộ E2E, CI và kiểm đơn vị JavaScript

Mọi script E2E đều tự sinh media test bằng ffmpeg khi thiếu (clone sạch chạy
được ngay) và chạy với binary `target/release/radio-video-merger` (build
trước bằng `cargo build --release`), từ **thư mục gốc repo**. Muốn chuẩn bị
sẵn media dùng chung (hoặc offline lần đầu):

```bash
python3 scripts/make_media.py   # bộ legacy: e2e_media/legacy/{clip1.mp4, radio8s.mp3, gray.mp4…}
# e2e_media/ gốc (v1.mp4, v2.mp4, a30s.wav, bg.mp4, logo.png, cover.jpg, font.ttf)
#    được sinh tự động bởi e2e_lib.ensure_media() khi script E2E khởi động.
```

Thư mục đổi được bằng biến môi trường: `RVM_E2E_MEDIA` (bộ gốc) và
`RVM_E2E_MEDIA_LEGACY` (bộ legacy).

**CI** (`.github/workflows/ci.yml`) chạy với mỗi push/PR:

| Script | Việc kiểm | Runner |
| --- | --- | --- |
| `e2e_batch.py` | CLI nhiều dự án, dừng/tiếp tục, `--resume` (giữ phần đã xong, chỉ render lại phần thiếu/hỏng, SIGINT, đổi input), trùng tên, LUFS, MP3 và MP4 | ubuntu-24.04 |
| `e2e_c3.py` | Bản xem thử 10 giây + chọn encoder | ubuntu-24.04 |
| `e2e_c4.py` | Chế độ ghép nhiều video + hàng đợi nhiều job | ubuntu-24.04 |
| `e2e_c5_relocate.py` | Chép exe sang thư mục trống, chạy độc lập + gói phát hành | ubuntu-24.04, macos-15 |

CI còn chạy `cargo clippy --all-targets -- -D warnings`,
`cargo test --release --locked` và smoke test `--version` / `--check` trên
Ubuntu, Windows, macOS (job `Build + Test`), cùng `win_smoke.ps1` trên
Windows (job E2E Windows).

Release (`.github/workflows/release.yml`, đẩy tag `v<version>`) dùng thêm:
`package_release.sh` (đóng gói 4 nền tảng + SHA256SUMS) và
`verify_release_assets.py` (mỗi gói đủ 4 file) — job `Kiểm chứng gói` tải
đúng gói từ GitHub Release rồi chạy `--check` trên runner đúng nền tảng
(macos-x64 chạy binary x86_64 qua Rosetta 2 trên runner ARM).

Kiểm đơn vị JavaScript (chạy tay hoặc trước khi gửi PR):

```bash
python3 scripts/check_index_js.py   # node --check 27 module + chạy hàm thuần
node scripts/auto_test.mjs          # hàm thuần auto.js (tóm tắt, ước tính…)
python3 scripts/ui_shots.py out/shots --full   # chụp ảnh giao diện (desktop/mobile × sáng/tối) để xem
```

Script UI cần Playwright; `e2e_p2_cli.py` dùng `psutil` để dò tiến trình
ffmpeg (thiếu thì bỏ qua bước dò, không fail); `e2e_audio_intermediate.py`
cần `numpy`; `e2e_resources.py` chỉ chạy trên Linux (`/proc`).

---

## 6. Kiểm tra cài đặt

```bash
./radio-video-merger --check
```

Kết quả mong muốn:

```text
Radio Video Studio 0.10.0 — kiểm tra cài đặt
Hệ điều hành      : linux x86_64
ffmpeg           : /usr/bin/ffmpeg — ...
ffprobe          : /usr/bin/ffprobe — ...
Encoder           : CPU (libx264)
Preset            : 13 (presets_config.json: ...)
Thư mục dữ liệu   : /path/to/data — đã có
Cổng / máy chủ    : 127.0.0.1:3000 (RVM_HOST, RVM_PORT)
```

Nếu thiếu ffmpeg, app in đúng lệnh cài cho hệ điều hành và cách thêm PATH rồi thoát mã 1. Kiểm tra API khi server đang chạy:

```bash
curl -s http://127.0.0.1:3000/api/health
# {"encoders":["libx264"],"ffmpeg":true,"ok":true,"queue":{...},"version":"0.10.0"}
```

---

## 7. Dùng lần đầu (5 bước)

1. Mở <http://127.0.0.1:3000> — mặc định ở chế độ **Cơ bản** (~11 ô).
2. Kéo video vào ô **Video**, audio radio vào ô **Audio** (nhiều file được, nối tiếp).
3. Chọn nền tảng (TikTok, Facebook, YouTube, Instagram, X…). Chọn nhiều → render song song.
4. Xem thẻ **Tóm tắt tự động**: app đã chọn khung, chia phần, chuẩn hoá âm lượng, fade… Bấm **Đổi** để chỉnh, **Tự động** để trả về quy tắc.
5. Bấm **Xuất**. Theo dõi tiến độ, tải file hoặc zip khi xong.

Mẹo:

- Audio dài hơn giới hạn nền tảng → app tự chia phần; mở **Nâng cao** để chọn chiến lược (theo giới hạn / khuyến nghị / mỗi N phút / không chia), kéo điểm cắt, gắn nhãn "Phần i/n".
- Muốn giữ đúng chất lượng gốc: chọn preset **Giữ nguyên gốc**.
- Muốn chỉ xuất âm thanh: chọn **Tách âm thanh (MP3)** — không cần video.
- Trước khi xuất audio vài giờ, dùng **Đo nhanh 3 s** để có ước tính dung lượng/thời gian; app từ chối nếu đĩa trống < 3× ước tính (file render + bản kho + zip cùng lúc).

---

## 8. Khắc phục sự cố

| Triệu chứng | Nguyên nhân & cách xử lý |
| --- | --- |
| Nhấp đúp rồi cửa sổ đóng ngay | App thoát vì lỗi khởi động (thường thiếu ffmpeg). Mở `error.log` cạnh file chạy, hoặc chạy `./radio-video-merger --check` trong terminal. |
| Báo `THIẾU CÔNG CỤ: ffmpeg` dù đã cài | Terminal cũ chưa có PATH mới → mở terminal mới. Windows: `Get-Command ffmpeg`; hoặc chỉ đường dẫn bằng `RVM_FFMPEG_PATH` / `RVM_FFPROBE_PATH`. |
| Tự tải ffmpeg lâu/thất bại | Lần đầu tải ≈ 50–100 MB từ gyan.dev/GitHub; mạng chặn hoặc thư mục không ghi được → cài ffmpeg theo hệ điều hành, hoặc chép binary cạnh file chạy. |
| Antivirus/Defender cảnh báo | Binary chưa ký số nên bị cảnh báo heuristics: thêm thư mục chứa file vào loại trừ, hoặc build từ source. |
| `Không bind được 127.0.0.1:3000` | Cổng bị chiếm → `RVM_PORT=3001`. |
| Trình duyệt không tự mở | Máy không có GUI hoặc trình duyệt mặc định hỏng → tự mở URL in trong console. |
| Máy khác trong LAN không mở được | Mặc định chỉ lắng nghe 127.0.0.1 → chạy `RVM_HOST=0.0.0.0`, mở cổng tường lửa, dùng IP LAN. |
| Chọn GPU nhưng xuất bằng CPU | Encoder GPU không dò được (driver, bản ffmpeg thiếu `libvpl`/NVENC/AMF). `--check` xem danh sách; app tự rơi về libx264 và ghi chú trong job. |
| `Cần trống … GB` khi tạo job | App kiểm đĩa còn `tổng input × 3`; dọn đĩa hoặc đặt `RVM_DATA_DIR` sang ổ khác. Với K3 còn kiểm 3× ước tính output (file render + bản kho + zip). |
| Kho video tự xoá file | Giới hạn kho mặc định 5 GB / 200 file; tăng trong UI hoặc bằng `RVM_LIBRARY_MAX_GB` / `RVM_LIBRARY_MAX_FILES`. File cũ nhất bị xoá sau mỗi job. |
| Job lỗi giữa chừng | Thẻ **Hàng đợi** → **Thử lại** (chạy lại đúng input đã upload); với job chia phần dùng **Tiếp tục các phần chưa xong**. |
| Muốn đặt lại cấu hình | Xoá `settings.json` + `templates/` trong thư mục dữ liệu (đường dẫn in ở `--check`); giữ `library/` nếu muốn giữ video. |
| Linux: `version 'GLIBC_2.39' not found` | Distro cũ hơn Ubuntu 24.04 → build từ source trên máy đó. |
| Audio dài bị chia nhiều phần quá mức | Mở **Nâng cao** → chiến lược chia: chọn "Theo giới hạn từng nền tảng" hoặc "Mỗi N phút" lớn hơn; kiểm tra giới hạn tier của preset. |
| "Tiếp tục" không xuất hiện | Chỉ job **chia phần** bị huỷ/lỗi trong phiên hiện tại mới có; job đã xoá hoặc đã restart app thì phải tạo job mới. |

---

## 9. Cập nhật & gỡ cài đặt

**Cập nhật:** tải gói mới, dừng app, chép đè file thực thi (giữ nguyên `settings.json`, `library/`, `templates/`, `projects/`). Nếu bản mới đổi format `settings.json`, app vẫn đọc được các trường cũ và tự điền mặc định.

**Gỡ cài đặt:** xoá thư mục chứa file thực thi. Nếu muốn xoá toàn bộ dữ liệu, xoá thêm `library/`, `workspace/`, `templates/`, `projects/`, `settings.json`, `render_stats.json`, `cache/` trong thư mục dữ liệu (đường dẫn xem ở `--check`).

---

## 10. Bảo mật khi chạy

- Mặc định app chỉ bind `127.0.0.1` — không ai ngoài máy gọi được API.
- Cần expose ra LAN/Internet: đặt token `RVM_API_TOKEN` (chuỗi dài ngẫu nhiên), **không dùng port forwarding trực tiếp** nếu chưa có token; cân nhắc reverse proxy + HTTPS.
- Token không commit vào code/issue. Nếu lỡ lộ: đổi token, khởi động lại app.
- `RVM_CORS_ORIGINS` chỉ mở đúng origin cần thiết (vd `http://localhost:5173`).
- App chạy local, nhưng file upload/output nằm trong thư mục dữ liệu — hãy bảo vệ quyền đọc/ghi của thư mục đó trên máy dùng chung.

---

## 11. Đóng gói & phát hành (dành cho maintainer)

```bash
# Build + đóng gói Linux (ví dụ)
cargo build --release --locked
scripts/package_release.sh target/release/radio-video-merger 0.10.0 linux-x64 tar.gz dist

# Kiểm workflow
actionlint
```

Quy trình phát hành:

1. Cập nhật `version` trong `Cargo.toml`, `docs/openapi.json`, badge README.
2. Chạy `cargo test --release`, `cargo clippy --all-targets -- -D warnings`, `node scripts/auto_test.mjs`, E2E.
3. Commit, tag `v<phiên bản>`, push tag → GitHub Actions build 4 nền tảng và tạo release + `SHA256SUMS.txt`.
4. Kiểm `win_smoke.ps1` trên Windows (job CI `e2e-windows` chạy tự động).

---

## 12. Câu hỏi thường gặp

**Có cần Internet không?** Không, sau khi có ffmpeg. Chỉ cần mạng khi lần đầu tự tải ffmpeg, hoặc khi chủ động chọn ASR online.

**App có gửi audio đi đâu không?** Không, trừ khi bạn chọn engine ASR online. Mặc định ASR chạy local bằng whisper.cpp.

**Có chạy trên ARM Linux không?** Gói phát hành hiện có Linux x64; ARM hãy build từ source.

**Có hỗ trợ GPU không?** Có, nếu ffmpeg build có NVENC/QSV/AMF và driver tương ứng; app tự dò và rơi về CPU khi lỗi.

**Một lần xuất nhiều file thì ở đâu?** Nhiều preset → zip trong thẻ Hàng đợi và Kho video; một preset → một file `.mp4`/`.mp3`.

**Vì sao audio 30 phút lại thành 3 phần?** Preset TikTok mặc định tier 10 phút. Đổi tier trong **Nâng cao → Giới hạn nền tảng**, hoặc chọn chiến lược "Không chia" nếu chấp nhận cắt cụt.

---

Nếu vẫn gặp lỗi: mở issue kèm `--check`, `error.log`, bước tái hiện và phiên bản hệ điều hành tại <https://github.com/vinhtoday/audio-video-studio/issues>.
