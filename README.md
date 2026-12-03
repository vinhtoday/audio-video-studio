# 🎧 Radio Video Studio

**Ghép audio radio vào video và xuất đồng loạt cho mọi nền tảng — TikTok, Reels, YouTube Shorts, Facebook, Instagram, Threads, X — chỉ bằng 1 cú bấm.**

[![CI](https://github.com/vinhtoday/audio-video-studio/actions/workflows/ci.yml/badge.svg)](https://github.com/vinhtoday/audio-video-studio/actions/workflows/ci.yml)
[![Release](https://img.shields.io/badge/release-0.6.0-6366f1)](RELEASE-0.6.0.md)
[![Downloads](https://img.shields.io/badge/tải-Windows%20%7C%20macOS%20%7C%20Linux-0ea5e9)](https://github.com/vinhtoday/audio-video-studio/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-334155)](LICENSE)

Web app chạy local (Rust + Axum + FFmpeg): **tải bản chạy sẵn** về (Windows / macOS / Linux — không cần cài Rust), mở trình duyệt, dùng. Toàn bộ xử lý video/audio chạy trên máy bạn. **Ngoại lệ duy nhất:** tính năng **phụ đề tự động (ASR)** gửi đoạn audio tới dịch vụ nhận dạng giọng nói online của z.ai (xem [Phụ đề tự động chạy thế nào](#-phụ-đề-tự-động-chạy-thế-nào)) — nếu không bật tính năng này thì không có file nào rời khỏi máy.

![Giao diện tối](docs/screenshot-dark.png)

## ✨ Tính năng

| Nhóm | Chi tiết |
| --- | --- |
| 🎬 **Ghép video + audio** | Nhiều clip, kéo–thả sắp thứ tự. Nhiều file audio nối tiếp. Chuỗi video **tự lặp** cho hết bài nhạc, cắt đúng thời lượng audio, bỏ tiếng gốc. |
| 📱 **9 preset nền tảng** | TikTok 9:16, Facebook Feed 4:5, Facebook/YouTube 16:9, Instagram 1:1, Threads 4:5, X 16:9, giữ nguyên gốc, tuỳ chỉnh W×H, **tách âm thanh MP3**. Chọn nhiều → **render song song**. |
| 🎵 **Tách âm thanh (MP3)** | Preset cuối trong danh sách: xuất **MP3 320 kbps / 44,1 kHz stereo** từ audio đã ghép (áp dụng âm lượng + fade-out), không kèm video. Chỉ chọn mỗi preset này thì **không cần upload video**. Kết hợp với preset video → zip chứa cả `.mp3` + `.mp4`; tên file `<tên>_audio_only.mp3` theo quy tắc "Tên sản phẩm". |
| 🔀 **Chuyển cảnh** | xfade giữa các clip: fade / smoothleft / circleopen / dissolve, thời lượng 0–1s. |
| 🎞️ **3 chế độ khớp khung** | Che lấp (crop) · viền đen (pad) · nền mờ (blur). |
| ✍️ **Chữ overlay** | Tiêu đề chương trình: font hệ thống hoặc upload `.ttf`/`.otf`, cỡ/màu/viền, vị trí trên/giữa/dưới, hẹn giờ hiện từ–đến. Escape an toàn `:` `'` `\` `%` + UTF-8 tiếng Việt. |
| 💬 **Phụ đề burn-in** | **Tự động nhận diện giọng nói (ASR — dùng dịch vụ online)** sinh phụ đề — hoặc dùng tệp `.srt` sẵn. Màu hex tự đổi sang ASS `&H00BBGGRR&`. |
| 💧 **Watermark** | Tên kênh (text) hoặc logo PNG/JPG/WEBP; 5 vị trí, độ đục, lề; chế độ **di chuyển 4 góc chống crop**; tự né **safe-zone** từng nền tảng. |
| 🎚️ **Audio** | Âm lượng 0–200%, fade-out cuối bài, chế độ nhanh (giữ codec). Bật lớp overlay thì fast-mode tự tắt (filter buộc re-encode) — UI cảnh báo ngay. |
| 👀 **Xem trước trực tiếp** | Khung đúng tỉ lệ preset + safe-zone + chữ + watermark render bằng CSS ngay trong app, chưa cần ffmpeg. |
| 📼 **Kho video** | Section cuối trang, tự nạp sau mỗi lần xuất: xem trực tiếp (stream hỗ trợ Range/seek), tải xuống, xoá. |
| 🗄️ **Giới hạn lưu trữ** (A3) | Kho video mặc định **5 GB / 200 file** (sửa trong UI hoặc `settings.json`; env `RVM_LIBRARY_MAX_GB`, `RVM_LIBRARY_MAX_FILES` ghi đè). Vượt ngưỡng → tự xoá file **cũ nhất** (sau mỗi job + lúc khởi động), không bao giờ đụng file job đang chạy; file đơn lớn hơn giới hạn được giữ lại + cảnh báo. Thanh dung lượng cảnh báo màu khi ≥ 80%; nút **Dọn ngay** xoá về 70% có xác nhận. Trước khi render, kiểm tra đĩa còn `tổng input × 3` — thiếu chỗ thì từ chối job với số GB còn/cần (statvfs / Windows API). |
| 🏷️ **Tên sản phẩm** (A2) | Nhập tên ở bước Xuất → file tải về mang đúng tên đó: 1 preset `<tên>.mp4`, nhiều preset `<tên>_<preset>.mp4` + zip `<tên>.zip`. Làm sạch an toàn (NFC, ≤100 ký tự, xoá ký tự cấm, né tên Windows như `CON`); tuỳ chọn **bỏ dấu tiếng Việt** (`Kem chống nắng` → `Kem-chong-nang`). Trùng tên trong kho tự thành ` (2)`, ` (3)` — không bao giờ ghi đè. Header tải về dùng `filename` + `filename*` RFC 6266 nên trình duyệt hiện đúng dấu tiếng Việt. |
| 🌗 **Giao diện** | Dark/Light theo hệ điều hành, responsive từ 375px, tiếng Việt, **1 luồng tuyến tính 5 bước** (Nguồn → Nền tảng → Xem trước → Tuỳ chọn → Xuất) + kho video ở cuối — chỉ đúng 1 nút Xuất trên toàn trang. |
| ✨ **Giao diện v2** | Làm mới theo phong cách uiverse.io / lucianlabs UX/UI: nền aurora trôi, card thuỷ tinh viền gradient, nút Xuất có viền sáng quay + ripple, nhóm pill có **con trỏ trượt**, **checkbox → công tắc**, thanh kéo phát sáng, vùng thả file viền gradient, chip preset viền gradient, toast thuỷ tinh có thanh thời gian (dừng khi rê chuột), modal nảy vào. JS thêm: theo dõi **3 bước ở hero** (tick khi xong), nghe thử audio ngay trong thẻ (mini player), nút **về đầu trang**, tooltip, phím tắt **Ctrl/⌘ + Enter** để xuất, nút Xuất chuyển **đang chạy → xong** kèm pháo giấy, đếm ký tự tên sản phẩm, card hiện dần khi cuộn. Mọi hiệu ứng tắt khi hệ chọn giảm chuyển động; theme sáng/tối đều được chỉnh riêng. |
| ✂️ **Tự chia phần** (B2) | Audio dài hơn `max_duration_sec` của preset: chọn **Cắt cụt** (hành vi cũ, mặc định) hoặc **Chia phần**. Chia thành **số phần tối thiểu**, dài gần đều nhau, **ưu tiên cắt tại đoạn im lặng** (`silencedetect`, trong ±15% độ dài phần), không phần vượt giới hạn, không phần ngắn hơn 5s. Mỗi phần là **một job con riêng** (tiến độ / huỷ / tải riêng), audio lấy đúng đoạn, video lặp từ đầu, fade-in 0.15s / fade-out 0.3s ở điểm cắt. Tên `<tên>_phan1.mp4`… (nhiều preset: `<tên>_<preset>_phan1.mp4`), zip gom vào thư mục từng preset. Tuỳ chọn gắn nhãn **"Phần i/n"** (vị trí, cỡ, màu; mặc định tắt). UI cảnh báo "Audio 8:20 > 3:00 → sẽ chia thành 3 phần", xem trước các điểm cắt trên thanh thời gian, **kéo tay từng điểm** hoặc dùng phím mũi tên (Shift = 5s); chế độ chia và tuỳ chọn nhãn được ghi nhớ. |
| 🔁 **Loop mượt** (B4) | Khi chuỗi video ngắn hơn audio phải lặp: **crossfade tại điểm nối** `loop_crossfade_sec` (0 = tắt, mặc định **0.5s**, thanh kéo 0–2s). Gọi chuỗi đã ghép là C dài D: dựng **đơn vị lặp** `U = xfade(C[f:D], C[0:f], fade, f, offset = D − 2f)` dài `D − f` rồi lặp U (`-stream_loop -1`) cho hết audio — khung cuối của U nối liền khung đầu của U, không còn "nhảy" cảnh. Điều kiện `D ≥ 2f + 0.5`: không đủ thì **tự giảm f**, chuỗi dưới 1s thì **tắt crossfade** và báo trên UI. Đơn vị lặp dựng thành một pass riêng nên mọi chế độ khung (crop/pad/blur) và xfade giữa các clip đều được áp trước, còn chữ / watermark / visualizer **vẽ sau khi lặp** nên không bị crossfade; mỗi phần khi chia phần (B2) tự lặp lại từ đầu. `f` được **làm tròn theo số khung nguyên** (fade kết thúc sớm đúng 1 khung) để điểm nối không còn phần dư blend và không bị trùng/mất khung. |
| ✂️ **Trim audio** (B4) | Mỗi file audio có **2 tay kéo trên dạng sóng** (`decodeAudioData` vẽ canvas; chuột / cảm ứng / bàn phím ← → ±0.1s, Shift ±1s, Home/End) và 2 ô nhập `mm:ss.s`; **Nghe thử đoạn**, **Đặt lại**, **Cắt im lặng đầu/cuối** (`POST /api/audio-silence`, `silencedetect` chạy trong `spawn_blocking`). Server áp `atrim` + `asetpts` **trước khi nối**, fade-in 0.15s / fade-out 0.3s tại điểm trim (không fade khi trim sát mép file gốc), và **mọi tính toán độ dài** (lặp, chia phần, cảnh báo giới hạn, `-t`) dùng độ dài sau trim. Payload `audio_trim: [{index, start, end}]` theo **thứ tự file**; đổi file là mất trim cũ. Hợp lệ hoá trả 400 rõ ràng: `start < end`, trong `[0, duration]`, tối thiểu 1 giây. File > 200MB (hoặc > 90 phút) bỏ qua vẽ sóng, chỉ nhập số. |

### Xử lý "cứng" các edge-case thực tế

- **Video quay điện thoại** (rotation metadata) → tự xoay đúng chiều trước khi scale/crop.
- **VFR** (variable frame rate), **4K**, **MKV/WebM/MOV/VP9** → chuẩn hoá tự động.
- File hỏng / giả mạo đuôi `.mp4`/`.mp3` → từ chối với thông báo rõ ràng, không treo.
- Font tiếng Việt: tự sinh `fonts.conf` cho ffmpeg, không lỗi ô vuông.
- Job lỗi/song công đều tự dọn workspace — không phình đĩa.
- Preset thêm/sửa bằng `presets_config.json` — **không cần build lại**.

![Giao diện sáng](docs/screenshot-light.png)

## 🚀 Chạy app

### 📦 Tải bản chạy sẵn (không cần Rust)

Mỗi bản phát hành có binary đã build cho 4 nền tảng ở trang **Releases**:
<https://github.com/vinhtoday/audio-video-studio/releases/latest>

| Máy của bạn | Tải file | Cách chạy |
| --- | --- | --- |
| Windows 64-bit | `radio-video-studio-<phiên bản>-windows-x64.zip` | Giải nén → nhấp đúp `radio-video-merger.exe` (hoặc chạy trong PowerShell để xem log) |
| macOS Apple Silicon (M1/M2/M3/M4) | `…-macos-arm64.tar.gz` | `tar -xzf <file>` → `./radio-video-merger` |
| macOS Intel | `…-macos-x64.tar.gz` | như trên |
| Linux x64 (Ubuntu 24.04+, Debian 13, Fedora 40+; glibc ≥ 2.39) | `…-linux-x64.tar.gz` | như trên |

Mỗi gói gồm 1 thư mục cùng tên chứa: file thực thi, `presets_config.json` (mẫu — xoá cũng được), `README.md`, `LICENSE`, `RELEASE-<phiên bản>.md`. Frontend **nhúng sẵn trong binary**: chép riêng file thực thi sang thư mục khác vẫn đủ chức năng (kiểm bằng E2E `scripts/e2e_c5_relocate.py`). Mỗi release kèm `SHA256SUMS.txt` để đối chiếu file tải.

**Lần chạy đầu** app cần **FFmpeg + FFprobe** (mục dưới). Máy chưa có và đang có mạng → app tự tải bản ffmpeg chính thức về đặt cạnh file chạy (≈ 50–100 MB, từ gyan.dev / GitHub), không cần cài gì thêm. Không tải được (mạng chặn, thư mục chỉ đọc) → app in hướng dẫn cài đúng theo hệ điều hành, ghi thêm vào `error.log` cạnh file chạy rồi thoát.

- **Windows**: SmartScreen chặn "Windows đã bảo vệ máy bạn" → **Thêm thông tin → Vẫn chạy**. Binary chưa ký số (chưa có chứng thư ký mã); mã nguồn và workflow build đều công khai để tự build nếu muốn.
- **macOS**: Gatekeeper chặn app tải về chưa ký → `xattr -d com.apple.quarantine ./radio-video-merger` (hoặc System Settings → Privacy & Security → **Open anyway**).
- **Linux**: `chmod +x radio-video-merger` nếu công cụ giải nén không giữ quyền; bản Linux build trên Ubuntu 24.04 nên cần glibc ≥ 2.39 — distro cũ hơn hãy build từ source.

Kiểm tra máy đã sẵn sàng chưa (không tạo thư mục, không mở trình duyệt, thoát ngay):

```bash
./radio-video-merger --check      # phiên bản, ffmpeg/ffprobe, encoder, preset, thư mục dữ liệu, cổng…
./radio-video-merger --version    # chỉ in phiên bản
```

```text
Radio Video Studio 0.6.0 — kiểm tra cài đặt
Hệ điều hành      : linux x86_64
File chạy         : /opt/radio-video-studio/radio-video-merger
ffmpeg           : /usr/bin/ffmpeg — ffmpeg version 7.1.5-0+deb13u1 Copyright (c) 2000-2026 the FFmpeg developers
ffprobe          : /usr/bin/ffprobe — ffprobe version 7.1.5-0+deb13u1 Copyright (c) 2007-2026 the FFmpeg developers
Encoder           : CPU (libx264)
Encoder tự động   : CPU (libx264)
Preset            : 10 (presets_config.json: /opt/radio-video-studio/presets_config.json)
Thư mục dữ liệu   : /opt/radio-video-studio — đã có
Kho video         : tối đa 5 GB / 200 file (RVM_LIBRARY_MAX_GB, RVM_LIBRARY_MAX_FILES)
Hàng đợi          : tối đa 1 job chạy cùng lúc (RVM_MAX_JOBS)
Cổng / máy chủ    : 127.0.0.1:3000 (RVM_HOST, RVM_PORT)
```

### Yêu cầu (chỉ khi build từ source)

- **FFmpeg + FFprobe** trong `PATH` — xem mục "Cài FFmpeg theo hệ điều hành" bên dưới.
- [Rust](https://rustup.rs/) 1.78+ (Cargo.lock v4 cần cargo ≥ 1.78).

### Từ source

```bash
git clone https://github.com/vinhtoday/audio-video-studio.git
cd audio-video-studio
cargo build --release --locked
./target/release/radio-video-merger          # Windows: target\release\radio-video-merger.exe
# Mở http://127.0.0.1:3000 (app tự mở trình duyệt)
```

### Cài FFmpeg theo hệ điều hành

| Hệ điều hành | Lệnh | Ghi chú |
| --- | --- | --- |
| Windows 10/11 (PowerShell) | `winget install --id Gyan.FFmpeg -e` | hoặc `choco install ffmpeg`; hoặc tải `ffmpeg-release-essentials.zip` tại <https://www.gyan.dev/ffmpeg/builds/>, giải nén rồi thêm thư mục `bin` của nó vào PATH |
| macOS (Homebrew) | `brew install ffmpeg` | MacPorts: `sudo port install ffmpeg` |
| Ubuntu / Debian / Linux Mint | `sudo apt install ffmpeg` | |
| Fedora / RHEL / Alma | `sudo dnf install ffmpeg` | RHEL cần bật kho RPM Fusion |
| Arch / Manjaro | `sudo pacman -S ffmpeg` | |

Sau khi cài, **mở cửa sổ terminal mới** để PATH cập nhật rồi chạy `./radio-video-merger --check`. Dùng bản ffmpeg build riêng không muốn đưa vào PATH? Đặt `ffmpeg` + `ffprobe` cạnh file chạy (hoặc trong thư mục `bin/` cạnh đó), hoặc chỉ đường dẫn bằng `RVM_FFMPEG_PATH` + `RVM_FFPROBE_PATH`.

### Biến môi trường

| Biến | Mặc định | Ý nghĩa |
| --- | --- | --- |
| `RVM_PORT` | `3000` | Cổng nghe. Cổng bị chiếm → `RVM_PORT=8080`. |
| `RVM_HOST` | `127.0.0.1` | Địa chỉ bind. `0.0.0.0` = mở cho máy khác trong LAN (URL in ra + trình duyệt vẫn dùng 127.0.0.1). |
| `RVM_DATA_DIR` | thư mục chứa file chạy | Nơi đặt `settings.json`, `library/`, `workspace/`, `templates/` (mục "Thư mục dữ liệu"). |
| `RVM_LIBRARY_MAX_GB` | `5` (hoặc giá trị đã lưu trong UI) | Giới hạn dung lượng kho video, 1–500 GB; ghi đè UI. Ngoài khoảng → bỏ qua + cảnh báo log. |
| `RVM_LIBRARY_MAX_FILES` | `200` (hoặc UI) | Giới hạn số file kho, 10–5000. |
| `RVM_MAX_JOBS` | `1` | Số job chạy cùng lúc, 1–4. Vượt 4 → kẹp về 4; giá trị sai → 1 (kèm cảnh báo log). |
| `RVM_MAX_PARALLEL` | `ncpu/2`, tối đa 4 | Số job con (preset) render song song trong 1 job. |
| `RVM_FFMPEG_PATH` / `RVM_FFPROBE_PATH` | — | Đường dẫn ffmpeg/ffprobe đặt chỗ khác; phải đặt **cả hai** và file phải tồn tại. |
| `RUST_LOG` | `radio_video_merger=info` | Bộ lọc log, vd `debug`, `radio_video_merger=debug`. |
| `RVM_FAKE_GPU_ENCODERS` | — | **Chỉ để test** trên máy không GPU: giả bộ dò thấy encoder (vd `h264_nvenc`). |

```bash
RVM_PORT=8080 ./radio-video-merger            # đổi cổng (mặc định 3000)
RVM_HOST=0.0.0.0 ./radio-video-merger         # mở cho máy khác trong LAN
                                              # (mặc định 127.0.0.1 — chỉ máy mình)
RVM_MAX_JOBS=2 ./radio-video-merger           # 2 job chạy cùng lúc (hàng đợi)
RVM_MAX_PARALLEL=2 ./radio-video-merger       # giới hạn render song song trong 1 job
RVM_FFMPEG_PATH=/path/ffmpeg \
RVM_FFPROBE_PATH=/path/ffprobe ./radio-video-merger   # ffmpeg đặt chỗ khác
RVM_DATA_DIR=/path/to/data ./radio-video-merger       # đặt chỗ lưu dữ liệu
```

### Thư mục dữ liệu

`settings.json`, `library/` (kho video đã xuất), `workspace/` (job đang chạy) và `templates/` (template kênh) nằm trong **thư mục chứa file exe**. Thay đổi bằng `RVM_DATA_DIR` (đường dẫn đang dùng in ra lúc khởi động và trong `--check`).

Tương thích ngược: nếu thư mục hiện hành (nơi bạn gọi lệnh) đã có `library/` hoặc `workspace/` từ bản cũ mà thư mục exe chưa có, app dùng thư mục hiện hành và ghi cảnh báo trong log — kho video cũ không bị mất. Muốn chuyển hẳn sang thư mục exe: đặt `RVM_DATA_DIR`, hoặc di chuyển `library/` + `workspace/` + `settings.json` sang đó rồi xoá bản cũ.

`presets_config.json` được tìm ở thư mục hiện hành trước, rồi thư mục chứa file exe (nên bản phát hành chạy từ thư mục nào cũng đọc được file mẫu đi kèm).

Frontend nhúng thẳng trong binary — 1 file chạy được, không cần nginx, không cần thư mục `static/`.

### Khắc phục sự cố

| Triệu chứng | Nguyên nhân & cách xử lý |
| --- | --- |
| Nhấp đúp rồi cửa sổ đóng ngay, không thấy gì | App thoát vì lỗi khởi động (thường là thiếu ffmpeg). Mở `error.log` cạnh file chạy, hoặc chạy trong terminal `./radio-video-merger --check` để xem hướng dẫn. |
| Báo `THIẾU CÔNG CỤ: ffmpeg` dù đã cài | Terminal cũ chưa có PATH mới → mở terminal mới. Windows: kiểm `Get-Command ffmpeg`; hoặc chỉ đường dẫn bằng `RVM_FFMPEG_PATH` / `RVM_FFPROBE_PATH`. |
| Tự tải ffmpeg lâu / thất bại | Lần đầu tải ≈ 50–100 MB từ gyan.dev / GitHub; mạng chặn hoặc thư mục không ghi được → cài ffmpeg theo hệ điều hành, hoặc chép binary cạnh file chạy. |
| `Không bind được 127.0.0.1:3000` | Cổng bị app khác chiếm → `RVM_PORT=3001`. |
| Trình duyệt không tự mở | Máy không có GUI (server) hoặc trình duyệt mặc định hỏng → tự mở URL in trong console, vd `http://127.0.0.1:3000`. |
| Điện thoại / máy khác trong LAN không mở được | Mặc định chỉ lắng nghe 127.0.0.1 → chạy với `RVM_HOST=0.0.0.0`, mở cổng trong tường lửa, dùng IP LAN của máy. |
| Chọn GPU nhưng xuất bằng CPU | Encoder GPU không dò được (thiếu driver, bản ffmpeg không có): `--check` xem danh sách. NVIDIA cần driver mới; Intel QSV cần ffmpeg có `libvpl`; AMD AMF cần driver. App tự rơi về libx264 và ghi chú trong job — không mất bản xuất. |
| `Cần trống … GB` khi tạo job | Trước khi render app kiểm đĩa còn `tổng input × 3` → dọn đĩa hoặc đặt `RVM_DATA_DIR` sang ổ khác. |
| Kho video tự xoá file | Giới hạn kho (mặc định 5 GB / 200 file): tăng trong UI hoặc bằng `RVM_LIBRARY_MAX_GB` / `RVM_LIBRARY_MAX_FILES`; file cũ nhất bị xoá sau mỗi job. |
| Job lỗi giữa chừng | Thẻ **Hàng đợi** → **Thử lại** (chạy lại đúng input đã upload); xem stderr ffmpeg trong chi tiết job. |
| Muốn đặt lại cấu hình | Xoá `settings.json` + `templates/` trong thư mục dữ liệu (đường dẫn in ở `--check`); giữ `library/` nếu muốn giữ video. |
| Antivirus/Defender cảnh báo | Binary chưa ký số; build từ source bằng `cargo build --release` nếu không muốn thêm ngoại lệ. |
| Linux: `version 'GLIBC_2.39' not found` | Distro cũ hơn Ubuntu 24.04 → build từ source trên máy đó. |

## ☁️ Phụ đề tự động chạy thế nào

Tính năng **"✨ Tự động (nhận diện giọng nói)"** KHÔNG chạy local: app tách
audio thành các đoạn 30 giây, rồi gọi CLI `z-ai` (SDK `z-ai-web-dev-sdk`) —
CLI này đọc file audio, **mã hoá base64 và gửi lên dịch vụ nhận dạng giọng
nói online của z.ai** (`POST <baseUrl>/audio/asr`, địa chỉ dịch vụ nằm trong
file cấu hình `.z-ai-config` của máy chạy app) rồi nhận lại văn bản. Nghĩa là:

- **Đoạn audio radio của bạn được gửi ra internet** tới dịch vụ ASR khi (và
  chỉ khi) bạn bật chế độ phụ đề tự động.
- Máy chạy app cần cài `z-ai` CLI và có file cấu hình `.z-ai-config` hợp lệ
  (có `baseUrl` + `apiKey`), nếu không tính năng sẽ báo lỗi "không chạy được
  z-ai" và job phụ đề tự động thất bại (các phần khác vẫn chạy bình thường).
- Không muốn gửi dữ liệu đi? Dùng tệp `.srt` sẵn — toàn bộ phần còn lại của
  app (ghép video, render, encode…) chạy 100% trên máy bạn bằng FFmpeg.

UI đã gắn nhãn **"Dùng dịch vụ online"** cạnh nút bật ASR để người dùng biết
trước khi chọn.

## 🧩 Kiến trúc & pipeline

```
audio   →  [0] (có trim hoặc >1 file) atrim/asetpts + fade-in/out tại điểm trim từng file → nối (concat) → từ đây mọi tính toán độ dài dùng độ dài SAU trim
clips   →  [1] chuẩn hoá từng clip (áp rotation, W×H, fps, yuv420p, -an)
       →  [2] ghép: concat (-c copy)  hoặc  chuỗi xfade (re-encode)          = C (dài D)
       →  [3] dựng OverlaySpec theo FrameCtx preset (subtitles → drawtext → wm text → logo)
       →  [3b] cần lặp (D < audio) → dựng đơn vị lặp U = xfade(C[f:D], C[0:f]) dài D − f   (B4)
       →  [4] -stream_loop -1 (U hoặc C) + audio radio + volume/fade + -t <audio_dur> + burn overlay (SAU khi lặp)
```

| File | Trách nhiệm |
| --- | --- |
| `src/main.rs` | Khởi động, graceful shutdown (kill ffmpeg, dọn workspace). |
| `src/routes.rs` | HTTP API + stream Range + library + multipart streaming xuống đĩa. |
| `src/jobs.rs` | Job cha (1 upload) → job con (1 preset), semaphore song song, ASR autosub, cleanup. |
| `src/ffmpeg.rs` | Xây lệnh ffmpeg/ffprobe — hàm thuần, unit test từng preset × fit mode, đơn vị lặp crossfade (`loop_unit_filter`, `loop_crossfade_sec`), chuỗi trim audio (`trim_filter_chain`, `build_audio_merge_args`). |
| `src/split.rs` | Chia phần (B2): tính kế hoạch phần, dò điểm im lặng (`silencedetect`, dùng chung cho "Cắt im lặng đầu/cuối"). |
| `src/textover.rs` | drawtext / subtitles / watermark — biên filter, escape an toàn, safe-zone. |
| `src/presets.rs` | 9 preset builtin + override/thêm từ `presets_config.json`. |
| `src/zipwriter.rs` | Zip writer "stored" tự viết (CRC32, local header, central dir). |
| `src/fontconfig.rs` | Liệt kê font hệ thống + sinh fonts.conf cho ffmpeg. |
| `static/index.html` | Toàn bộ UI (SPA thuần, không build step). |

Ví dụ filter `pad` cho TikTok 1080×1920:

```
[0:v]scale=w='min(1080,iw*1920/ih)':h='min(1920,ih*1080/iw)':
force_original_aspect_ratio=decrease:force_divisible_by=2,
pad=1080:1920:(ow-iw)/2:(oh-ih)/2:color=black[v]
```

## 🔌 API

| Method | Endpoint | Chức năng |
| --- | --- | --- |
| `GET` | `/api/presets` | Danh sách preset (+ safe-zone, max duration). |
| `GET` | `/api/fonts` | Font hệ thống cho dropdown. |
| `POST` | `/api/jobs` | Tạo job: multipart `videos`* + `audio`* + `subtitle?` + `logo?` + `font?` + `options` (JSON). |
| `GET` | `/api/jobs/{id}` | Trạng thái + tiến độ từng preset. |
| `POST` | `/api/jobs/{id}/cancel` | Huỷ job (kill toàn bộ ffmpeg con). |
| `POST` | `/api/audio-silence` | Dò im lặng đầu/cuối của 1 file audio (multipart `audio`) → gợi ý `{start, end, duration, silences}` cho nút "Cắt im lặng đầu/cuối". |
| `GET` | `/api/jobs/{id}/download` | Zip tất cả output (≥2 preset) hoặc file duy nhất. |
| `GET` | `/api/jobs/{id}/download/{preset}` | Tải 1 output. |
| `GET` | `/api/jobs/{id}/stream/{preset}` | Stream inline hỗ trợ Range (seek được). |
| `GET` | `/api/library` | Kho output đã xuất. |
| `GET` | `/api/library/{job}/{preset}/stream` · `/download` | Stream/tải từ kho. |
| `DELETE` | `/api/library/{job}/{preset}` | Xoá khỏi kho. |

Ví dụ `options`:

```json
{
  "volume": 80, "fade_out": 1, "fast_mode": false, "fit_mode": "pad",
  "xfade_duration": 0.5, "xfade_transition": "fade",
  "loop_crossfade_sec": 0.5,
  "audio_trim": [ { "index": 0, "start": 5, "end": 17 } ],
  "presets": [ {"id": "tiktok_9x16"}, {"id": "custom", "custom_width": 500, "custom_height": 500} ],
  "text":     { "enabled": true, "content": "Radio: 100% don't stop!", "size_px": 48,
                "color": "#FFE082", "border_w": 4, "position": "top", "start_sec": 1, "end_sec": 6,
                "font": {"kind": "system", "family": "Noto Sans"} },
  "subtitle": { "enabled": true, "auto": true, "font_size": 30, "color": "#FFFF00" },
  "watermark":{ "enabled": true, "kind": "text", "channel_name": "@Kenh.Radio.99",
                "size_px": 36, "opacity_pct": 70, "margin_px": 24,
                "position": "bottom_right", "moving": false, "logo_scale_pct": 18 }
}
```

`fit_mode`: `cover|pad|blur` · `position` chữ: `top|middle|bottom` · watermark: `top_left|top_right|bottom_left|bottom_right|center` · `font.kind`: `default|system|upload`.

`loop_crossfade_sec`: `0` tắt, `0.1–2` giây (mặc định 0.5), chỉ có hiệu lực khi chuỗi video phải lặp; không đủ `D ≥ 2f + 0.5` thì server tự giảm `f` và ghi vào `notes` của job (UI hiện toast). `audio_trim`: `index` theo thứ tự file audio trong request, `start`/`end` giây; sai → `400` với lý do (ngoài file, `start ≥ end`, dưới 1 giây, index không tồn tại, khai báo 2 lần).

## 🧪 Kiểm thử

```bash
cargo test --release   # 355 unit test (0 warning)
cargo clippy --all-targets -- -D warnings   # CI: mọi cảnh báo = lỗi
```

Phạm vi: filter args từng preset × fit mode, offset xfade cộng dồn, escape hex↔ASS, drawtext/subtitles/watermark 5 vị trí + safe-zone + moving `mod(t/N,4)`, logo graph, zip CRC32, preset override, rotation 90/180/270, JSON brace-matching, cắt theo `max_duration_sec` (kể cả tính lại fade-out), **đơn vị lặp crossfade** (offset đúng với D và f khác nhau, f làm tròn theo khung, chuỗi quá ngắn → tắt/giảm), **trim audio** (chuỗi `atrim`/`asetpts`/fade đúng, độ dài sau trim, nhiều file trim khác nhau, 400 rõ ràng).

Bộ E2E encode thật (`scripts/`): input xoay metadata, VFR, 4K, MKV/WebM/MOV, file giả đuôi, SRT lệch, logo JPG, 7 preset song song, ASR autosub burn-in (verify pixel), 39 test UI trên browser thật (bố cục 1 cột, kho tự nạp, responsive 375px), stream Range + MD5, huỷ job.

C5: `scripts/e2e_c5_relocate.py` (45 — đóng gói bằng `scripts/package_release.sh`, giải nén sang thư mục khác, chạy từ CWD khác: `GET /` khớp md5 `static/index.html`, thư mục dữ liệu + `presets_config.json` cạnh exe, `--check`/`--version`, thiếu ffmpeg → thoát 1 + hướng dẫn Linux + `error.log`, zip giữ bit +x).

B4: `scripts/e2e_b4_loop_trim.py` (64 — E2E backend: clip 4s lặp cho audio 15s, đo sai khác điểm ảnh giữa 2 khung tại điểm nối, crossfade phải thấp rõ so với cắt cứng; trim 5→17s của audio 25s ra 12.04s; 2 file trim khác nhau; chia phần sau trim; 6 case 400) và `scripts/e2e_b4_ui.py` (63 — Playwright: kéo tay chuột/cảm ứng → tổng cập nhật, bàn phím, ô `mm:ss.s`, xuất thật audio 25s trim còn 12s → file ra 12.0s, cắt im lặng, file 220MB, 375px).

## 🔧 Nâng cấp bản 0.3 (24/11) — Thư viện mẫu chữ

- **🎨 12 mẫu chữ chuyên nghiệp — bấm là áp dụng**: Cổ điển · Tin nóng · Neon · Karaoke · Podcast · Chat radio · Thể thao · Retro 3D · Trích dẫn · Tối giản · Cảnh báo · Đêm muộn. Gallery trực quan ngay đầu tab Chữ overlay, xem trước cập nhật tức thì.
- **Nền chữ (box)**: màu tuỳ chọn + độ đục 10–100% + đệm 4–48px — chính là kiểu banner tin nóng.
- **Bóng đổ**: độ lệch 1–12px, màu tuỳ chọn.
- **Độ rộng ký tự (letter-spacing)**: giãn chữ kiểu TIN NÓNG / ticker, 0–16px.
- **VIẾT HOA** toàn bộ nội dung 1 checkbox.
- **Lớp accent 2 màu (3D/neon)**: lớp chữ màu thứ 2 lệch dưới lớp chính — hiệu ứng Neon cyan, Retro hồng.
- **Xem trước CSS đồng bộ 100%**: viền, nền, bóng, spacing, HOA, accent đều hiện đúng trong khung preview trước khi render.
- Responsive: gallery tự 2 cột trên mobile 375px, không tràn ngang.
- Kiểm chứng: **101 unit test** (7 test mới cho style) + E2E render thật verify pixel (accent cyan + box đỏ đều hiện trong frame output).

## 🔧 Nâng cấp bản 0.2 (24/11)

- **Cắt đúng giới hạn thời lượng nền tảng**: `max_duration_sec` của preset (TikTok 3:00, Instagram 1:30, X 2:20, Kênh riêng 1:00) giờ được áp dụng ở pass cuối — bản xuất dài đúng chuẩn, fade-out tính lại để kết thúc tại điểm cắt. Trước đây video xuất dài bằng audio, dễ bị nền tảng từ chối.
- **UI cảnh báo trước khi render**: chọn preset có giới hạn mà audio dài hơn → hiện ngay "bản xuất sẽ được cắt còn 3:00 (đúng chuẩn nền tảng)".
- **API nhận cả 2 dạng options**: dạng flat (`volume`, `fade_out`, `fast_mode` ở gốc — UI hiện tại) và dạng lồng (`"audio": {...}` — tiện client ngoài). Trước đây dạng lồng bị bỏ qua im lặng.
- **Validate âm lượng & fade sớm**: `volume` ngoài 0–200% hay `fade_out` ngoài 0–5s trả HTTP 400 ngay, không còn mặc định ngầm.
- **Whitelist hiệu ứng chuyển cảnh**: 18 transition xfade an toàn mọi bản ffmpeg 5/6/7; tên lạ bị chặn 400 kèm danh sách gợi ý thay vì để ffmpeg lỗi mơ hồ giữa chừng.

## 🔄 Phát hành bản mới (GitHub Actions)

**CI** (`.github/workflows/ci.yml`) chạy với mọi push lên `main` và mọi pull request: `cargo clippy --all-targets -- -D warnings` (mọi cảnh báo rustc/clippy đều FAIL), `cargo build --release --locked`, `cargo test --release --locked`, rồi chạy thử `--version` và `--check` trên binary vừa build — trên Ubuntu, Windows, macOS. Ngoài ra có 2 job **E2E backend thật** (media test tự sinh bằng ffmpeg, không phụ thuộc máy phát triển): ubuntu chạy `scripts/e2e_c3.py` + `scripts/e2e_c4.py` + `scripts/e2e_c5_relocate.py`, macOS chạy `scripts/e2e_c5_relocate.py` — mỗi job giới hạn 15 phút, có cache cargo.

**Phát hành** (`.github/workflows/release.yml`) — quy trình:

1. Tăng `version` trong `Cargo.toml` (Cargo.lock cập nhật khi build), viết `RELEASE-<version>.md`, cập nhật badge + mục Lịch sử phiên bản trong README.
2. Commit rồi đẩy tag trùng version: `git tag v0.6.0 && git push origin v0.6.0`. Tag không khớp `Cargo.toml` → workflow FAIL ngay bước đầu (không phát hành nhầm).
3. Workflow build `--release --locked` cho `linux-x64` (ubuntu-24.04), `windows-x64` (windows-2025), `macos-arm64` (macos-15), `macos-x64` (macos-15-intel); mỗi binary qua `--version` + `--check`. `scripts/package_release.sh` đóng gói zip/tar.gz (file chạy + `presets_config.json` + `README.md` + `LICENSE` + `RELEASE-<version>.md`); gói Linux được giải nén sang thư mục khác và chạy thử (`--check`, `GET /` so khớp `static/index.html`).
4. GitHub Release `v<version>` tạo với 4 gói + `SHA256SUMS.txt`; nội dung = `RELEASE-<version>.md` + danh sách commit tự sinh.
5. **Kiểm chứng chéo** (job `verify`): tải đúng 4 gói từ Release vừa tạo (không phải artifact nội bộ), đối chiếu SHA256 từng gói, kiểm mỗi gói đủ 5 file (`scripts/verify_release_assets.py`), rồi giải nén và chạy `--check` trên runner đúng nền tảng của từng gói — 4 nền tảng độc lập, fail sớm nếu gói hỏng.

Chỉ thử build mà không phát hành: **Run workflow** (workflow_dispatch) — các gói nằm trong Artifacts `release-packages`. Toolchain pin ở `RUST_VERSION` trong cả hai workflow (hiện `1.100.1`) để kết quả "0 warning" ổn định giữa các lần chạy; nâng tại đó khi muốn kiểm với toolchain mới. Kiểm cú pháp workflow bằng `actionlint` (kèm shellcheck). Đóng gói thử ở máy Linux: `scripts/package_release.sh target/release/radio-video-merger 0.6.0 linux-x64 tar.gz dist`.

## 🤝 Đóng góp

Mọi pull request đều qua CI trên 3 hệ điều hành (Ubuntu, Windows, macOS) — chuẩn để merge:

1. **0 cảnh báo**: `cargo clippy --all-targets -- -D warnings` phải sạch (CI FAIL khi có bất kỳ cảnh báo nào).
2. **Test pass**: `cargo test --release --locked` — đủ mọi test, không bỏ test.
3. **E2E trước khi PR** khi đụng pipeline render / API / đóng gói: build `cargo build --release` rồi chạy tối thiểu `python3 scripts/e2e_c3.py`, `scripts/e2e_c4.py`, `scripts/e2e_c5_relocate.py` (CI cũng chạy đúng bộ này trên ubuntu; macOS chạy thêm `e2e_c5_relocate.py`). Xem hướng dẫn từng script trong [`scripts/README.md`](scripts/README.md).
4. **Không commit** media test (`e2e_media/`, `e2e_run/`), dữ liệu runtime (`library/`, `workspace/`, `settings.json`), file build (`target/`, `dist/`) hay **bất kỳ token/mật khẩu nào** — dùng biến môi trường.
5. Phát hành chỉ bằng tag `v<phiên bản>` sau khi CI xanh; không force-push `main` (giữ lịch sử tuyến tính).
6. **Quyền file**: mọi file nguồn (`.rs`, `.html`, `.md`, `.toml`, `.json`, `.yml`, `.png`…) để mode `100644`; chỉ script `.sh` là `100755`. Trên Windows/WSL, git hay báo đổi quyền oan (mọi file thành 100755) — đặt `git config core.fileMode false` để git bỏ qua thay đổi quyền; cần sửa quyền trong index thì dùng `git update-index --chmod=-x <file>` (hoặc `--chmod=+x` cho script `.sh`). Kiểm bằng `git ls-files -s | awk '$1=="100755"'` (chỉ còn script `.sh`).

## 🔒 Bảo mật

Báo lỗi bảo mật: mở **GitHub Security Advisories** (tab Security → Report a vulnerability) thay vì issue công khai. App chạy local và xử lý media trên chính máy người dùng; ngoại lệ duy nhất gửi dữ liệu ra ngoài là tính năng phụ đề tự động (xem [Phụ đề tự động chạy thế nào](#-phụ-đề-tự-động-chạy-thế-nào)) — tắt nó nếu không muốn dùng. Không dán token/mật khẩu vào issue, code hay lịch sử commit; token GitHub chỉ cần quyền tối thiểu (Contents/Workflows: Read and write) và nên revoke ngay khi hết việc.

## ⚙️ Cấu hình preset

`presets_config.json` (cạnh file chạy) — đè preset builtin hoặc thêm mới không cần build:

```json
{
  "presets": {
    "tiktok_9x16": { "max_duration_sec": 180 },
    "kenh_rieng_1x1": {
      "name": "Kênh riêng", "ratio": "1:1",
      "width": 720, "height": 720, "max_duration_sec": 60
    }
  }
}
```

## ⚠️ Hạn chế đã biết

- Preset "Giữ nguyên gốc" yêu cầu các clip cùng độ phân giải (backend báo lỗi rõ nếu lệch).
- `fast_mode` chỉ áp dụng pass cuối; chuẩn hoá/ghép vẫn transcode. Có lớp overlay thì tự tắt hoàn toàn.
- Safe-zone là ước lượng theo UI từng nền tảng tại thời điểm viết — chỉnh trong `presets_config.json`.
- Font upload cho **phụ đề** chưa áp dụng được (subtitles dùng `FontName` qua fontconfig).
- Watermark moving xoay 4 góc theo chu kỳ cố định.
- Chia phần (B2): bản xem trước trong UI vẽ chia **đều**; server có thể dời điểm cắt sang đoạn im lặng gần nhất (±15%) trừ các điểm đã **kéo tay** (dùng nguyên). Đoạn audio dưới 5s không tách thành phần riêng mà gộp vào phần trước.
- Crossfade điểm nối (B4): chỉ áp dụng tại **điểm lặp** (cuối → đầu chuỗi) khi video ngắn hơn audio; với chuỗi nhiều clip đã có xfade giữa các clip, mỗi điểm nối lặp mất `f` giây nội dung (đơn vị lặp dài `D − f`). Chuỗi dưới 1s: tắt crossfade, lặp cắt cứng (báo trên UI). Trim audio dùng ffmpeg `atrim` chính xác tới sample; file > 200MB không vẽ dạng sóng (nhập số).

## 📄 License

MIT — xem [LICENSE](LICENSE).

## 🙏 Cảm ơn

- [FFmpeg](https://ffmpeg.org/) — trái tim của mọi thứ.
- [Axum](https://github.com/tokio-rs/axum) / [Tokio](https://tokio.rs/) — async runtime.
- [z-ai-web-dev-sdk](https://www.npmjs.com/package/z-ai-web-dev-sdk) — ASR phụ đề tự động.

![Giao diện mobile](docs/screenshot-mobile.png)

## Lịch sử phiên bản

- **Bản 0.6.0 (02/12)** — Bản đầu tiên có **binary chạy sẵn** (Windows x64, macOS arm64/x64, Linux x64) qua GitHub Actions Release · `--check` / `--version` · kiểm ffmpeg lúc khởi động in hướng dẫn cài theo hệ điều hành + `error.log` · gói C2 (template kênh, BGM/ducking/loudnorm, mẫu tên), C3 (xem thử 10 giây, encoder GPU), C4 (chế độ ghép + hàng đợi) vào bản chính thức · 351 unit test, 0 warning, clippy `-D warnings` trong CI. Chi tiết: [`RELEASE-0.6.0.md`](RELEASE-0.6.0.md).
- **Bản 0.5.0** — A1 Tách âm thanh MP3 · A2 Tên sản phẩm · A3 Giới hạn lưu trữ kho video. Chi tiết: [`RELEASE-0.5.0.md`](RELEASE-0.5.0.md).
- **Bản 0.5.0 + B4 (01/12)** — **Loop mượt**: crossfade tại điểm nối khi lặp (`loop_crossfade_sec`, đơn vị lặp `xfade(C[f:D], C[0:f])`, tự giảm/tắt khi chuỗi ngắn) · **Trim audio**: 2 tay kéo trên dạng sóng + ô `mm:ss.s`, nghe thử, cắt im lặng đầu/cuối (`POST /api/audio-silence`), `atrim` trước khi nối, mọi độ dài tính sau trim · 263 unit test, E2E `scripts/e2e_b4_loop_trim.py` (64) + Playwright `scripts/e2e_b4_ui.py` (63).
- **Bản 0.5.0 + B3 (28/11)** — Giao diện v2 (CSS/JS làm mới) · rà lại `src/`: gộp 3 chỗ tính độ dài output và 2 runner `silencedetect` trùng nhau thành một, `cargo clippy` sạch lỗi · kiểm giao diện tự động `scripts/e2e_b2_ui.sh` (105) + `scripts/e2e_ui_v2.sh` (25).
- **Bản 0.5.0 + B1/B2 (28/11)** — B1 hoàn thiện (xem trước WYSIWYG, tiến độ không lùi, ghi nhớ cấu hình `rvm-settings`, `RVM_DATA_DIR`, xuất stereo) · **B2 Tự chia phần** khi audio vượt `max_duration_sec` (thuật toán ở `src/split.rs`, E2E `scripts/e2e_b2_split.py`, kiểm UI `scripts/e2e_b2_ui.sh`).
- **Bản 0.4** — rà soát mã nguồn + visualizer sóng âm, thanh tiến độ, chất lượng encode. Chi tiết: [`RELEASE-0.4.md`](RELEASE-0.4.md).

## C2 — Template kênh · Nhạc nền + ducking · Chuẩn hoá âm lượng · Mẫu đặt tên

- **Template kênh**: lưu toàn bộ tuỳ chọn không phải file + logo/font upload tại `templates/<slug>/template.json`
  (`{version:1, name, options, font_name?, created_at, updated_at}`). API: `GET /api/templates`,
  `GET|PUT|DELETE /api/templates/{slug}` (PUT multipart: `template` = JSON, `logo`, `font`),
  `GET /api/templates/{slug}/logo|font`. UI: dropdown Template kênh + Lưu mới / Cập nhật / Xoá / Xuất JSON / Nhập JSON.
  Slug chỉ `[a-z0-9-]` (chống path traversal); file hỏng/version lạ bị bỏ qua kèm `warnings`.
- **Nhạc nền**: field `bgm` (1 file) — lặp nếu ngắn, cắt nếu dài, fade-in 1s / fade-out 2s; `mix.bgm_volume` (15%).
  **Ducking** (`mix.ducking`, sidechaincompress) với threshold/ratio/attack/release chỉnh ở "Nâng cao". Trộn `amix normalize=0`, stereo.
- **Chuẩn hoá âm lượng**: `mix.loudnorm` (I = `mix.loudnorm_i`, mặc định −14, TP −1.5, LRA 11), `mix.loudnorm_precise` = 2 lượt.
  Chuỗi: ghép + trim → trộn nhạc nền → loudnorm → fade-out; áp dụng cả preset MP3.
- **Mẫu đặt tên**: `output_pattern` với `{ten}` `{preset}` `{ngay}` `{phan}` (trống/`{ten}` = như cũ).
  `POST /api/output-names` nhận `pattern`, `parts`; `GET /api/name-tokens`.
- Test: `cargo test --release`, `python3 scripts/e2e_c2.py` (backend), `python3 scripts/e2e_c2_ui.py` (Playwright).

## C3 — Bản xem thử 10 giây + Encoder phần cứng

**Xem thử 10 giây.** Nút "👁 Xem thử 10 giây" (thẻ Xuất video) + ô "bắt đầu từ giây" + preset (mặc định preset
đang chọn đầu tiên). `POST /api/preview` (cùng multipart như `/api/jobs`, thêm `start_sec` và `preset`) →
`{job_id, preset, start_sec, seconds}`; theo dõi / huỷ bằng API job hiện có. Render đúng chuỗi filter của bản
xuất (khung, chữ, phụ đề, watermark, visualizer, thanh tiến độ, nhạc nền + ducking, loop mượt) ở khung cạnh dài
540 (vd TikTok 1080×1920 → 304×540), libx264 `ultrafast`, chất lượng "nhanh". Không vào kho video, không tính giới
hạn kho; file tạm tự xoá sau 10 phút hoặc khi đóng hộp xem (`DELETE /api/jobs/{id}`). Hộp xem có nhãn
"Bản xem thử". Phụ đề tự động chỉ nhận dạng trên đúng 10 giây của cửa sổ rồi dời mốc thời gian.

**Encoder.** Lúc khởi động: `ffmpeg -encoders` → thử encode 1 khung thật với từng encoder
(`-f lavfi -i color=s=256x256 -frames:v 1 -c:v <enc> -f null -`) → cache. `GET /api/encoders` →
`{available: [{id, label, gpu}], auto}`. UI: select "Bộ mã hoá video" = Tự động (ưu tiên GPU) / CPU (libx264) /
từng GPU phát hiện; encoder đang dùng hiện trong log job ("Encoder video: …"). `options.encoder` nhận
`auto | cpu | h264_nvenc | h264_qsv | h264_videotoolbox | h264_amf`. GPU lỗi giữa chừng → tự thử lại bằng
libx264 và ghi cảnh báo vào `notes` của job, không báo lỗi.

| Mức | libx264 | h264_nvenc | h264_qsv | h264_videotoolbox | h264_amf |
|---|---|---|---|---|---|
| fast | `-preset veryfast -crf 26` | `-preset p1 -rc vbr -cq 28 -b:v 0` | `-preset veryfast -global_quality 30` | `-q:v 50` | `-quality speed -rc cqp -qp_i 28 -qp_p 28` |
| balanced | `-preset veryfast -crf 23` | `-preset p4 -rc vbr -cq 23 -b:v 0` | `-preset medium -global_quality 25` | `-q:v 65` | `-quality balanced -rc cqp -qp_i 23 -qp_p 23` |
| high | `-preset slow -crf 18` | `-preset p7 -rc vbr -cq 18 -b:v 0` | `-preset slower -global_quality 20` | `-q:v 80` | `-quality quality -rc cqp -qp_i 18 -qp_p 18` |

Test: `cargo test --release` (ánh xạ chất lượng, chọn encoder tự động, fallback, chuỗi lệnh bản xem thử) và
`python3 scripts/e2e_c3.py` (server riêng cổng 3213; máy không GPU chỉ dò ra libx264; GPU giả qua
`RVM_FAKE_GPU_ENCODERS=h264_nvenc` — chỉ dùng để test).

## C4 — Chế độ ghép + Hàng đợi

**Chế độ ghép** ("Cách xử lý nhiều file", `options.merge_mode`):
- `sequential` (mặc định, hành vi cũ): nhiều audio nối tiếp thành 1 video.
- `audio_per_video` (1 audio × N video): mỗi video ghép với cùng audio → N bộ output.
- `video_per_audio` (N audio × 1/N video): mỗi audio ra 1 video riêng; video ghép cặp theo thứ tự
  (audio i × video i), thiếu video thì video lặp vòng, dư video thì bỏ qua (kèm ghi chú trong job).
- Mỗi biến thể = 1 job trong hàng đợi (input nhân bản bằng hard-link, không tốn thêm đĩa); đặt tên
  theo thẻ mới `{stt}` (thứ tự 1, 2, … tự gắn khi xuất nhiều bộ) hoặc **bảng đặt tên** CSV/TSV
  `options.merge_names` — mỗi dòng `tên file nguồn<TAB hoặc ,>tên sản phẩm`; khớp cả khi bảng thiếu
  đuôi file; không khớp → dùng tên file nguồn đã làm sạch; bảng sai dòng / trùng tên → HTTP 400.
  Có bảng thì mỗi bộ dùng đúng **tên riêng** của nó — server không tự thêm `_{stt}`; hai tên sau khi
  làm sạch mà ra cùng một tên file thì tên đi sau nhận ` (2)`, ` (3)`… (cùng quy tắc chống trùng với kho).
- Bấm "Xuất video" khi chọn chế độ ghép: hộp thoại cảnh báo tổng số file sẽ tạo, dung lượng ước
  tính và có vượt giới hạn kho hay không; quá giới hạn hẳn → server trả 400 ngay.

**Hàng đợi**: chạy theo `RVM_MAX_JOBS` (mặc định 1, tối đa 4, vượt 4 bị kẹp về 4). Job mới khi bận
có trạng thái `queued` kèm vị trí (`queue_pos`, sắp FIFO theo thứ tự tạo). API mới:
`GET /api/queue` (danh sách mọi job + `max_jobs`), `POST /api/queue/cancel-all`,
`POST /api/jobs/{id}/retry` (job lỗi chạy lại đúng input đã upload — input được giữ lại trong
thư mục job). Dung lượng đĩa (input × 3) và giới hạn số file kho được kiểm tra trước khi vào hàng
đợi. UI có thẻ "Hàng đợi": huỷ từng job, huỷ tất cả, thử lại job lỗi, xoá job; bản xem thử cũng
xếp hàng đợi (không render đè lên job đang chạy).

Test: `cargo test --release` (ghép cặp, đặt tên, bảng sai dòng, trùng tên, hàng đợi, retry) và
`python3 scripts/e2e_c4.py` (server riêng cổng 3214).

## C5 — Phát hành bản chạy sẵn (không cần Rust)

- **GitHub Actions**: `ci.yml` (mọi PR / push main: clippy `-D warnings`, build + test `--locked` trên Ubuntu/Windows/macOS, smoke-test `--version`/`--check`) và `release.yml` (tag `v*`: build 4 nền tảng, đóng gói zip/tar.gz bằng `scripts/package_release.sh`, tạo Release + `SHA256SUMS.txt`; `workflow_dispatch` để chạy thử). Sửa lỗi `ci.yml` cũ: `branches: ain]` (branch filter hỏng) và thêm trigger push main.
- **Frontend nhúng**: `GET /` trả `include_str!("../static/index.html")` — E2E chép exe sang `/tmp/…/xa/mot/hai/` và chạy từ CWD khác: `GET /` khớp md5 `static/index.html`, thư mục exe không có `static/`.
- **Chạy từ thư mục khác**: `presets_config.json` tìm ở CWD rồi cạnh exe (`presets::find_config_file`); `bin/` ffmpeg tìm ở CWD rồi cạnh exe (`ffmpeg::bin_search_dirs`); thư mục dữ liệu mặc định cạnh exe (M8). Bước tự tải ffmpeg của sidecar đặt binary cạnh file exe (không phụ thuộc CWD).
- **Kiểm ffmpeg lúc khởi động** (`ffmpeg::ensure_bins`): thiếu → hướng dẫn cài đúng theo hệ điều hành (`ffmpeg_install_hint`: Windows winget/choco/gyan.dev, macOS brew, Linux apt/dnf/pacman) + lý do bước tự tải thất bại + gợi ý `RVM_FFMPEG_PATH`; ghi `error.log` cạnh file chạy (người nhấp đúp Windows không kịp đọc stderr); thoát 1.
- **`--check`**: phiên bản app, OS/arch, đường dẫn file chạy, ffmpeg/ffprobe (đường dẫn đầy đủ + dòng đầu `-version`), encoder dùng được + encoder "Tự động", số preset + file cấu hình, thư mục dữ liệu, giới hạn kho, `RVM_MAX_JOBS`, cổng/host — thoát 0, không tạo thư mục, không bind, không mở trình duyệt; log ở mức warn để stdout chỉ có kết quả. `--version` / `-V`.
- **Version** 0.6.0 (`Cargo.toml` + Cargo.lock), `RELEASE-0.6.0.md`, README: tải bản chạy sẵn, cài ffmpeg theo hệ điều hành, bảng biến môi trường, khắc phục sự cố, quy trình phát hành.

Test: `cargo test --release` (351 pass, 0 warning; 13 unit test C5: hướng dẫn theo OS, thông báo thiếu ffmpeg, thư mục `bin/`, `which_in_path`, tìm file cấu hình, cờ CLI, `VideoEncoder::display`) · `cargo clippy --all-targets -- -D warnings` sạch · `actionlint` + shellcheck trên 2 workflow · `python3 scripts/e2e_c5_relocate.py` (45/45) · hồi quy C3 (24/24) và C4 (33/33).
