# 🎧 Radio Video Studio

**Ghép audio radio vào video và xuất đồng loạt cho mọi nền tảng — TikTok, Reels, YouTube Shorts, Facebook, Instagram, Threads, X — chỉ bằng 1 cú bấm.**

[![CI](https://github.com/vinhtoday/audio-video-studio/actions/workflows/ci.yml/badge.svg)](https://github.com/vinhtoday/audio-video-studio/actions/workflows/ci.yml)
[![Release](https://img.shields.io/badge/release-0.9.3-6366f1)](https://github.com/vinhtoday/audio-video-studio/releases)
[![Downloads](https://img.shields.io/badge/tải-Windows%20%7C%20macOS%20%7C%20Linux-0ea5e9)](https://github.com/vinhtoday/audio-video-studio/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-334155)](LICENSE)

Web app chạy local (Rust + Axum + FFmpeg): **tải bản chạy sẵn** về (Windows / macOS / Linux — không cần cài Rust), mở trình duyệt, dùng. Toàn bộ xử lý video/audio chạy trên máy bạn. Tính năng **phụ đề tự động (ASR)** mặc định chạy **local bằng whisper.cpp** — audio không rời máy (xem [Phụ đề tự động chạy thế nào](#-phụ-đề-tự-động-chạy-thế-nào)); chỉ khi bạn chủ động chọn engine **online** thì audio mới được gửi tới dịch vụ nhận dạng z.ai.

![Giao diện tối](docs/screenshot-dark.png)

## ✨ Tính năng

| Nhóm | Chi tiết |
| --- | --- |
| 🎬 **Ghép video + audio** | Nhiều clip, kéo–thả sắp thứ tự. Nhiều file audio nối tiếp. Chuỗi video **tự lặp** cho hết bài nhạc, cắt đúng thời lượng audio, bỏ tiếng gốc. |
| 📱 **12 preset builtin** (+ preset thêm từ `presets_config.json`) | TikTok 9:16, Facebook Feed 4:5, Facebook/YouTube 16:9, Instagram 1:1, Threads 4:5, X 16:9, **Instagram Reels / YouTube Shorts / Facebook Reels 9:16 (mới)**, giữ nguyên gốc, tuỳ chỉnh W×H, **tách âm thanh MP3**. Chọn nhiều → **render song song**. Mỗi preset có **tier giới hạn theo tài khoản** (TikTok 3–60 phút, X miễn phí/Premium…) và **mức khuyến nghị** (Reels 3 phút) — chọn ở bảng "Giới hạn nền tảng", lưu trong `settings.json`. |
| 🎵 **Tách âm thanh (MP3)** | Preset cuối trong danh sách: xuất **MP3 320 kbps / 44,1 kHz stereo** từ audio đã ghép (áp dụng âm lượng + fade-out), không kèm video. Chỉ chọn mỗi preset này thì **không cần upload video**. Kết hợp với preset video → zip chứa cả `.mp3` + `.mp4`; tên file `<tên>_audio_only.mp3` theo quy tắc "Tên sản phẩm". |
| 🔀 **Chuyển cảnh** | xfade giữa các clip: fade / smoothleft / circleopen / dissolve, thời lượng 0–1s. |
| 🎞️ **3 chế độ khớp khung** | Che lấp (crop) · viền đen (pad) · nền mờ (blur). |
| ✍️ **Chữ overlay** | Tiêu đề chương trình: font hệ thống hoặc upload `.ttf`/`.otf`, cỡ/màu/viền, vị trí trên/giữa/dưới, hẹn giờ hiện từ–đến. Escape an toàn `:` `'` `\` `%` + UTF-8 tiếng Việt. |
| 🖼 **Tệp đi kèm đăng bài** | Mỗi output sinh sẵn **ảnh bìa `.jpg`** (tự chọn khung nét nhất hoặc theo giây, vẽ được chữ tiêu đề), **caption `.txt`** (biến `{ten}`/`{kenh}`/…, hashtag tự `#` bỏ trùng, cắt theo giới hạn từng nền tảng lấy từ `captions_config.json` sửa được) và **ghi công nguồn audio** (chỉ nguồn thực dùng sau trim/chia phần, cảnh báo giấy phép CC-BY/NC không chặn). |
| 💬 **Phụ đề burn-in** | **Tự động nhận diện giọng nói (ASR — mặc định chạy local bằng whisper.cpp, không gửi audio ra ngoài)** sinh phụ đề — hoặc dùng tệp `.srt` sẵn. Karaoke theo từ (ASS `\kf`) khi có mốc từ. Màu hex tự đổi sang ASS `&H00BBGGRR&`. |
| 💧 **Watermark** | Tên kênh (text) hoặc logo PNG/JPG/WEBP; 5 vị trí, độ đục, lề; chế độ **di chuyển 4 góc chống crop**; tự né **safe-zone** từng nền tảng. |
| 🎚️ **Audio** | Âm lượng 0–200%, fade-out cuối bài, chế độ nhanh (giữ codec). Bật lớp overlay thì fast-mode tự tắt (filter buộc re-encode) — UI cảnh báo ngay. |
| 👀 **Xem trước trực tiếp** | Khung đúng tỉ lệ preset + safe-zone + chữ + watermark render bằng CSS ngay trong app, chưa cần ffmpeg. |
| 📼 **Kho video** | Section cuối trang, tự nạp sau mỗi lần xuất: xem trực tiếp (stream hỗ trợ Range/seek), tải xuống, xoá. |
| 🗄️ **Giới hạn lưu trữ** (A3) | Kho video mặc định **5 GB / 200 file** (sửa trong UI hoặc `settings.json`; env `RVM_LIBRARY_MAX_GB`, `RVM_LIBRARY_MAX_FILES` ghi đè). Vượt ngưỡng → tự xoá file **cũ nhất** (sau mỗi job + lúc khởi động), không bao giờ đụng file job đang chạy; file đơn lớn hơn giới hạn được giữ lại + cảnh báo. Thanh dung lượng cảnh báo màu khi ≥ 80%; nút **Dọn ngay** xoá về 70% có xác nhận. Trước khi render, kiểm tra đĩa còn `tổng input × 3` — thiếu chỗ thì từ chối job với số GB còn/cần (statvfs / Windows API). |
| 🏷️ **Tên sản phẩm** (A2) | Nhập tên ở bước Xuất → file tải về mang đúng tên đó: 1 preset `<tên>.mp4`, nhiều preset `<tên>_<preset>.mp4` + zip `<tên>.zip`. Làm sạch an toàn (NFC, ≤100 ký tự, xoá ký tự cấm, né tên Windows như `CON`); tuỳ chọn **bỏ dấu tiếng Việt** (`Kem chống nắng` → `Kem-chong-nang`). Trùng tên trong kho tự thành ` (2)`, ` (3)` — không bao giờ ghi đè. Header tải về dùng `filename` + `filename*` RFC 6266 nên trình duyệt hiện đúng dấu tiếng Việt. |
| 🧠 **Cơ bản / Nâng cao** | Mặc định mở ở chế độ **Cơ bản**: chỉ còn ~11 ô (nguồn, 4 nền tảng hay dùng, hiệu ứng âm thanh, tên sản phẩm, xuất) — mọi quyết định kỹ thuật app tự chọn theo quy tắc (khung theo tỷ lệ nguồn, chia phần khi vượt giới hạn nền tảng, chuẩn hoá âm lượng −14 LUFS, ducking khi có nhạc nền, fade/crossfade, chất lượng Cân bằng) và liệt kê trong thẻ **Tóm tắt tự động** cạnh nút Xuất: mỗi dòng có nút **Đổi** nhảy thẳng tới ô tương ứng ở Nâng cao, **Tự động** trả về chế độ tự. Bật **Nâng cao** mở lại đủ 106 ô như bản cũ (gom nhóm thu gọn được); ô bị ẩn vẫn gửi giá trị mặc định lên server — **không đổi API**. Cài đặt phiên bản 2 tự nâng cấp từ bản cũ. |
| 🌗 **Giao diện** | Dark/Light theo hệ điều hành, responsive từ 375px, tiếng Việt, **1 luồng tuyến tính 5 bước** (Nguồn → Nền tảng → Xem trước → Tuỳ chọn → Xuất) + kho video ở cuối — chỉ đúng 1 nút Xuất trên toàn trang. |
| ✨ **Giao diện v2** | Làm mới theo phong cách uiverse.io / lucianlabs UX/UI: nền aurora trôi, card thuỷ tinh viền gradient, nút Xuất có viền sáng quay + ripple, nhóm pill có **con trỏ trượt**, **checkbox → công tắc**, thanh kéo phát sáng, vùng thả file viền gradient, chip preset viền gradient, toast thuỷ tinh có thanh thời gian (dừng khi rê chuột), modal nảy vào. JS thêm: theo dõi **3 bước ở hero** (tick khi xong), nghe thử audio ngay trong thẻ (mini player), nút **về đầu trang**, tooltip, phím tắt **Ctrl/⌘ + Enter** để xuất, nút Xuất chuyển **đang chạy → xong** kèm pháo giấy, đếm ký tự tên sản phẩm, card hiện dần khi cuộn. Mọi hiệu ứng tắt khi hệ chọn giảm chuyển động; theme sáng/tối đều được chỉnh riêng. |
| ✂️ **Tự chia phần** (B2) | Audio dài hơn `max_duration_sec` của preset: chọn **Cắt cụt** (hành vi cũ, mặc định) hoặc **Chia phần**. Chia thành **số phần tối thiểu**, dài gần đều nhau, **ưu tiên cắt tại đoạn im lặng** (`silencedetect`, trong ±15% độ dài phần), không phần vượt giới hạn, không phần ngắn hơn 5s. Mỗi phần là **một job con riêng** (tiến độ / huỷ / tải riêng), audio lấy đúng đoạn, video lặp từ đầu, fade-in 0.15s / fade-out 0.3s ở điểm cắt. Tên `<tên>_phan1.mp4`… (nhiều preset: `<tên>_<preset>_phan1.mp4`), zip gom vào thư mục từng preset. Tuỳ chọn gắn nhãn **"Phần i/n"** (vị trí, cỡ, màu; mặc định tắt). UI cảnh báo "Audio 8:20 > 3:00 → sẽ chia thành 3 phần", xem trước các điểm cắt trên thanh thời gian, **kéo tay từng điểm** hoặc dùng phím mũi tên (Shift = 5s); chế độ chia và tuỳ chọn nhãn được ghi nhớ. |
| ⏱️ **Audio vài giây tới vài giờ** (K3) | **4 chiến lược chia**: theo giới hạn từng nền tảng (mặc định) · theo mức khuyến nghị · mục tiêu N phút (1–600) · **không chia** (xác nhận nền tảng bị vượt). **Hộp ước tính trước khi xuất**: số phần + dung lượng + thời gian theo tốc độ đã đo + đĩa trống; chưa có số đo (job đầu) thì nút **Đo nhanh 3s** render mẫu đúng thông số phổ biến để có ước tính ngay (`POST /api/render-stats/probe`). Cảnh báo > 20 phần / > 2 giờ; **từ chối** khi đĩa trống < 3× ước tính (file render + bản kho + zip cùng lúc). Job chia phần ghi `parts.json` — sau huỷ/lỗi bấm **"Tiếp tục các phần chưa xong"** chỉ render phần dở (phần xong kiểm bằng ffprobe rồi bỏ qua; input đổi → 400). Zip tải nhiều file **nén stream từ đĩa** + ZIP64, không dựng trong RAM; ≥ 10 phần tên đệm số 0 (`_phan01`…). Phần render **song song** (`RVM_PART_PARALLEL`); dò im lặng **cache theo hash nội dung** nên audio dài chỉ dò một lần. |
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

> 📦 **Cài đặt / triển khai:** hướng dẫn từng bước cho Windows, macOS, Linux, build từ source, cấu hình, kiểm tra và khắc phục sự cố nằm ở [SETUP.md](SETUP.md). README này là tài liệu tổng hợp: tính năng, kiến trúc, API, kiểm thử, lịch sử phiên bản.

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

Mỗi gói gồm 1 thư mục cùng tên chứa: file thực thi, `presets_config.json` (mẫu — xoá cũng được), `README.md`, `LICENSE`. Frontend **nhúng sẵn trong binary**: chép riêng file thực thi sang thư mục khác vẫn đủ chức năng (kiểm bằng E2E `scripts/e2e_c5_relocate.py`). Mỗi release kèm `SHA256SUMS.txt` để đối chiếu file tải.

**Lần chạy đầu** app cần **FFmpeg + FFprobe** (mục dưới). Máy chưa có và đang có mạng → app tự tải bản ffmpeg chính thức về đặt cạnh file chạy (≈ 50–100 MB, từ gyan.dev / GitHub), không cần cài gì thêm. Không tải được (mạng chặn, thư mục chỉ đọc) → app in hướng dẫn cài đúng theo hệ điều hành, ghi thêm vào `error.log` cạnh file chạy rồi thoát.

- **Windows**: SmartScreen chặn "Windows đã bảo vệ máy bạn" → **Thêm thông tin → Vẫn chạy**. Binary chưa ký số (chưa có chứng thư ký mã); mã nguồn và workflow build đều công khai để tự build nếu muốn.
- **macOS**: Gatekeeper chặn app tải về chưa ký → `xattr -d com.apple.quarantine ./radio-video-merger` (hoặc System Settings → Privacy & Security → **Open anyway**).
- **Linux**: `chmod +x radio-video-merger` nếu công cụ giải nén không giữ quyền; bản Linux build trên Ubuntu 24.04 nên cần glibc ≥ 2.39 — distro cũ hơn hãy build từ source.

#### Cài trên Windows (từng bước)

1. Tải `radio-video-studio-<phiên bản>-windows-x64.zip` từ trang [Releases](https://github.com/vinhtoday/audio-video-studio/releases/latest) và giải nén ra một thư mục, vd `C:\radio-video-studio`.
2. Đối chiếu file (tuỳ chọn): PowerShell chạy `Get-FileHash .\radio-video-studio-<phiên bản>-windows-x64.zip -Algorithm SHA256` — so với dòng tương ứng trong `SHA256SUMS.txt` kèm release.
3. Cửa sổ SmartScreen "Windows đã bảo vệ máy bạn" → bấm **Thêm thông tin → Vẫn chạy** (binary chưa ký số).
4. Chưa có FFmpeg: `winget install --id Gyan.FFmpeg -e` (hoặc `choco install ffmpeg`) rồi **mở lại PowerShell** để PATH cập nhật. Máy có mạng mà không muốn cài: app tự tải ffmpeg về cạnh file chạy ở lần chạy đầu.
5. Kiểm tra đủ thứ: `.\radio-video-merger.exe --check` — in phiên bản, ffmpeg/ffprobe, encoder, preset, thư mục dữ liệu; thiếu ffmpeg sẽ in lệnh cài + cách thêm vào PATH và thoát mã 1.
6. Chạy `.\radio-video-merger.exe` rồi mở http://127.0.0.1:3000 (không muốn tự mở trình duyệt: đặt `RVM_NO_OPEN=1`).

Kiểm tra máy đã sẵn sàng chưa (không tạo thư mục, không mở trình duyệt, thoát ngay):

```bash
./radio-video-merger --check      # phiên bản, ffmpeg/ffprobe, encoder, preset, thư mục dữ liệu, cổng…
./radio-video-merger --version    # chỉ in phiên bản
```

```text
Radio Video Studio 0.9.3 — kiểm tra cài đặt
Hệ điều hành      : linux x86_64
File chạy         : /opt/radio-video-studio/radio-video-merger
ffmpeg           : /usr/bin/ffmpeg — ffmpeg version 7.1.5-0+deb13u1 Copyright (c) 2000-2026 the FFmpeg developers
ffprobe          : /usr/bin/ffprobe — ffprobe version 7.1.5-0+deb13u1 Copyright (c) 2007-2026 the FFmpeg developers
Encoder           : CPU (libx264)
Encoder tự động   : CPU (libx264)
Preset            : 13 (presets_config.json: /opt/radio-video-studio/presets_config.json)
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
| `RVM_PART_PARALLEL` | `max(1, ncpu/4)`, tối đa 4 | Số PHẦN render song song trong 1 job. Mỗi ffmpeg dùng nhiều luồng CPU + RAM tăng theo tiến trình — mặc định thấp để máy ít RAM không bị swap. |
| `RVM_MAX_UPLOAD_GB` | `8` | Trần tổng dung lượng upload (multipart). Vượt → 413 với thông báo rõ. 1–512 GB. |
| `RVM_FFMPEG_PATH` / `RVM_FFPROBE_PATH` | — | Đường dẫn ffmpeg/ffprobe đặt chỗ khác; phải đặt **cả hai** và file phải tồn tại. |
| `RUST_LOG` | `radio_video_merger=info` | Bộ lọc log, vd `debug`, `radio_video_merger=debug`. |
| `RVM_FAKE_GPU_ENCODERS` | — | **Chỉ để test** trên máy không GPU: giả bộ dò thấy encoder (vd `h264_nvenc`). |
| `RVM_PROJECTS_MAX_GB` | `10` | Giới hạn dung lượng kho dự án (`projects/`), 1–1000 GB; ngoài khoảng → dùng mặc định + cảnh báo log. Tối đa 50 dự án. |
| `RVM_API_TOKEN` | trống = tắt | Bật token cho API: mọi `/api/*` (trừ `/api/health`) yêu cầu `Authorization: Bearer <token>`. UI hỏi token một lần khi nhận 401. Xem [docs/API.md](docs/API.md). |
| `RVM_CORS_ORIGINS` | trống = tắt | Origin được phép gọi API chéo origin, cách nhau bằng dấu phẩy (vd `http://localhost:5173`). Không dùng `*`. |
| `RVM_NO_OPEN` | trống = tắt | `1`/`true` → không tự mở trình duyệt lúc khởi động, chỉ in URL lên console — cho script, CI, docker. |

```bash
RVM_PORT=8080 ./radio-video-merger            # đổi cổng (mặc định 3000)
RVM_HOST=0.0.0.0 ./radio-video-merger         # mở cho máy khác trong LAN
                                              # (mặc định 127.0.0.1 — chỉ máy mình)
RVM_MAX_JOBS=2 ./radio-video-merger           # 2 job chạy cùng lúc (hàng đợi)
RVM_PART_PARALLEL=2 ./radio-video-merger       # số phần render song song trong 1 job
RVM_FFMPEG_PATH=/path/ffmpeg \
RVM_FFPROBE_PATH=/path/ffprobe ./radio-video-merger   # ffmpeg đặt chỗ khác
RVM_DATA_DIR=/path/to/data ./radio-video-merger       # đặt chỗ lưu dữ liệu

# Để một ứng dụng khác (vd trình dựng ở localhost:5173) điều khiển engine:
RVM_API_TOKEN='<chuỗi bí mật>' RVM_CORS_ORIGINS='http://localhost:5173' ./radio-video-merger
```

### Thư mục dữ liệu

`settings.json`, `library/` (kho video đã xuất), `workspace/` (job đang chạy), `templates/` (template kênh) và `projects/` (kho dự án đã lưu) nằm trong **thư mục chứa file exe**. Thay đổi bằng `RVM_DATA_DIR` (đường dẫn đang dùng in ra lúc khởi động và trong `--check`).

Tương thích ngược: nếu thư mục hiện hành (nơi bạn gọi lệnh) đã có `library/` hoặc `workspace/` từ bản cũ mà thư mục exe chưa có, app dùng thư mục hiện hành và ghi cảnh báo trong log — kho video cũ không bị mất. Muốn chuyển hẳn sang thư mục exe: đặt `RVM_DATA_DIR`, hoặc di chuyển `library/` + `workspace/` + `settings.json` sang đó rồi xoá bản cũ.

`presets_config.json` được tìm ở thư mục hiện hành trước, rồi thư mục chứa file exe (nên bản phát hành chạy từ thư mục nào cũng đọc được file mẫu đi kèm).

Frontend (index.html + `static/css/` + `static/js/`) nhúng thẳng vào binary qua bảng tài nguyên (`src/assets.rs`, `include_bytes!`, MIME + `Cache-Control` + ETag) — 1 file chạy được, không cần nginx, không cần thư mục `static/` cạnh file chạy.

### Khắc phục sự cố

| Triệu chứng | Nguyên nhân & cách xử lý |
| --- | --- |
| Nhấp đúp rồi cửa sổ đóng ngay, không thấy gì | App thoát vì lỗi khởi động (thường là thiếu ffmpeg). Mở `error.log` cạnh file chạy, hoặc chạy trong terminal `./radio-video-merger --check` để xem hướng dẫn. |
| Báo `THIẾU CÔNG CỤ: ffmpeg` dù đã cài | Terminal cũ chưa có PATH mới → mở terminal mới. Windows: kiểm `Get-Command ffmpeg`; hoặc chỉ đường dẫn bằng `RVM_FFMPEG_PATH` / `RVM_FFPROBE_PATH`. |
| Tự tải ffmpeg lâu / thất bại | Lần đầu tải ≈ 50–100 MB từ gyan.dev / GitHub; mạng chặn hoặc thư mục không ghi được → cài ffmpeg theo hệ điều hành, hoặc chép binary cạnh file chạy. |
| Antivirus / Windows Defender chặn file hoặc cảnh báo | Binary chưa ký số nên một số antivirus cảnh báo heuristics: thêm thư mục chứa `radio-video-merger.exe` vào loại trừ, hoặc khôi phục file từ vùng cách ly. Mã nguồn + workflow build công khai để tự build lại nếu muốn. |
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

## 🎙️ Phụ đề tự động chạy thế nào

Chế độ **"✨ Tự động (nhận diện giọng nói)"** mặc định dùng engine **local**:
app gọi `whisper-cli` của [whisper.cpp](https://github.com/ggerganov/whisper.cpp)
như tiến trình con (cùng cơ chế sidecar với FFmpeg — tìm trong PATH hoặc thư
mục dữ liệu), nhận dạng đúng audio sau trim/ghép (file wav 16 kHz mono tạm),
nhiều file audio thì nhận dạng từng file rồi cộng dồn mốc theo trục thời gian
đầu ra; chia phần thì cắt phụ đề theo từng phần và dời mốc về 0. Nghĩa là:

- **Audio không rời máy bạn.** Engine local không gọi dịch vụ nào; UI gắn nhãn
  **"Chạy trên máy bạn"** cạnh lựa chọn engine.
- Model (`tiny` / `base` / `small` — mặc định cho tiếng Việt — / `medium`) tự
  tải về thư mục dữ liệu `models/` ở lần đầu dùng, có tiến độ, huỷ được, tải
  tiếp tục được và **kiểm SHA-256** theo bảng checksum trong code.
- Chưa cài `whisper-cli`? App KHÔNG tự tải binary không rõ nguồn — job báo lỗi
  kèm hướng dẫn cài theo hệ điều hành (build từ mã nguồn chính thức). Máy
  thiếu `whisper-cli` thì UI tự chọn engine online làm mặc định tạm.
- Ngôn ngữ mặc định `vi`, đổi được hoặc để `auto` (tự phát hiện). Số luồng
  CPU chỉnh bằng `RVM_ASR_THREADS` (mặc định = số lõi).
- Cờ thật của bản `whisper-cli` đã cài được dò bằng `whisper-cli --help` lúc
  khởi động (cache) — không hard-code cờ có thể không có ở bản cũ; thiếu cờ
  JSON thì đọc segment từ stdout, thiếu `-ojf` thì không có mốc từ (karaoke
  tự tắt và báo).

Engine **online** (lựa chọn phụ, gắn nhãn **"Dùng dịch vụ online"**) giữ chiến
lược cũ: tách audio thành đoạn có tiếng rồi gọi CLI `z-ai` — **đoạn audio
được gửi tới dịch vụ nhận dạng của z.ai**, chỉ chạy khi bạn chọn engine này.
Máy chạy app cần `z-ai` CLI + cấu hình hợp lệ; không muốn gửi dữ liệu đi thì
giữ engine local hoặc dùng tệp `.srt` sẵn.

Sau nhận dạng, hậu xử lý dựng cue: ngắt dòng ≤ 42 ký tự/dòng (≤ 2 dòng), cue
1–6 giây không chồng lấn, xoá cue rỗng/lặp ảo giác (> 3 lần lặp liền), sửa
khoảng trắng + dấu câu. Chế độ **karaoke theo từ** xuất ASS `\kf` làm sáng
từng từ theo mốc từ (màu đã đọc/chưa đọc chọn được). API riêng
`POST /api/asr` tạo job nhận dạng (tiến độ/SSE/huỷ như job xuất) trả
`{cues[], srt, ass}`; trong UI có bảng cue sửa được (mốc `mm:ss.s`, tìm &
thay) trước khi xuất — xem `docs/API.md` mục 6.7.

## 🧩 Kiến trúc & pipeline

```
audio   →  [0] (có trim hoặc >1 file) atrim/asetpts + fade-in/out tại điểm trim từng file → nối (concat) → từ đây mọi tính toán độ dài dùng độ dài SAU trim
clips   →  [1] chuẩn hoá từng clip (áp rotation, W×H, fps, yuv420p, -an)
       →  [2] ghép: concat (-c copy)  hoặc  chuỗi xfade (re-encode)          = C (dài D)
       →  [3] dựng OverlaySpec theo FrameCtx preset (subtitles → drawtext → wm text → logo)
       →  [3b] cần lặp (D < audio) → dựng đơn vị lặp U = xfade(C[f:D], C[0:f]) dài D − f   (B4)
       →  [4] -stream_loop -1 (U hoặc C) + audio radio + volume/fade + -t <audio_dur> + burn overlay (SAU khi lặp)
```

| File / thư mục | Trách nhiệm |
| --- | --- |
| `src/main.rs` | Khởi động, bind cổng, graceful shutdown (kill ffmpeg, dọn workspace). |
| `src/cli.rs` | CLI headless: `--check`, `--version`, render từ `project.json`, mã thoát 1/2/130. |
| `src/jobs/` | Job cha → job con: `model.rs` (schema + validate), `prepare.rs` (ghép/trim/ASR/chia), `run.rs` (chạy + resume), `queue.rs` (hàng đợi, tiến độ, huỷ), `filters.rs` (lệnh render từng preset), `post.rs` (zip + lưu kho), `cleanup.rs`, `srt.rs`, `manifest.rs` (`parts.json`). |
| `src/routes/` | HTTP API: `jobs.rs`, `staging.rs` (nhận multipart + tạo job), `validate.rs`, `library.rs`, `settings.rs`, `misc.rs`, `projects.rs`, `templates.rs`, `asr.rs`, `project_inputs.rs`. |
| `src/ffmpeg/` | `args.rs` (lệnh ffmpeg thuần), `audio.rs`, `probe.rs`, `progress.rs`, `sidecar.rs` (tự tải ffmpeg + chạy), `video.rs`. |
| `src/split.rs` | Chia phần (B2/K3): kế hoạch phần, dò điểm im lặng (`silencedetect`), cache theo hash nội dung. |
| `src/renderstats.rs` | Đo tốc độ render, ước tính số phần/dung lượng/thời gian, kiểm đĩa trống, phép đo nhanh 3 s. |
| `src/zipwriter.rs` | Zip "stored" tự viết: stream từ đĩa 64 KiB, CRC32, ZIP64. |
| `src/presets.rs` | 12 preset builtin (kèm tier giới hạn + mức khuyến nghị) + override/thêm từ `presets_config.json`. |
| `src/storage.rs` | Kho video, giới hạn dung lượng/số file, dọn cũ nhất, `settings.json`. |
| `src/textover/` | drawtext / subtitles / watermark — biên filter, escape an toàn, safe-zone, font. |
| `src/project/` | `project.json`, kho dự án, validate, CLI render. |
| `static/index.html` | Khung HTML của UI (chỉ markup — không còn CSS/JS nội tuyến). |
| `static/css/` | 4 file CSS nối tiếp đúng thứ tự gốc (base → layout → components → theme) + `auto.css`. |
| `static/js/` | 25 module ES (api, ui, state, presets, split, clips, trim, preview, mix, templates, export, projects, queue, overlay, post, fonts, library, main, ux…), mỗi module ≤ 400 dòng; nhúng qua bảng tài nguyên trong binary, phục vụ ở `/static/…`. |

<details>
<summary><strong>Ghi chú tách module <code>src/</code> (0.9.0) — trước → sau</strong></summary>

Bản 0.9.0 tách các file nguồn lớn thành module nhỏ để dễ bảo trì, **không đổi hành vi**: API, tên trường `project.json`, lệnh ffmpeg và giao diện giữ nguyên như 0.8.0. Mọi module con có test đi kèm; test golden chốt 431 lệnh ffmpeg.

| File cũ (0.8.0) | Dòng | Sau tách (0.9.0) | File | Dòng (gồm test) |
| --- | ---: | --- | --- | ---: |
| `src/ffmpeg.rs` | 3.471 | `src/ffmpeg/{mod,args,audio,probe,progress,sidecar,video}.rs` + test | 12 | 3.667 |
| `src/jobs.rs` | 4.775 | `src/jobs/{mod,model,prepare,queue,run,filters,post,cleanup,srt}.rs` + test | 16 | 5.247 |
| `src/routes.rs` | 2.682 | `src/routes/{mod,jobs,projects,library,misc,settings,staging,templates,validate,project_inputs,asr}.rs` + test | 14 | 4.204 |
| `src/project.rs` | 2.321 | `src/project/{mod,schema,store,validate}.rs` + test | 7 | 1.365 |
| `src/textover.rs` | 2.307 | `src/textover/{mod,compose,escape,font,layout,options,subtitle,text,watermark}.rs` + test | 17 | 2.515 |

Tổng `src/` sau tách: **33.274 dòng** (gồm test trong file). Số dòng tăng so với bản cũ một phần do test tách ra file riêng và boilerplate module; logic sản phẩm không tăng.

**Nguyên tắc:** mỗi module sản phẩm ≤ 800 dòng; test đặt cạnh module (`*_tests.rs`) hoặc trong module nếu ngắn; API public của module giữ nguyên để `main.rs` và các route không phải đổi; không đổi tên trường JSON, đường dẫn API, hay thứ tự tham số ffmpeg — test golden `tests/golden/*.json` (431 case) và OpenAPI `docs/openapi.json` chốt hành vi trước/sau.

</details>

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

### Điều khiển engine từ ứng dụng khác

Tài liệu API đầy đủ (kèm `curl` chạy được cho từng nhóm): [docs/API.md](docs/API.md). Bản mô tả máy đọc được: `GET /api/openapi.json` (OpenAPI 3.0). Các route chính cho một ứng dụng khác:

| Method | Endpoint | Chức năng |
| --- | --- | --- |
| `GET` | `/api/health` | `{ok, version, ffmpeg, encoders, queue}` — không cần token. |
| `GET` | `/api/version` · `/api/capabilities` | Phiên bản; preset, chế độ ghép, tuỳ chọn hỗ trợ và mọi giới hạn. |
| `GET` | `/api/jobs/{id}/events` | Server-Sent Events: mỗi lần trạng thái job đổi (`{status, progress, children[], error?}`), đóng khi job kết thúc, keep-alive mỗi 15 s. |
| `POST` | `/api/jobs` (+ `callback_url`) | Trường `callback_url` (chỉ `http://localhost` / `http://127.0.0.1`): khi job kết thúc engine POST `{job_id, status, outputs[]}` một lần, thử lại tối đa 3 lần, chờ tối đa 5 s mỗi lần. |

Mọi lỗi API trả JSON `{error: {code, message}}` với `code` ổn định (`bad_request`, `unauthorized`, `not_found`, `conflict`, `disk_full`, …). Bật `RVM_API_TOKEN` và `RVM_CORS_ORIGINS` để trình dựng chạy ở origin khác gọi được engine (mặc định cả hai tắt).

## 🧪 Kiểm thử

```bash
cargo test --release   # 509 test (508 pass, 1 ignored; 0 warning)
cargo clippy --all-targets -- -D warnings   # CI: mọi cảnh báo = lỗi
```

Phạm vi: filter args từng preset × fit mode, offset xfade cộng dồn, escape hex↔ASS, drawtext/subtitles/watermark 5 vị trí + safe-zone + moving `mod(t/N,4)`, logo graph, zip CRC32, preset override, rotation 90/180/270, JSON brace-matching, cắt theo `max_duration_sec` (kể cả tính lại fade-out), **đơn vị lặp crossfade** (offset đúng với D và f khác nhau, f làm tròn theo khung, chuỗi quá ngắn → tắt/giảm), **trim audio** (chuỗi `atrim`/`asetpts`/fade đúng, độ dài sau trim, nhiều file trim khác nhau, 400 rõ ràng).

Bộ E2E encode thật (`scripts/`): input xoay metadata, VFR, 4K, MKV/WebM/MOV, file giả đuôi, SRT lệch, logo JPG, 7 preset song song, ASR autosub burn-in (verify pixel), 39 test UI trên browser thật (bố cục 1 cột, kho tự nạp, responsive 375px), stream Range + MD5, huỷ job.

C5: `scripts/e2e_c5_relocate.py` (45 — đóng gói bằng `scripts/package_release.sh`, giải nén sang thư mục khác, chạy từ CWD khác: `GET /` khớp md5 `static/index.html`, thư mục dữ liệu + `presets_config.json` cạnh exe, `--check`/`--version`, thiếu ffmpeg → thoát 1 + hướng dẫn Linux + `error.log`, zip giữ bit +x).

B4: `scripts/e2e_b4_loop_trim.py` (64 — E2E backend: clip 4s lặp cho audio 15s, đo sai khác điểm ảnh giữa 2 khung tại điểm nối, crossfade phải thấp rõ so với cắt cứng; trim 5→17s của audio 25s ra 12.04s; 2 file trim khác nhau; chia phần sau trim; 6 case 400) và `scripts/e2e_b4_ui.py` (63 — Playwright: kéo tay chuột/cảm ứng → tổng cập nhật, bàn phím, ô `mm:ss.s`, xuất thật audio 25s trim còn 12s → file ra 12.0s, cắt im lặng, file 220MB, 375px).

### Bộ script kiểm thử E2E (`scripts/`)

Mọi script chạy từ **thư mục gốc repo** (nơi có `Cargo.toml`), sau khi đã build:

```bash
cargo build --release
python3 scripts/e2e_c3.py        # ví dụ
```

CI chạy bộ C3+C4+C5 trên ubuntu và C5 trên macOS sau mỗi push/PR — media test tự sinh bằng ffmpeg, không cần máy phát triển.

| Script | Kiểm gì | Cần |
| --- | --- | --- |
| `e2e_a1_audio_only.py` · `e2e_a2_output_name.py` · `e2e_a3_storage.py` | tách MP3, tên sản phẩm, giới hạn kho | server đang chạy ở `RVM_E2E_BASE` (mặc định :3201) |
| `e2e_b2_split.py` · `e2e_b4_loop_trim.py` · `e2e_c2.py` · `e2e_c3.py` · `e2e_c4.py` | chia phần, loop mượt + trim, template/BGM, xem thử + encoder, chế độ ghép + hàng đợi | tự khởi server riêng (cổng 3204/3205/3213/3214), cần binary `target/release/radio-video-merger` |
| `e2e_p1_projects.py` · `e2e_p2_cli.py` | kho dự án (API so với CLI render cùng `project.json`, đủ 50 dự án → 409, vượt `RVM_PROJECTS_MAX_GB` → 507) và CLI headless (`--json`, mã thoát 1/2/130) | tự khởi server riêng (cổng trống), cần binary `target/release/radio-video-merger` |
| `e2e_f2_control.py` · `e2e_f2_api_doc.py` · `e2e_f2_body_limits.py` | điều khiển engine từ ứng dụng khác (token, CORS + preflight, SSE, `callback_url` tới server nghe tạm, cảnh báo `RVM_HOST`, UI hỏi token), đối chiếu từng ví dụ của `docs/API.md` với server thật, trần body trả 413 | tự khởi server riêng (cổng trống), cần binary release; phần UI cần Playwright (thiếu thì bỏ qua), phần cú pháp ví dụ cần `node` (thiếu thì bỏ qua) |
| `e2e_f3_asr.py` · `e2e_f3_ui_asr.py` | ASR local whisper.cpp: job `/api/asr`, cấu trúc `.srt`, huỷ, nhãn engine + bảng cue sửa được | cần `whisper-cli` + model `tiny` (thiếu thì TỰ BỎ QUA kèm lý do rõ); bản UI cần Playwright |
| `e2e_f4_assets.py` | tệp đi kèm: 1 video 2 preset chia 2 phần → `.jpg` đúng kích thước, `.txt` đủ biến + PHẦN x/y + ghi công, `.credits.txt`, có trong zip + kho | cần binary release + ffmpeg |
| `e2e_c5_relocate.py` | đóng gói + chép exe sang thư mục khác, `--check`, thiếu ffmpeg, zip. Phần "thiếu ffmpeg": 6a luôn chạy (RVM_FFMPEG_PATH trỏ file hỏng); 6b chỉ áp dụng trên máy không tự tải được ffmpeg (máy có mạng → app tự tải, 6b bỏ qua) | `zip`/`unzip`, `ffmpeg` trong PATH |
| `e2e_templates.py` · `e2e_autosub.py` · `e2e_sweep.py` · `e2e_verify_fixes.py` · `e2e_multiaudio.py` | template, phụ đề tự động (cần mạng + khoá z.ai), quét preset, sửa lỗi cụ thể, nhiều audio | server đang chạy (`RVM_BASE`, mặc định :3000) |
| `e2e_b4_ui.py` · `e2e_c2_ui.py` | giao diện thật (Playwright Chromium). `e2e_c2_ui.py` kiểm cả pill "N job đang chạy" trên header (bấm Xuất → hiện ≥ 1 trong 1 giây, bấm Huỷ → về 0 trong 1 giây, khớp thẻ hàng đợi) và slug template có Đ/đ | `pip install playwright && playwright install chromium` |
| `package_release.sh` | đóng gói 1 bản phát hành (dùng bởi release.yml) | bash, `zip`/`tar` |
| `verify_release_assets.py` | kiểm 4 gói phát hành: đủ 4 file + bit +x (dùng bởi job verify của release.yml) | python3 |
| `make_media.py` | sinh media test cho bộ cũ | ffmpeg |
| `check_index_js.py` | cú pháp từng module ES trong `static/js/` + kiểm đơn vị hàm JS thuần (hiện: `sanitizeSlugCtpl` — "Kênh Radio Đêm" → `kenh-radio-dem`) | `node` |
| `win_smoke.ps1` | kiểm khói trên Windows với gói đã giải nén: `--version`, `--check` (in rõ ffmpeg có/không), server nền cổng 3011 + `GET /api/health`, tạo job từ media tự sinh bằng ffmpeg, đợi xong, kiểm `.mp4` tồn tại và `ffprobe` đọc được, tắt server; PASS/FAIL từng bước, thoát ≠ 0 khi lỗi (chạy trong job CI `e2e-windows`) | PowerShell 5.1+ · tham số `-Dir` để trỏ thư mục khác chỗ exe |

Biến môi trường cho E2E:

- `RVM_BASE` / `RVM_E2E_BASE` — địa chỉ server mặc định cho script không tự khởi server.
- `RVM_E2E_MEDIA` — thư mục media test (mặc định `<repo>/e2e_media`, tự sinh khi thiếu bằng ffmpeg; không commit). Máy thiếu Pillow hoặc font hệ thống thì `logo.png`/`cover.jpg`/`font.ttf` được bỏ qua với cảnh báo — chỉ bộ C2/C4-UI cần các file này.
- `RVM_E2E_MEDIA_LEGACY` — thư mục media cho bộ cũ (mặc định `<repo>/e2e_media/legacy`, sinh bằng `make_media.py`).
- `RVM_E2E_*_PORT` — cổng của server riêng từng bộ (3204, 3205, 3213, 3214…).

Bộ cũ giai đoạn 0.4 (giữ làm lịch sử): `e2e_test.sh`, `e2e_phase2.sh`, `e2e_phase3.sh`, `e2e_ui_v2.sh`, `e2e_b2_ui.sh` dùng
`agent-browser`/`ensure_server.sh` và một số đường dẫn còn tính theo máy phát triển — có thể cần chỉnh trước khi
chạy. Từ 0.9.0, `e2e_ui.py`, `e2e_v04.py`, `e2e_viz_wave.py`, `e2e_deep_*.py` đã được cập nhật cho giao diện Cơ bản / Nâng cao và chạy được trên máy dev.

## 🔄 Phát hành bản mới (GitHub Actions)

**CI** (`.github/workflows/ci.yml`) chạy với mọi push lên `main` và mọi pull request: `cargo clippy --all-targets -- -D warnings` (mọi cảnh báo rustc/clippy đều FAIL), `cargo build --release --locked`, `cargo test --release --locked`, rồi chạy thử `--version` và `--check` trên binary vừa build — trên Ubuntu, Windows, macOS. Ngoài ra có 2 job **E2E backend thật** (media test tự sinh bằng ffmpeg, không phụ thuộc máy phát triển): ubuntu chạy `scripts/e2e_c3.py` + `scripts/e2e_c4.py` + `scripts/e2e_c5_relocate.py`, macOS chạy `scripts/e2e_c5_relocate.py` — mỗi job giới hạn 15 phút, có cache cargo.

**Phát hành** (`.github/workflows/release.yml`) — quy trình:

1. Tăng `version` trong `Cargo.toml` (Cargo.lock cập nhật khi build), cập nhật badge + ghi chú bản mới vào mục **Lịch sử phiên bản** trong README (tài liệu dự án gồm README.md + SETUP.md; docs/API.md là tham chiếu API).
2. Commit rồi đẩy tag trùng version: `git tag v0.9.3 && git push origin v0.9.3`. Tag không khớp `Cargo.toml` → workflow FAIL ngay bước đầu (không phát hành nhầm).
3. Workflow build `--release --locked` cho `linux-x64` (ubuntu-24.04), `windows-x64` (windows-2025), `macos-arm64` (macos-15), `macos-x64` (macos-15-intel); mỗi binary qua `--version` + `--check`. `scripts/package_release.sh` đóng gói zip/tar.gz (file chạy + `presets_config.json` + `README.md` + `LICENSE`); gói Linux được giải nén sang thư mục khác và chạy thử (`--check`, `GET /` so khớp `static/index.html`).
4. GitHub Release `v<version>` tạo với 4 gói + `SHA256SUMS.txt`; nội dung = lời dẫn tới mục *Lịch sử phiên bản* trong README + danh sách commit tự sinh.
5. **Kiểm chứng chéo** (job `verify`): tải đúng 4 gói từ Release vừa tạo (không phải artifact nội bộ), đối chiếu SHA256 từng gói, kiểm mỗi gói đủ 4 file (`scripts/verify_release_assets.py`), rồi giải nén và chạy `--check` trên runner đúng nền tảng của từng gói — 4 nền tảng độc lập, fail sớm nếu gói hỏng.

Chỉ thử build mà không phát hành: **Run workflow** (workflow_dispatch) — các gói nằm trong Artifacts `release-packages`. Toolchain pin ở `RUST_VERSION` trong cả hai workflow (hiện `1.100.1`) để kết quả "0 warning" ổn định giữa các lần chạy; nâng tại đó khi muốn kiểm với toolchain mới. Kiểm cú pháp workflow bằng `actionlint` (kèm shellcheck). Đóng gói thử ở máy Linux: `scripts/package_release.sh target/release/radio-video-merger 0.9.3 linux-x64 tar.gz dist`.

## 🤝 Đóng góp

Mọi pull request đều qua CI trên 3 hệ điều hành (Ubuntu, Windows, macOS) — chuẩn để merge:

1. **0 cảnh báo**: `cargo clippy --all-targets -- -D warnings` phải sạch (CI FAIL khi có bất kỳ cảnh báo nào).
2. **Test pass**: `cargo test --release --locked` — đủ mọi test, không bỏ test.
3. **E2E trước khi PR** khi đụng pipeline render / API / đóng gói: build `cargo build --release` rồi chạy tối thiểu `python3 scripts/e2e_c3.py`, `scripts/e2e_c4.py`, `scripts/e2e_c5_relocate.py` (CI cũng chạy đúng bộ này trên ubuntu; macOS chạy thêm `e2e_c5_relocate.py`). Hướng dẫn từng script ở mục *Kiểm thử* bên trên (bảng bộ E2E + biến môi trường).
4. **Không commit** media test (`e2e_media/`, `e2e_run/`), dữ liệu runtime (`library/`, `workspace/`, `settings.json`), file build (`target/`, `dist/`) hay **bất kỳ token/mật khẩu nào** — dùng biến môi trường.
5. Phát hành chỉ bằng tag `v<phiên bản>` sau khi CI xanh; không force-push `main` (giữ lịch sử tuyến tính).
6. **Quyền file**: mọi file nguồn (`.rs`, `.html`, `.md`, `.toml`, `.json`, `.yml`, `.png`…) để mode `100644`; chỉ script `.sh` là `100755`. Trên Windows/WSL, git hay báo đổi quyền oan (mọi file thành 100755) — đặt `git config core.fileMode false` để git bỏ qua thay đổi quyền; cần sửa quyền trong index thì dùng `git update-index --chmod=-x <file>` (hoặc `--chmod=+x` cho script `.sh`). Kiểm bằng `git ls-files -s | awk '$1=="100755"'` (chỉ còn script `.sh`).

## 🔒 Bảo mật

### Báo lỗi bảo mật

Vui lòng **không mở issue công khai** cho lỗ hổng bảo mật. Dùng **GitHub Security Advisories** của repo này (tab **Security → Report a vulnerability**) để báo cáo riêng tư — phản hồi trong vòng vài ngày.

### Phạm vi — dữ liệu đi đâu

App chạy local và xử lý media trên chính máy người dùng. Ngoại lệ duy nhất gửi dữ liệu ra ngoài là tính năng **phụ đề tự động (ASR)** — gửi đoạn audio tới dịch vụ nhận dạng giọng nói online của z.ai (xem [Phụ đề tự động chạy thế nào](#-phụ-đề-tự-động-chạy-thế-nào)) — tắt tính năng này nếu không muốn dùng.

### Quy tắc với thông tin xác thực (credentials)

- Không commit token, mật khẩu, khoá API vào code, issue hoặc lịch sử commit.
- Token GitHub cho việc đóng góp chỉ cần quyền tối thiểu (Contents / Workflows: *Read and write*), đặt hạn dùng ngắn và **revoke ngay khi hết việc**.
- Nếu token đã lộ (dán vào chat, commit nhầm…): revoke ngay trong GitHub → Settings → Developer settings, rồi xoá lịch sử chứa nó.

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

- **Bản 0.9.3 (17/12) — M3 · Thẻ tiêu đề từng phần khi chia (≥ 2 phần)**:
  - Thẻ hiện ở `options.part_title.seconds` giây đầu của MỖI phần (mặc định 3, 1–10; mờ vào/ra 0–1.5s), nền 3 kiểu: ảnh (dùng chung `part_title_image` / riêng từng phần `part_image_<index>`), khung đầu của phần (mờ + tối), màu đặc; chữ dùng đúng bộ kiểu chữ overlay, tự xuống dòng, nằm trong vùng an toàn, né watermark/phụ đề. Thẻ kết `end_card` hiện ở cuối mỗi phần trừ phần cuối ("Xem tiếp Phần {phan_sau}").
  - Tiêu đề tự động `auto_titles: "first_cue"` — câu phụ đề đầu của phần (SRT/ASR) cắt ≤ 60 ký tự; `{tieu_de_phan}` đi vào mẫu + caption (`{phan}` `{tong_phan}` `{phan_truoc}` `{phan_sau}` `{danh_sach_phan}` — danh sách dán được vào bình luận ghim). `/api/split-preview` (kèm SRT) trả tiêu đề đề xuất từng phần.
  - Ảnh bìa từng phần `thumbnail.per_part` — lấy khung giữa thẻ (đúng thiết kế thẻ, ảnh + chữ); nhãn "Phần i/n" cũ vẫn độc lập.
  - Dựng bằng filter trong pass cuối (ảnh input `-loop 1 -t`, `overlay enable='between'`, `fade alpha`) — không render trước; bật thẻ không đổi lệnh của tuỳ chọn khác (golden 4 vector mới, 105 vector cũ không đổi). Tiếp tục sau khi huỷ ra nội dung giống hệt (framemd5).
  - UI: Cơ bản chỉ hiện khi ≥ 2 phần (công tắc + mẫu + ảnh dùng chung); Nâng cao có bảng từng phần (tiêu đề sửa được, ảnh riêng chọn/kéo-thả), thời lượng/fade/vị trí/thẻ kết/tiêu đề tự động/ảnh bìa từng phần; lớp CSS xem trước thẻ trên khung preview; thẻ tóm tắt "Thẻ tiêu đề: N giây đầu mỗi phần"; mobile 375px không tràn.
  - E2E mới: `scripts/e2e_m3_the_tieu_de.py` (52 kiểm: ảnh đỏ P2/xanh lá P3 — màu trội đúng; giây seconds+1 giống hệt bản không thẻ; thẻ kết P1–2 không có ở P3; 3 ảnh bìa khác nhau; caption có danh_sach_phan; resume giống hệt; validate 400; split-preview titles) + `scripts/e2e_m3_ui.py` (24 kiểm Playwright).
- **Bản 0.9.2 (17/12) — M2 · Video nền nối tiếp giữa các phần (THAY ĐỔI HÀNH VI MẶC ĐỊNH)**:
  - Chia phần: phần k dựng video nền bắt đầu **đúng chỗ phần k-1 kết thúc** (pha `s_k mod U` của chu kỳ lặp, dùng đúng điểm cắt thật kể cả khi cắt tại im lặng/kéo tay) — như thể một video nền lặp liên tục bị cắt ra. Phần 1 và job không chia: lệnh ffmpeg **không đổi** (golden 101 vector cũ giữ nguyên một ký tự, thêm 5 vector mới). Nhạc nền nối tiếp theo đúng pha (`bgm_k = s_k mod độ dài bgm`); watermark di chuyển dùng đồng hồ toàn bộ audio; thanh tiến độ có phạm vi `part` (mặc định) / `overall`.
  - Tuỳ chọn `split.continuous_background` **mặc định bật** (`false` = hành vi cũ mỗi phần nền từ đầu; project.json cũ đọc ra `true`); `visuals.progress_scope`; `options.preview.part` cho `POST /api/preview`.
  - UI: công tắc "Video nền nối tiếp giữa các phần" (Nâng cao) + nhãn thẻ Tóm tắt tự động + ô "Xem thử từ phần N".
  - Tiếp tục sau khi huỷ: `parts.json` lưu φ_k, pha nhạc nền, cờ; kết quả Tiếp tục khớp tuyệt đối lần chạy thẳng (framemd5 từng phần); đổi cờ/tuỳ chọn giữa hai lần chạy → từ chối (vân tay input đổi).
  - Hiệu năng: dịch pha bằng input seek `-ss φ` trước `-stream_loop -1` — chi phí chỉ tỉ lệ với φ, không dựng lại nền cho mỗi phần (chi tiết `docs/REFACTOR_NOTES.md`). E2E `scripts/e2e_m2_tiep_noi.py` (60): khung đầu phần 2/3 khớp bản không chia tại s_k (SSIM ≥ 0.9), 3 khung đầu khác nhau, tần số trội nhạc nền khớp ±5%.
- **Bản 0.9.1 (12/12) — K1 · K2 · K3**:
  - **K1 — Tóm tắt tự động một nguồn:** hàm `autoPlan()` dựng cùng lúc `{context, summary, options}`; thẻ "Tóm tắt tự động" và request xuất không thể lệch nhau. Chỉ sự kiện **thật** của người dùng (`isTrusted`) mới khoá quy tắc; nạp trang/áp template/dự án không tự khoá. Số phần nhất quán mọi nơi (UI, tên file, server) với **dung sai 0,5 s**; bố cục 2 cột ≥ 1200 px, trang Cơ bản ≤ 2600 px @ 1366×900.
  - **K2 — Giới hạn theo cấu hình:** 12 preset builtin (thêm **Instagram Reels** 20 phút/khuyến nghị 3 phút, **YouTube Shorts** 3 phút, **Facebook Reels** không giới hạn), id cũ giữ nguyên. TikTok 5 tier (3/5/10/30/60 phút, mặc định 10 phút); X miễn phí/Premium; Facebook/YouTube theo xác minh. `GET/PUT /api/preset-limits` lưu `settings.json`; job mang giới hạn đã chốt nên project/template/CLI cho kết quả giống UI. Bảng "Giới hạn nền tảng" (Nâng cao) + dòng "Giới hạn: … [Đổi]" (Cơ bản).
  - **K3 — Audio vài giây tới vài giờ:** 4 chiến lược `options.split.strategy` (`platform_max` / `recommended` / `target_minutes` 1–600 / `none` + xác nhận nền tảng bị vượt). Đệm số 0 `_phan01`/`_phan001` (kể cả jpg/txt/credits). **Ước tính trước khi xuất**: số phần + dung lượng + thời gian theo tốc độ đã đo + đĩa trống; job đầu có nút **Đo nhanh 3 s** (`POST /api/render-stats/probe`); cảnh báo > 20 phần / > 2 giờ; **từ chối** khi đĩa trống < 3× ước tính (file render + bản kho + zip cùng lúc). Zip **stream từ đĩa** 64 KiB + ZIP64 (không dựng RAM). `parts.json` + `POST /api/jobs/{id}/resume` chỉ render phần dở (ffprobe xác thực; input đổi → 400). Phần render song song (`RVM_PART_PARALLEL`, mặc định max(1, lõi/4), tối đa 4); dò im lặng **cache theo hash nội dung** + nút Huỷ; dọn kho không đụng file job còn phần chưa xong.
  - **Sửa lỗi trong đợt rà soát:** huỷ tất cả giữ thư mục job chia phần (trước xoá mất khả năng Tiếp tục); resume luôn ghi đè file dở dang cũ; lỗi không nghiêm trọng (ASR/điểm cắt tay) chuyển thành ghi chú thay vì báo job lỗi; khoá song song cho phép đo nhanh; hash audio dài chạy ngoài worker tokio; ghi `settings.json` nguyên tử + serialise hai nhánh ghi; ước tính dung lượng nhân theo số preset; cache dò im lặng tính cả file/cửa sổ trim; tóm tắt dùng đúng giới hạn chiến lược; khôi phục chiến lược chia từ project/template; Esc không xoá job xem thử đang chạy; nút Tải có token đọc URL hiện tại; không giải mã dạng sóng ở Cơ bản (tiết kiệm RAM); polling không chồng request và không phá focus bàn phím.
- **Bản 0.9.0 (10/12)** — **Giao diện Cơ bản / Nâng cao**: mặc định chỉ ~11 ô (trước 106), app tự quyết khung / chia phần / chuẩn hoá âm lượng −14 LUFS / ducking / fade / crossfade / chất lượng; thẻ **Tóm tắt tự động** kèm nút "Đổi"; chế độ Nâng cao giữ đủ 106 ô cũ, ô ẩn vẫn gửi giá trị mặc định (API không đổi) · **tách mã nguồn** `src/` (ffmpeg.rs 3.470 dòng → module `ffmpeg/{args,audio,probe,progress}` + jobs/routes/project/textover ≤ 800 dòng; test golden 431 lệnh ffmpeg — hành vi, API, OpenAPI không đổi) · `--check` thiếu ffmpeg trên Windows in lệnh `winget install --id Gyan.FFmpeg -e` + cách thêm PATH · biến `RVM_NO_OPEN` tắt tự mở trình duyệt · `scripts/win_smoke.ps1` kiểm khói trên Windows + job CI `e2e-windows`. Chi tiết: khối **Bản 0.9.0 — chi tiết** bên dưới.
- **Bản 0.8.0 (06/12)** — F1 kho dự án + API `project.json` + CLI render headless (`--json`, mã thoát 1/2/130) · F2 điều khiển engine từ ứng dụng khác (`RVM_API_TOKEN`, `RVM_CORS_ORIGINS`, SSE `/api/jobs/{id}/events`, `callback_url` localhost, tài liệu `docs/API.md` + OpenAPI) · F3 **ASR chạy local bằng whisper.cpp** (model tự tải kiểm SHA-256, audio không rời máy; engine online thành tuỳ chọn có nhãn rõ) · F4 tệp đi kèm đăng bài (ảnh bìa `.jpg` tự chọn khung nét nhất, caption `.txt` theo `captions_config.json`, ghi công `.credits.txt`) · F5 tái cấu trúc `static/` thành `static/css/` + `static/js/` 19 module ES nhúng binary qua bảng tài nguyên — **không đổi hành vi/giao diện** (so ảnh 11 cặp, xấu nhất 0.334% ≤ 0.5%) · 460 test, 0 warning. Chi tiết: khối **Bản 0.8.0 — chi tiết** bên dưới.
- **Bản 0.6.0 (02/12)** — Bản đầu tiên có **binary chạy sẵn** (Windows x64, macOS arm64/x64, Linux x64) qua GitHub Actions Release · `--check` / `--version` · kiểm ffmpeg lúc khởi động in hướng dẫn cài theo hệ điều hành + `error.log` · gói C2 (template kênh, BGM/ducking/loudnorm, mẫu tên), C3 (xem thử 10 giây, encoder GPU), C4 (chế độ ghép + hàng đợi) vào bản chính thức · 351 unit test, 0 warning, clippy `-D warnings` trong CI. Chi tiết: khối **Bản 0.6.0 — chi tiết** bên dưới.
- **Bản 0.5.0** — A1 Tách âm thanh MP3 · A2 Tên sản phẩm · A3 Giới hạn lưu trữ kho video. Chi tiết: khối **Bản 0.5.0 — chi tiết** bên dưới.
- **Bản 0.5.0 + B4 (01/12)** — **Loop mượt**: crossfade tại điểm nối khi lặp (`loop_crossfade_sec`, đơn vị lặp `xfade(C[f:D], C[0:f])`, tự giảm/tắt khi chuỗi ngắn) · **Trim audio**: 2 tay kéo trên dạng sóng + ô `mm:ss.s`, nghe thử, cắt im lặng đầu/cuối (`POST /api/audio-silence`), `atrim` trước khi nối, mọi độ dài tính sau trim · 263 unit test, E2E `scripts/e2e_b4_loop_trim.py` (64) + Playwright `scripts/e2e_b4_ui.py` (63).
- **Bản 0.5.0 + B3 (28/11)** — Giao diện v2 (CSS/JS làm mới) · rà lại `src/`: gộp 3 chỗ tính độ dài output và 2 runner `silencedetect` trùng nhau thành một, `cargo clippy` sạch lỗi · kiểm giao diện tự động `scripts/e2e_b2_ui.sh` (105) + `scripts/e2e_ui_v2.sh` (25).
- **Bản 0.5.0 + B1/B2 (28/11)** — B1 hoàn thiện (xem trước WYSIWYG, tiến độ không lùi, ghi nhớ cấu hình `rvm-settings`, `RVM_DATA_DIR`, xuất stereo) · **B2 Tự chia phần** khi audio vượt `max_duration_sec` (thuật toán ở `src/split.rs`, E2E `scripts/e2e_b2_split.py`, kiểm UI `scripts/e2e_b2_ui.sh`).
- **Bản 0.4** — rà soát mã nguồn + visualizer sóng âm, thanh tiến độ, chất lượng encode. Chi tiết: khối **Bản 0.4 — chi tiết** bên dưới.
- **Bản 0.3 (24/11)** — Thư viện **12 mẫu chữ chuyên nghiệp** (Cổ điển · Tin nóng · Neon · Karaoke · Podcast · Chat radio · Thể thao · Retro 3D · Trích dẫn · Tối giản · Cảnh báo · Đêm muộn) + nền chữ, bóng đổ, letter-spacing, VIẾT HOA, lớp accent 2 màu; xem trước CSS đồng bộ 100%.
- **Bản 0.2 (24/11)** — Cắt đúng `max_duration_sec` của preset (fade-out tính lại để kết thúc tại điểm cắt), UI cảnh báo trước khi render, API nhận cả dạng flat + lồng, validate âm lượng/fade sớm, whitelist 18 transition xfade.

Ghi chú đầy đủ từng bản:

<details>
<summary><strong>Bản 0.9.0 — chi tiết (Cơ bản / Nâng cao · tách module · Windows)</strong></summary>

## Bản 0.9.0 — Giao diện Cơ bản / Nâng cao · Tách mã nguồn · Kiểm khói Windows

Bản này tập trung vào **dễ dùng hơn** và **dễ bảo trì hơn**: người dùng thường chỉ cần tải file → chọn nền tảng → bấm Xuất; mọi tính năng cũ vẫn còn nguyên, chỉ gọn lại sau công tắc "Nâng cao". Phần server gần như không đổi — API, `project.json`, tên trường gửi lên và hành vi render giữ nguyên bản 0.8.0.

### 🧠 Giao diện hai chế độ

- Công tắc **Cơ bản / Nâng cao** trên thanh trên, ghi nhớ vào localStorage (cài đặt phiên bản 2, tự nâng cấp từ phiên bản 1 — không mất tuỳ chọn đã lưu).
- **Cơ bản (mặc định)**: chỉ còn ~11 ô nhập/chọn (trước đây 106): nguồn, 4 nền tảng hay dùng + nút "Thêm nền tảng", hiệu ứng âm thanh, tên sản phẩm, xuất.
- **Nâng cao**: hiện lại đủ 106 ô như bản cũ, gom thành nhóm mở/được (`<details>`). Ô điều khiển bị ẩn ở Cơ bản **vẫn gửi giá trị mặc định/tự động** lên server như thường.
- **Thẻ "Tóm tắt tự động"** ngay trên nút Xuất: liệt kê các quyết định app tự đưa ra ("Chia 3 phần (audio 30:00 > 10:00)", "Khung: nền mờ (video 16:9 → 9:16)", "Chuẩn hoá âm lượng −14 LUFS"…). Mỗi dòng có nút **Đổi** (nhảy thẳng tới đúng ô trong Nâng cao) và **Tự động** (trả ô đó về chế độ tự). Cập nhật ngay khi đổi file / nền tảng.
- **Quy tắc tự động** (áp dụng ở cả hai chế độ trừ khi người dùng tự chỉnh ô đó): khung nền mờ/che lấp theo độ lệch tỷ lệ > 10%; tự chia phần khi audio vượt giới hạn nền tảng ("Cắt cụt" chỉ còn ở Nâng cao, kèm hộp xác nhận khi mất > 20% audio); chuẩn hoá âm lượng −14 LUFS bật mặc định; ducking tự bật khi có nhạc nền; fade-out 1s / chuyển cảnh `fade` 0.5s / crossfade lặp 0.5s; chất lượng Cân bằng + bộ mã hoá Tự động; chế độ nhanh tự tắt khi có lớp chữ / watermark / khung; phụ đề tự bật khi tải `.srt`; watermark + tiêu đề đăng bài tự điền từ Template kênh.
- Thư viện thu gọn còn 5 mục mới nhất + "Xem tất cả", giới thiệu 3 bước tự thu gọn sau lần xuất thành công đầu tiên, các ô cấu hình gom vào menu **Cấu hình**.
- Logic quyết định tách riêng ở `static/js/auto.js` (hàm thuần) — test bằng `node scripts/auto_test.mjs`, không cần npm.

### 🧹 Tách mã nguồn `src/` (không đổi hành vi)

- `src/ffmpeg.rs` (3.471 dòng) tách thành `src/ffmpeg/{mod,args,audio,probe,progress,sidecar,video}.rs` + test; `jobs.rs` / `routes.rs` / `project.rs` / `textover.rs` tách tiếp thành module ≤ 800 dòng. Xem bảng file + dòng trong khối **Ghi chú tách module** bên dưới.
- Nghiệm thu: build 0 warning; `cargo test --release` 469 pass; **test golden 431 lệnh ffmpeg** (4 file vector) so trước/sau giống hệt; OpenAPI trước/sau trùng từng byte; E2E c3/c4/c5_relocate pass.

### 🪟 Windows: kiểm khói + hướng dẫn rõ hơn

- `scripts/win_smoke.ps1` — kiểm khói tự động trên máy Windows đã giải nén gói phát hành: `--version`, `--check`, chạy server nền cổng 3011, `GET /api/health`, tạo job từ media tự sinh, đợi xong, kiểm `.mp4` và `ffprobe`, tắt server — in PASS/FAIL từng bước.
- CI thêm job **`e2e-windows`** chạy `win_smoke.ps1` sau khi build; YAML đã qua `actionlint`.
- `--check` khi thiếu ffmpeg trên Windows in lệnh `winget install --id Gyan.FFmpeg -e` (hoặc choco/gyan.dev) **kèm cách thêm thư mục `bin` vào PATH**, rồi thoát 1.
- Biến `RVM_NO_OPEN=1` tắt tự mở trình duyệt lúc khởi động — cho script, CI, docker.
- README thêm mục **Cài trên Windows** (tải gói, `Get-FileHash`, winget, SmartScreen, `--check`) và bổ sung **Khắc phục sự cố**.

### Số kiểm (máy dev Linux, Playwright 1366×900)

- Cơ bản: 11 ô hiển thị (2 input/select + 6 nút nhóm + 3 công tắc) — trước 106; Nâng cao: 106 ID gốc còn đủ, không mất ô.
- `POST /api/jobs` ở Cơ bản với audio 30:00 + TikTok: `fit_mode=blur`, `split=split`, `loudnorm=true (-14, không chính xác)`, `fade_out=1`, `quality=balanced`, `encoder=auto`, crossfade lặp 0.5s — đúng quy tắc.
- Mobile 375px: không tràn ngang; 0 lỗi console (desktop + mobile).

### Kiểm thử

`cargo test --release`: **469 pass / 0 fail** (1 ignored) · `cargo clippy --all-targets -- -D warnings`: sạch · `actionlint` sạch · 28 test hàm thuần `auto.js` · E2E tự khởi server đều pass sau khi cập nhật 9 script cho giao diện mới.

### Không đổi

API và tên trường (`/api/jobs`, `project.json`), hành vi render (test golden), tên file output, template kênh, mọi tính năng 0.8.0 và cũ hơn.

</details>

<details>
<summary><strong>Bản 0.8.0 — chi tiết (F1–F5)</strong></summary>

## Bản 0.8.0 — Kho dự án · Điều khiển engine · ASR local · Tệp đi kèm · Tái cấu trúc UI

#### F1 — Kho dự án + API + CLI

- **Kho dự án** `projects/` (song song kho video): lưu bản `project.json` mô tả đủ job (clip, audio, trim,
  preset, mọi tuỳ chọn) — nạp lại để chạy tiếp, xuất/nhập file, xoá; giới hạn `RVM_PROJECTS_MAX_GB`
  (1–1000 GB, mặc định 10) + tối đa 50 dự án (409 khi đầy).
- **CLI headless**: `radio-video-merger render <project.json>` render không cần UI; `--json` xuất kết quả
  máy đọc được; mã thoát đúng theo lỗi (1 lỗi render, 2 lỗi đầu vào, 130 bị huỷ).

#### F2 — Điều khiển engine từ ứng dụng khác (HTTP)

- **Token API** `RVM_API_TOKEN`: mọi `/api/*` (trừ `/api/health`) yêu cầu `Authorization: Bearer`,
  so sánh hằng thời gian; UI hỏi token một lần khi gặp 401.
- **CORS** `RVM_CORS_ORIGINS`: whitelist origin, preflight đúng chuẩn, không dùng `*`.
- **SSE** `GET /api/jobs/{id}/events`: đẩy trạng thái job theo sự kiện, keep-alive 15 s, đóng khi job xong.
- **`callback_url`** (chỉ `http://localhost`/`127.0.0.1`): engine POST kết quả một lần khi job kết thúc,
  thử lại tối đa 3 lần, chờ tối đa 5 s mỗi lần.
- **Tài liệu API** đầy đủ `docs/API.md` (mỗi ví dụ `curl` chạy được, đối chiếu bằng E2E) +
  `GET /api/openapi.json` (OpenAPI 3.0, có unit test khớp route ↔ tài liệu).
- Trần body JSON/multipart trả **413** rõ ràng; cảnh báo khi `RVM_HOST` đặt ngoài loopback.

#### F3 — Phụ đề tự động chạy LOCAL (whisper.cpp)

- Engine mặc định **local**: gọi `whisper-cli` như tiến trình con (cùng cơ chế sidecar với FFmpeg),
  audio **không rời máy**; engine online (z-ai) giờ là **tuỳ chọn** gắn nhãn "Dùng dịch vụ online".
- Model `tiny`/`base`/`small`/`medium` tự tải về `models/` lần đầu (tiến độ, huỷ, tải tiếp tục,
  **kiểm SHA-256** theo bảng checksum trong code).
- Hậu xử lý cue: ngắt dòng ≤ 42 ký tự/2 dòng, cue 1–6 s không chồng lấn, xoá cue rỗng/lặp ảo giác,
  karaoke theo từ (ASS `\kf`) khi có mốc từ.
- `POST /api/asr` tạo job nhận dạng (tiến độ/SSE/huỷ như job xuất) trả `{cues[], srt, ass}`;
  UI có **bảng cue sửa được** (mốc `mm:ss.s`, tìm & thay) trước khi xuất.

#### F4 — Tệp đi kèm đăng bài

- **Ảnh bìa `.jpg`** mỗi output: tự chọn khung **nét nhất** (Laplacian qua ffmpeg rawvideo, né khung
  quá tối/cháy) hoặc đúng giây chỉ định; vẽ chữ tiêu đề drawtext **tự xuống dòng tiếng Việt**.
- **Caption `.txt`** theo `captions_config.json` sửa được: 5 nền tảng, biến `{ten}/{kenh}/{ngay}/{preset}/{phan}/{tong_phan}`,
  hashtag tự `#` + bỏ trùng, cắt theo giới hạn từng nền tảng + cảnh báo phần bị cắt, `PHẦN x/y` khi chia phần.
- **Ghi công `.credits.txt`**: chỉ nguồn audio **thực dùng** sau trim/chia phần, cảnh báo giấy phép
  CC-BY/NC (không chặn render).
- Zip + kho video hiện **ảnh nhỏ** của output; UI thêm tab **Đăng bài** (xem trước + đếm ký tự từng
  nền tảng + copy).

#### F5 — Tái cấu trúc giao diện (KHÔNG đổi hành vi/giao diện)

- `static/index.html` 6124 → **748 dòng** chỉ còn markup (không còn CSS/JS nội tuyến); ID, class,
  `aria-*`, thứ tự DOM giữ nguyên 100%.
- `static/css/` 4 file (base → layout → components → theme) ghép lại **bằng từng ký tự CSS cũ** —
  cascade giữ nguyên tuyệt đối.
- `static/js/` **19 module ES**, mỗi module ≤ 400 dòng, không bundler không npm; mọi handler bằng
  `addEventListener`.
- **Bảng tài nguyên tĩnh** `src/assets.rs`: 24 tài nguyên `include_bytes!` lúc build; MIME đúng,
  `Cache-Control: public, max-age=300`, `ETag` fnv1a-64 + trả 304 khi `If-None-Match`; exe chép đi
  thư mục khác vẫn phục vụ đủ `/static/…` (không đọc đĩa lúc chạy).
- Unit test: bảng khớp 1-1 mọi file trong `static/`, không tham chiếu file thiếu, import JS +
  `url()` CSS giải được, không `TODO`/`console.log`, MIME/ETag/tra quyết + chặn thoát `static/`.

#### Kiểm thử

| Bộ | Kết quả |
| --- | --- |
| `cargo test --release --locked` | **460 pass**, 0 fail (0.6.0: 355) |
| `cargo clippy --release --all-targets --locked -- -D warnings` | **0 cảnh báo** |
| So ảnh Playwright trước/sau (11 cặp: desktop/mobile × dark/light + 3 trạng thái) | home **0.000% — khớp tuyệt đối**; tương tác xấu nhất **0.334% ≤ 0.5%** |
| E2E f2 control 68/68 · f2 api_doc 119/119 · f2 body-limits 6/6 · p1 dự án 50/50 · p2 CLI 25/25 · c2 43/43 · f3 asr 10/10 + UI 18/18 (thiếu whisper-cli thì tự bỏ qua kèm lý do) · f4 đăng bài 40/40 · a1 MP3 exit 0 · a3 storage 17/17 | **toàn bộ PASS** |

</details>

<details>
<summary><strong>Bản 0.6.0 — chi tiết</strong></summary>

## Bản 0.6.0 — Tải về chạy ngay + Template kênh · Xem thử · Chế độ ghép & Hàng đợi

Bản đầu tiên có **binary chạy sẵn** cho Windows x64, macOS (Apple Silicon và Intel) và Linux x64 —
không cần cài Rust. Kèm theo là 3 nhóm tính năng lớn đã hoàn thiện trên nhánh 0.5.0 (C2, C3, C4),
mỗi nhóm có unit test + E2E thật.

#### 📦 Tải bản chạy sẵn (C5)

- Trang **Releases** có 4 gói: `radio-video-studio-0.6.0-{windows-x64.zip, macos-arm64.tar.gz,
  macos-x64.tar.gz, linux-x64.tar.gz}` + `SHA256SUMS.txt`. Mỗi gói gồm file thực thi, `presets_config.json`
  (mẫu), `README.md`, `LICENSE`, file này. Frontend nhúng trong binary — chép riêng file thực thi đi
  nơi khác vẫn chạy đủ chức năng.
- Build tự động bằng GitHub Actions khi đẩy tag `v*` (`.github/workflows/release.yml`); CI
  (`.github/workflows/ci.yml`) chạy build + test + `clippy -D warnings` trên 3 hệ điều hành cho mọi PR.
- **ffmpeg**: nếu máy chưa có và có mạng, app tự tải bản chính thức về cạnh file chạy; không được thì
  in hướng dẫn cài **đúng theo hệ điều hành** (winget/choco/gyan.dev, brew, apt/dnf/pacman), ghi
  `error.log` cạnh file chạy rồi thoát.
- Cờ mới: `--check` (phiên bản app, đường dẫn + phiên bản ffmpeg/ffprobe, encoder dùng được, preset,
  thư mục dữ liệu, giới hạn kho, `RVM_MAX_JOBS`, cổng — thoát ngay) và `--version` / `-V`.
- Chạy từ thư mục khác: `presets_config.json` và `bin/` ffmpeg được tìm ở thư mục chạy rồi cạnh file exe.

#### C2 — Template kênh · Nhạc nền · Chuẩn hoá âm lượng · Mẫu đặt tên

- **Template kênh**: lưu/tải/xuất/nhập toàn bộ tuỳ chọn (kể cả logo, font) — `GET/PUT/DELETE /api/templates/{slug}`.
- **Nhạc nền (BGM)** với ducking sidechain, fade-in/out, trộn stereo; **loudnorm** 1 hoặc 2 lượt (mặc định −14 LUFS).
- **Mẫu đặt tên** `{ten} {preset} {ngay} {phan}` (+ `{stt}` ở C4), `GET /api/name-tokens`.

#### C3 — Bản xem thử 10 giây · Encoder phần cứng

- **Xem thử 10 giây** đúng chuỗi filter bản xuất (khung, chữ, phụ đề, watermark, visualizer, BGM), khung cạnh
  dài 540, libx264 ultrafast, không vào kho, tự xoá sau 10 phút — `POST /api/preview`.
- **Encoder GPU**: dò lúc khởi động (`ffmpeg -encoders` + thử encode 1 khung), UI chọn Tự động / CPU /
  từng GPU, GPU lỗi giữa chừng tự thử lại bằng libx264 (`GET /api/encoders`).

#### C4 — Chế độ ghép · Hàng đợi

- **Cách xử lý nhiều file**: Nối tiếp (cũ) · 1 audio × N video · N audio × 1/N video (ghép cặp theo thứ tự);
  mỗi biến thể là 1 job, đặt tên bằng thẻ `{stt}` hoặc bảng CSV/TSV "tên nguồn → tên sản phẩm"; cảnh báo
  tổng số file + dung lượng ước tính trước khi xuất.
- **Hàng đợi** `RVM_MAX_JOBS` (1–4, mặc định 1), trạng thái `queued` + vị trí, `GET /api/queue`,
  huỷ từng job / huỷ tất cả / **Thử lại** job lỗi (`POST /api/jobs/{id}/retry`), kiểm đĩa + giới hạn kho
  trước khi xếp hàng.

#### Kiểm thử

| Bộ | Kết quả |
| --- | --- |
| `cargo test --release` | **351/351 pass**, 0 warning |
| `cargo clippy --all-targets -- -D warnings` | sạch (đặt thành điều kiện CI) |
| `actionlint` 1.7.12 + shellcheck 0.11.0 trên `ci.yml`, `release.yml` | 0 lỗi |
| E2E `scripts/e2e_c5_relocate.py` (đóng gói, chép exe sang thư mục khác, `--check`, thiếu ffmpeg, zip) | **45/45 pass** |
| Hồi quy C3 (`e2e_c3.py`) / C4 (`e2e_c4.py`) | 24/24 · 33/33 |

#### Chưa kiểm chứng được trên máy phát triển

- **Ghi chú lúc viết**: GitHub Actions chưa chạy thật (tag `v0.6.0` được đẩy sau đó) — workflow chỉ kiểm bằng
  `actionlint` + shellcheck; các bước build được mô phỏng thủ công trên Linux (đóng gói + chạy thử bằng đúng
  script `scripts/package_release.sh`).
- Chưa chạy binary **Windows / macOS thật** (chỉ build Linux x64 tại chỗ); macOS x64 dùng runner `macos-15-intel`.
- GPU thật chưa chạy thử (máy không có GPU) — bảng tham số encoder đối chiếu mã nguồn FFmpeg, E2E dùng encoder giả.
- Binary chưa ký số (SmartScreen/Gatekeeper sẽ cảnh báo lần đầu).

#### Hạn chế đã biết

- Bản Linux cần glibc ≥ 2.39 (build trên Ubuntu 24.04); distro cũ hơn phải build từ source.
- MP3 cố định 320 kbps / 44,1 kHz; watermark/chữ overlay không áp dụng cho MP3.
- ASR phụ đề tự động vẫn là dịch vụ online duy nhất (z.ai) — ngoài ra mọi thứ chạy trên máy.

</details>
<details>
<summary><strong>Bản 0.5.0 — chi tiết (A1 · A2 · A3)</strong></summary>

## Bản 0.5.0 — A1 · A2 · A3

Ba tính năng lớn theo yêu cầu, mỗi tính năng có **unit test + E2E thật** (chạy
server, tạo job qua HTTP, kiểm file output bằng ffprobe).

> Ghi chú minh bạch: commit `2c46e75` (đầu bản 0.5.0) nhắc "A1 tách audio"
> trong thông điệp nhưng mã nguồn lúc đó chưa kèm phần A1. Bản này là nơi A1
> được hiện thực hoá đầy đủ và kiểm chứng — kèm 16 kiểm thức E2E riêng.

#### A1 — Tách âm thanh (MP3)

Preset **"Tách âm thanh (MP3)"** cuối danh sách preset: xuất MP3 từ audio đã
ghép, không kèm video.

- Encode `libmp3lame` **320 kbps, 44,1 kHz, stereo**.
- Áp dụng đúng **âm lượng + fade-out** như bản video (cùng bộ lọc `-af`).
- Chọn **riêng preset này thì không cần upload video** — xuất podcast/audiobook
  từ nhiều file audio nối tiếp không cần video nền.
- Kết hợp với preset video: zip chứa cả `.mp3` + `.mp4`; tên file
  `<Tên sản phẩm>_audio_only.mp3` theo quy tắc đặt tên chung.
- Tải về với `Content-Type: audio/mpeg` đúng chuẩn, tên tiếng Việt giữ nguyên
  dấu qua `filename*` RFC 6266.
- Xem trước tên file (preview) hiện đúng đuôi `.mp3`.

**E2E:** 16/16 pass (`scripts/e2e_a1_audio_only.py`) — job chỉ-audio, mime,
bitrate, 44.1kHz stereo, không stream video, độ dài khớp nguồn, zip phối hợp,
preview tên, chặn job thiếu audio.

#### A2 — Tên sản phẩm

File xuất ra mang đúng tên người dùng nhập (đã có từ commit đầu bản 0.5.0):

- 1 preset → `<tên>.mp4`; nhiều preset → `<tên>_<preset>.mp4` + zip `<tên>.zip`.
- Làm sạch an toàn: NFC, ≤100 ký tự, xoá ký tự cấm Windows/macOS/Linux, né tên
  đặt biệt `CON`/`PRN`/`NUL`…
- Tuỳ chọn **bỏ dấu tiếng Việt**: `Kem chống nắng` → `Kem-chong-nang`.
- Trùng tên trong kho → tự thành ` (2)`, ` (3)` — không bao giờ ghi đè.
- Header tải về `filename` (ASCII fallback) + `filename*` (UTF-8 RFC 6266).

#### A3 — Giới hạn lưu trữ kho video

Kho output không phình to vô hạn:

- Mặc định **5 GB / 200 file**; sửa trong UI (thanh dung lượng) hoặc
  `settings.json`; env `RVM_LIBRARY_MAX_GB` / `RVM_LIBRARY_MAX_FILES` ghi đè.
- Vượt ngưỡng → **tự xoá file cũ nhất** (sau mỗi job + lúc khởi động), không
  đụng file job đang chạy; file đơn lớn hơn giới hạn được giữ lại + cảnh báo.
- **Kiểm tra đĩa trước render**: cần trống `tổng input × 3` — thiếu thì từ chối
  job với số GB còn thiếu (statvfs trên Linux/macOS, API Windows).
- Thanh dung lượng trong UI: cảnh báo màu ≥ 80%, nút **Dọn ngay** xoá về 70%
  có xác nhận.
- API `GET/PUT /api/settings` (validate 1–500 GB / 10–5000 file).

#### Kiểm thử

| Bộ | Kết quả |
| --- | --- |
| `cargo test --release` | **191/191 pass**, 0 warning (thêm 3 unit test A1: resolve preset, args MP3, max duration) |
| E2E A1 (`e2e_a1_audio_only.py`) | **16/16 pass** |
| E2E A2 (`e2e_a2_output_name.py`) | pass (từ commit đầu bản) |
| E2E A3 (`e2e_a3_storage.py`) | pass (từ commit đầu bản) |

#### Thay đổi kỹ thuật

- `presets.rs`: preset `audio_only` + `is_audio_only()`; `RenderTarget` fps=0.
- `ffmpeg.rs`: `build_mp3_args()` — `-vn -map 0:a:0 -c:a libmp3lame -b:a 320k`.
- `jobs.rs`: `render_audio_only()` (1 ffmpeg, tiến độ theo out_time); pipeline
  tách 3 nhóm fixed/originals/audio-only; `has_original` loại A1 khỏi kiểm tra
  kích thước clip.
- `routes.rs`: cho job chỉ-audio không cần video; `mime_for()` theo đuôi file
  cho mọi route tải/xem; preview tên dùng `preset_filename_ext`.
- `naming.rs`: `preset_filename_ext()` (đuôi tuỳ chọn; A1 → `.mp3`).
- `static/index.html`: chip preset "Tách âm thanh (MP3) — MP3 · 320 kbps";
  `canExport()` bỏ yêu cầu video khi chỉ chọn A1; gợi ý "cần thêm" cập nhật.
- `docs/`: 3 screenshot mới (dark/light/mobile) nén JPEG (~100 KB/ảnh, giảm
  ~6 MB so với bản 0.4).

#### Hạn chế đã biết

- MP3 cố định 320 kbps / 44,1 kHz (chưa có tuỳ chọn bitrate).
- Watermark/chữ overlay không áp dụng cho MP3 (không có khung hình).
- ASR phụ đề tự động vẫn là dịch vụ online duy nhất (không đổi từ 0.4).

</details>
<details>
<summary><strong>Bản 0.4 — chi tiết (rà soát mã nguồn + visualizer)</strong></summary>

## Bản 0.4 — Rà soát mã nguồn + Visualizer

Bản này tập trung **kiểm tra lại toàn bộ src**, sửa bug thật (mỗi bug có test
hồi quy), và thêm nhóm tính năng "sóng âm + thanh tiến độ + chất lượng encode".

#### Bug đã sửa (có test hồi quy)

| # | Bug | Sửa |
|---|-----|-----|
| 1 | **Fade-out sai mốc** khi `volume ≠ 100` hoặc khi video bị cắt theo `max_duration_sec` (afade tính trên thời lượng audio gốc) | Tính lại `out_duration = min(max_duration, audio_duration)` rồi mới đặt `afade=t=out:st=…` |
| 2 | **Upload font bị trỏ nhầm sang file text** (chữ đè dùng font hệ thống dù người dùng đã upload font) | `FontChoice::resolve(&uploads)` chọn đúng file font theo thứ tự ưu tiên |
| 3 | **Cỡ phụ đề không theo px thật** (PlayRes ≠ kích thước khung → chữ to/nhẹ sai tỉ lệ) | ASS sinh với `PlayResX/Y = kích thước khung`, `font_size` là px thật; mặc định 52 px @1080 |
| 4 | **Letter-spacing bị "ô vuông" (tofu)** với font thiếu U+200A | Chèn ký tự giãn theo metric thật của font (hair → thin → space; bỏ nếu không có glyph) |
| 5 | **Letter-spacing không giãn khoảng trắng giữa các từ** | `space_out` chèn gap sau mọi ký tự thường, bỏ sau khoảng trắng/XUỐNG DÒNG/ZWJ/variation selector (giữ nguyên emoji ghép) |
| 6 | **Đồ thị lọc chỉ có logo** dựa vào auto-connect của ffmpeg | Gán nhãn tường minh `[v0]`, `[viz]`, `[pbar]`… |
| 7 | **Thoát ngay lúc khởi động** nếu ffmpeg chưa có (sidecar auto-download chưa kịp chạy) | `ffmpeg::ensure_bins()` — resolve + `-version` + hint cài đặt |
| 8 | **UI gửi `fast_mode`/`quality`** mà backend không đọc | Thêm alias serde `fast_mode`, `quality` trên `JobOptions` |
| 9 | **Phụ đề/watermark đè lên visualizer** ở preset có vùng an toàn | Reserve visualizer = `viz + inset` an toàn của preset |
| 10 | **Link GitHub giữ chỗ** (`https://github.com/`) | Trỏ về repo thật `vinhtoday/audio-video-studio` |
| 11 | Comment lỗi ký tự (garbled) trong ffmpeg.rs | Viết lại tiếng Việt chuẩn UTF-8 |

#### Tính năng mới

- **Visualizer sóng âm** (wave/bars/spectrum) chạy theo audio thật, màu + độ
  cao + độ mờ tuỳ chỉnh, đặt trên/dưới/giữa. Sóng vẽ ở 1/5 độ phân giải rồi
  phóng bicubic — dải sáng dày kiểu neon thay vì nét 1 px vô hình.
- **Thanh tiến độ** chạy theo thời lượng audio (E2E: 864 px @0.6 s → 7776 px @5.4 s).
- **Chất lượng encode**: Nhanh (`veryfast`/CRF 26/128k) — Cân bằng (CRF 23/192k)
  — Cao (`slow`/CRF 18/256k).
- **Kịch bản cảnh chữ** (`[00:05-00:20] Nội dung`): backend + unit test sẵn,
  chưa có nút trên UI.
- Khung `FrameCtx` chuẩn hoá mọi tính toán toạ độ theo tỉ lệ 1080.

#### Kiểm chứng

- `cargo test --release`: **156/156 pass** (trong đó 40+ test hồi quy cho các bug trên).
- E2E render thật qua HTTP (preset TikTok 1080×1920, video 6 s + audio sine):
  **15/15 PASS** — text overlay, phụ đề đúng vị trí, thanh tiến độ, fade-out
  RMS 0.084 → 0.0090, visualizer sóng ≈ 2.940–4.076 px màu neon trong vùng đo
  (trước bản sửa: 0 px).

#### Chưa làm (hậu bị cho bản 0.5)

- Chuẩn hoá âm lượng loudnorm 2-pass; ảnh bìa + Ken Burns (đã có hàm
  `cover_fit_filters`, chưa nối vào pipeline); chia phần tại đoạn im lặng.
- CORS đang permissive → nên kiểm tra Origin; giới hạn job song song;
  SIGTERM; `spawn_blocking` cho các gọi fs đồng bộ; zip > 4 GB guard.
- UI: nút kịch bản cảnh chữ, kéo-thả, tiến độ upload, khôi phục job sau reload,
  xem trước vùng an toàn; bars/spectrum chưa render thử thật.

</details>
<details>
<summary><strong>Bản 0.3 — chi tiết (thư viện mẫu chữ)</strong></summary>

## Bản 0.3 (24/11) — Thư viện mẫu chữ

- **🎨 12 mẫu chữ chuyên nghiệp — bấm là áp dụng**: Cổ điển · Tin nóng · Neon · Karaoke · Podcast · Chat radio · Thể thao · Retro 3D · Trích dẫn · Tối giản · Cảnh báo · Đêm muộn. Gallery trực quan ngay đầu tab Chữ overlay, xem trước cập nhật tức thì.
- **Nền chữ (box)**: màu tuỳ chọn + độ đục 10–100% + đệm 4–48px — chính là kiểu banner tin nóng.
- **Bóng đổ**: độ lệch 1–12px, màu tuỳ chọn.
- **Độ rộng ký tự (letter-spacing)**: giãn chữ kiểu TIN NÓNG / ticker, 0–16px.
- **VIẾT HOA** toàn bộ nội dung 1 checkbox.
- **Lớp accent 2 màu (3D/neon)**: lớp chữ màu thứ 2 lệch dưới lớp chính — hiệu ứng Neon cyan, Retro hồng.
- **Xem trước CSS đồng bộ 100%**: viền, nền, bóng, spacing, HOA, accent đều hiện đúng trong khung preview trước khi render.
- Responsive: gallery tự 2 cột trên mobile 375px, không tràn ngang.
- Kiểm chứng: **101 unit test** (7 test mới cho style) + E2E render thật verify pixel (accent cyan + box đỏ đều hiện trong frame output).

</details>
<details>
<summary><strong>Bản 0.2 — chi tiết</strong></summary>

## Bản 0.2 (24/11) — Cắt đúng giới hạn nền tảng

- **Cắt đúng giới hạn thời lượng nền tảng**: `max_duration_sec` của preset (TikTok 3:00, Instagram 1:30, X 2:20, Kênh riêng 1:00) giờ được áp dụng ở pass cuối — bản xuất dài đúng chuẩn, fade-out tính lại để kết thúc tại điểm cắt. Trước đây video xuất dài bằng audio, dễ bị nền tảng từ chối.
- **UI cảnh báo trước khi render**: chọn preset có giới hạn mà audio dài hơn → hiện ngay "bản xuất sẽ được cắt còn 3:00 (đúng chuẩn nền tảng)".
- **API nhận cả 2 dạng options**: dạng flat (`volume`, `fade_out`, `fast_mode` ở gốc — UI hiện tại) và dạng lồng (`"audio": {...}` — tiện client ngoài). Trước đây dạng lồng bị bỏ qua im lặng.
- **Validate âm lượng & fade sớm**: `volume` ngoài 0–200% hay `fade_out` ngoài 0–5s trả HTTP 400 ngay, không còn mặc định ngầm.
- **Whitelist hiệu ứng chuyển cảnh**: 18 transition xfade an toàn mọi bản ffmpeg 5/6/7; tên lạ bị chặn 400 kèm danh sách gợi ý thay vì để ffmpeg lỗi mơ hồ giữa chừng.

</details>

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
- **Version** 0.6.0 (`Cargo.toml` + Cargo.lock), README: tải bản chạy sẵn, cài ffmpeg theo hệ điều hành, bảng biến môi trường, khắc phục sự cố, quy trình phát hành.

Test: `cargo test --release` (351 pass, 0 warning; 13 unit test C5: hướng dẫn theo OS, thông báo thiếu ffmpeg, thư mục `bin/`, `which_in_path`, tìm file cấu hình, cờ CLI, `VideoEncoder::display`) · `cargo clippy --all-targets -- -D warnings` sạch · `actionlint` + shellcheck trên 2 workflow · `python3 scripts/e2e_c5_relocate.py` (45/45) · hồi quy C3 (24/24) và C4 (33/33).
