# 🎧 Radio Video Studio

**Ghép audio radio vào video và xuất đồng loạt cho mọi nền tảng — TikTok, Reels, YouTube Shorts, Facebook, Instagram, Threads, X — chỉ bằng 1 cú bấm.**

[![CI](https://github.com/vinhtoday/audio-video-studio/actions/workflows/ci.yml/badge.svg)](https://github.com/vinhtoday/audio-video-studio/actions/workflows/ci.yml)
[![Release](https://img.shields.io/badge/release-0.10.0-6366f1)](https://github.com/vinhtoday/audio-video-studio/releases)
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
| 📦 **Lô dự án, tiếp tục & an toàn dữ liệu** | Chọn nhiều dự án → xuất lần lượt, theo dõi tiến độ trực tiếp trên thẻ **Lô dự án** (huỷ cả lô, **Tiếp tục** phần chưa xong kể cả sau khi app tắt); CLI `batch --resume` chỉ render lại phần thiếu/hỏng; lưu dự án **không bao giờ mất bộ cũ** khi hết đĩa / lỗi ghi giữa chừng; audio ghép qua **FLAC trung gian** để chỉ nén AAC một lần; xuất hàng trăm phần không phình RAM / số file mở, kho là hard-link nên không chiếm đĩa hai lần. |
| 👀 **Xem trước trực tiếp** | Khung đúng tỉ lệ preset + safe-zone + chữ + watermark render bằng CSS ngay trong app, chưa cần ffmpeg. |
| 📼 **Kho video** | Section cuối trang, tự nạp sau mỗi lần xuất: xem trực tiếp (stream hỗ trợ Range/seek), tải xuống, xoá. |
| 🗄️ **Giới hạn lưu trữ** (A3) | Kho video mặc định **5 GB / 200 file** (sửa trong UI hoặc `settings.json`; env `RVM_LIBRARY_MAX_GB`, `RVM_LIBRARY_MAX_FILES` ghi đè). Vượt ngưỡng → tự xoá file **cũ nhất** (sau mỗi job + lúc khởi động), không bao giờ đụng file job đang chạy; file đơn lớn hơn giới hạn được giữ lại + cảnh báo. Thanh dung lượng cảnh báo màu khi ≥ 80%; nút **Dọn ngay** xoá về 70% có xác nhận. Trước khi render, kiểm tra đĩa còn `tổng input × 3` — thiếu chỗ thì từ chối job với số GB còn/cần (statvfs / Windows API). |
| 🏷️ **Tên sản phẩm** (A2) | Nhập tên ở bước Xuất → file tải về mang đúng tên đó: 1 preset `<tên>.mp4`, nhiều preset `<tên>_<preset>.mp4` + zip `<tên>.zip`. Làm sạch an toàn (NFC, ≤100 ký tự, xoá ký tự cấm, né tên Windows như `CON`); tuỳ chọn **bỏ dấu tiếng Việt** (`Kem chống nắng` → `Kem-chong-nang`). Trùng tên trong kho tự thành ` (2)`, ` (3)` — không bao giờ ghi đè. Header tải về dùng `filename` + `filename*` RFC 6266 nên trình duyệt hiện đúng dấu tiếng Việt. |
| 🧠 **Cơ bản / Nâng cao** | Mặc định mở ở chế độ **Cơ bản**: chỉ còn ~11 ô (nguồn, 4 nền tảng hay dùng, hiệu ứng âm thanh, tên sản phẩm, xuất) — mọi quyết định kỹ thuật app tự chọn theo quy tắc (khung theo tỷ lệ nguồn, chia phần khi vượt giới hạn nền tảng, chuẩn hoá âm lượng −14 LUFS, ducking khi có nhạc nền, fade/crossfade, chất lượng Cân bằng) và liệt kê trong thẻ **Tóm tắt tự động** cạnh nút Xuất: mỗi dòng có nút **Đổi** nhảy thẳng tới ô tương ứng ở Nâng cao, **Tự động** trả về chế độ tự. Bật **Nâng cao** mở lại đủ 106 ô như bản cũ (gom nhóm thu gọn được); ô bị ẩn vẫn gửi giá trị mặc định lên server — **không đổi API**. Cài đặt phiên bản 2 tự nâng cấp từ bản cũ. |
| 🌗 **Giao diện** | Dark/Light theo hệ điều hành, responsive từ 375px, tiếng Việt, **1 luồng tuyến tính 5 bước** (Nguồn → Nền tảng → Xem trước → Tuỳ chọn → Xuất) + kho video ở cuối — chỉ đúng 1 nút Xuất trên toàn trang. |
| ✨ **Giao diện v3 “On Air”** | Thiết kế lại theo **UI/UX Pro Max** (Dark Mode OLED + "cinema dark & play red"): nền gần đen, **một accent đỏ-rose cho hành động chính**, teal cho tín hiệu/trạng thái, hổ phách cho cảnh báo; chữ **Be Vietnam Pro** (đủ tiếng Việt, nhúng trong binary) + **JetBrains Mono** cho số/thời lượng; **icon SVG** thay mọi emoji; favicon + `theme-color`; viền tóc + highlight trên thẻ, tương phản chữ ≥ 4.5:1 ở cả hai theme. Giữ: nền aurora trôi, card thuỷ tinh viền gradient, nút Xuất có viền sáng quay + ripple, nhóm pill có **con trỏ trượt**, **checkbox → công tắc**, thanh kéo phát sáng, vùng thả file viền gradient, chip preset viền gradient, toast thuỷ tinh có thanh thời gian (dừng khi rê chuột), modal nảy vào. JS thêm: theo dõi **3 bước ở hero** (tick khi xong), nghe thử audio ngay trong thẻ (mini player), nút **về đầu trang**, tooltip, phím tắt **Ctrl/⌘ + Enter** để xuất, nút Xuất chuyển **đang chạy → xong** kèm pháo giấy, đếm ký tự tên sản phẩm, card hiện dần khi cuộn. Mọi hiệu ứng tắt khi hệ chọn giảm chuyển động; theme sáng/tối đều được chỉnh riêng. |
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
- Lưu dự án gặp hết đĩa / app bị tắt giữa chừng → luôn mở được bộ cũ **hoặc** bộ mới đầy đủ, không bao giờ mất file; file thừa tự dọn.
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

Cài từng bước trên Windows (SmartScreen, đối chiếu `SHA256SUMS.txt`, `winget`/`choco`, kiểm tra `--check`) và trên macOS/Linux: xem [SETUP.md](SETUP.md) — mục 2 và mục 3.

Kiểm tra máy đã sẵn sàng chưa (không tạo thư mục, không mở trình duyệt, thoát ngay):

```bash
./radio-video-merger --check      # phiên bản, ffmpeg/ffprobe, encoder, preset, thư mục dữ liệu, cổng…
./radio-video-merger --version    # chỉ in phiên bản
```

```text
Radio Video Studio 0.10.0 — kiểm tra cài đặt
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

### Xuất nhiều dự án bằng CLI

Dùng `batch` để xuất nhiều tập đã lưu thành `project.json`. Mỗi dự án tự tìm media theo thư mục chứa JSON. Chạy thử trước để phát hiện file thiếu, stream sai loại, trim hoặc preset không hợp lệ.

```bash
./radio-video-merger batch tap-01/project.json tap-02/project.json --dry-run
./radio-video-merger batch tap-01/project.json tap-02/project.json --out ban-xuat --json
```

Trên Windows dùng `./radio-video-merger.exe`. Đặt đường dẫn có khoảng trắng trong dấu nháy kép.

- Lệnh xuất thật cần `--out` chung cho cả lô. Thư mục này thay thế `outputs` của từng dự án. Ảnh bìa, caption và ghi công giữ cùng tên với media. Khi trùng, cả bộ nhận hậu tố ` (2)`, ` (3)`… File có sẵn được giữ nguyên.
- `--dry-run` kiểm tra đầu vào, đếm biến thể và preset **trước khi chia phần**. Lệnh không ghi output, không thử render toàn bộ và không dự báo đủ chỗ đĩa. Khi xuất thật, mỗi dự án kiểm tra đĩa trước khi vào hàng đợi.
- Các dự án chạy lần lượt, dùng chung kết quả dò encoder. Trong từng dự án, số job và phần chạy song song vẫn theo `RVM_MAX_JOBS` và `RVM_PART_PARALLEL`. Không mở server, không ghi kho video.
- Mặc định gặp lỗi vẫn sang dự án tiếp theo. Thêm `--fail-fast` để dừng sau dự án lỗi đầu tiên. `Ctrl+C` dừng cả lô, giữ các file đã xuất. `--preset audio_only` ghi đè danh sách preset cho **mọi** dự án. Bỏ cờ này để giữ thiết lập từng tập.
- `--json` ghi từng sự kiện trên một dòng stdout. Mỗi dự án bắt đầu bằng `project_start` có `project`, `resume` và `index` từ 1. Sự kiện `progress`, `output`, `done`, `error` hoặc `plan` (chạy thử) mang cùng `index`. `project_end` ghi `exit_code`, số file media `outputs` và `reused` (số phần của lần trước được giữ lại). Sự kiện của cả lô mang `index` 0: `disk_plan` (ước lượng chỗ cần: `output_bytes` là file đích của mọi dự án còn phải xuất, `temp_bytes` là file tạm lớn nhất của một dự án, `short` khi đĩa trống không đủ) và `disk_warning` khi có thể không đủ chỗ. Dòng cuối `batch_end` có `total`, `succeeded`, `failed`, `skipped`, `outputs`, `reused`, `dry_run`, `resume` và `exit_code`. `outputs` đếm MP3/MP4 mới xuất, kể cả file thành công trong dự án lỗi một phần.
- Mã thoát chung ưu tiên `130` khi ngắt, `2` khi lỗi render hoặc lưu file, `1` khi đầu vào sai, `0` khi tất cả thành công. Lệnh `render` một dự án vẫn dùng định dạng sự kiện cũ.
- `--resume` tiếp tục một lô trong cùng `--out` sau khi tắt máy, mất điện hoặc Ctrl+C. Mỗi lần xuất thật ghi trạng thái lô vào `<out>/.rvm-batch.json` ngay sau mỗi file hoàn tất (ghi nguyên vẹn: file tạm rồi đổi tên). Lần `--resume` kiểm từng phần đã xuất (còn trên đĩa, đúng số byte, ffprobe đọc được, đủ stream, thời lượng khớp) rồi **chỉ render lại phần thiếu, hỏng hoặc lỗi**; dự án đã xong toàn bộ được bỏ qua mà không cần render. Đầu vào (audio, video, nhạc nền, phụ đề, logo, font, ảnh thẻ), `--preset` hoặc `project.json` đổi là dự án đó render lại từ đầu. Phần render lại nhận lại đúng tên cũ (file ghi dở và ảnh bìa/caption cũ của phần đó được dọn); bản của lần chạy trước với input khác vẫn nằm trong `--out`.
- Chạy lại **không** có `--resume` là lô mới: mọi dự án render lại, file trùng tên nhận hậu tố ` (2)` như trên.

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

Biến dùng nhiều nhất (đặt trước lệnh chạy, vd `RVM_PORT=8080 ./radio-video-merger`):

| Biến | Mặc định | Ý nghĩa |
| --- | --- | --- |
| `RVM_PORT` · `RVM_HOST` | `3000` · `127.0.0.1` | Cổng nghe và địa chỉ bind (`0.0.0.0` = mở cho máy khác trong LAN). |
| `RVM_DATA_DIR` | thư mục chứa file chạy | Nơi đặt `settings.json`, `library/`, `workspace/`, `templates/`, `projects/`, cache. |
| `RVM_NO_OPEN` | tắt | `=1` → không tự mở trình duyệt (server, CI, docker). |
| `RVM_API_TOKEN` · `RVM_CORS_ORIGINS` | tắt | Bật bảo mật API + cho phép origin khác gọi (xem mục [API](#-api)). |
| `RVM_MAX_JOBS` · `RVM_PART_PARALLEL` | `1` · `max(1, ncpu/4)` ≤ 4 | Số job chạy cùng lúc; số phần render song song trong 1 job. |

Bảng đầy đủ mọi biến (giới hạn kho, trần upload, đường dẫn ffmpeg/whisper riêng, kho dự án, bộ lọc log…) nằm trong [SETUP.md](SETUP.md), mục 4.2.

### Thư mục dữ liệu

`settings.json`, `library/` (kho video đã xuất), `workspace/` (job đang chạy), `templates/`, `projects/` và cache nằm trong **thư mục chứa file exe**; đổi bằng `RVM_DATA_DIR`. Frontend nhúng thẳng vào binary (bảng tài nguyên `src/assets.rs`) — 1 file chạy được, không cần thư mục `static/` cạnh file chạy. Chi tiết (sơ đồ thư mục, quy tắc tương thích ngược, `presets_config.json`): [SETUP.md](SETUP.md), mục 4.3.

### Khắc phục sự cố

3 lỗi gặp nhiều nhất — bảng đầy đủ (15 dòng) trong [SETUP.md](SETUP.md), mục 8:

- **Nhấp đúp rồi cửa sổ đóng ngay** — thường thiếu ffmpeg: chạy `./radio-video-merger --check` trong terminal, xem `error.log` cạnh file chạy.
- **Báo `THIẾU CÔNG CỤ: ffmpeg` dù đã cài** — terminal cũ chưa có PATH mới; mở terminal mới, hoặc chỉ đường dẫn bằng `RVM_FFMPEG_PATH` + `RVM_FFPROBE_PATH`.
- **Cổng 3000 đã bị chiếm** — chạy `RVM_PORT=3001 ./radio-video-merger`.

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
thay) trước khi xuất — xem mục [API](#-api) — 6.7.

## 🧩 Kiến trúc & pipeline

```
audio   →  [0] (có trim hoặc >1 file) atrim/asetpts + fade-in/out tại điểm trim từng file → nối (concat) → từ đây mọi tính toán độ dài dùng độ dài SAU trim
clips   →  [1] chuẩn hoá từng clip (áp rotation, W×H, fps, yuv420p, -an)
       →  [2] ghép: concat (-c copy)  hoặc  chuỗi xfade (re-encode)          = C (dài D)
       →  [3] dựng OverlaySpec theo FrameCtx preset (subtitles → drawtext → wm text → logo)
       →  [3b] cần lặp (D < audio) → dựng đơn vị lặp U = xfade(C[f:D], C[0:f]) dài D − f   (B4)
       →  [4] -stream_loop -1 (U hoặc C) + audio radio + volume/fade + -t <audio_dur> + burn overlay (SAU khi lặp)
```

**Chuỗi audio** (giảm số lần nén AAC): ghép/trim audio → file **trung gian không nén mất mát** (`audio_intermediate`: `flac` mặc định | `wav` | `aac`) → mix (nếu có nhạc nền) → **một lần** nén AAC/MP3 cuối. Mở `audio_intermediate: "flac"` trong UI (Nâng cao → Hiệu ứng, chất lượng…) hoặc trong `options`; `aac` giữ hành vi cũ (nén lại mỗi khâu). Thí nghiệm `scripts/e2e_audio_intermediate.py` (chương trình tổng hợp 2 phút, so với bản ghép WAV lý tưởng): xem bảng ở mục *Kiểm thử*.

| File / thư mục | Trách nhiệm |
| --- | --- |
| `src/main.rs` | Khởi động, bind cổng, graceful shutdown (kill ffmpeg, dọn workspace). |
| `src/cli.rs`, `src/cli/batch.rs`, `src/cli/state.rs` | `render`, `validate` và `batch` dùng chung đường kiểm tra và lập kế hoạch xuất với API; `state.rs` = trạng thái bền vững của lô CLI (`.rvm-batch.json`) cho `--resume`. |
| `src/jobs/` | Job cha → job con: `model.rs` (schema + validate), `prepare.rs` (ghép/trim/ASR/chia), `run.rs` (chạy + resume), `queue.rs` (hàng đợi, tiến độ, huỷ), `filters.rs` (lệnh render từng preset), `post.rs` (zip + lưu kho), `cleanup.rs`, `srt.rs`, `manifest.rs` (`parts.json`). |
| `src/routes/` | HTTP API: `jobs.rs`, `staging.rs` (nhận multipart + tạo job), `validate.rs`, `library.rs`, `settings.rs`, `misc.rs`, `projects.rs`, `templates.rs`, `asr.rs`, `project_inputs.rs` (lưu dự án an toàn), `batches.rs` (lô dự án). |
| `src/batch.rs` | Kho lô dự án: `batches.json`, trạng thái trực tiếp tính từ job, đánh dấu `interrupted` sau khi mở lại app. |
| `src/ffmpeg/` | `args.rs` (lệnh ffmpeg thuần), `audio.rs`, `probe.rs`, `progress.rs`, `sidecar.rs` (tự tải ffmpeg + chạy), `video.rs`. |
| `src/split.rs` | Chia phần (B2/K3): kế hoạch phần, dò điểm im lặng (`silencedetect`), cache theo hash nội dung. |
| `src/renderstats.rs` | Đo tốc độ render, ước tính số phần/dung lượng/thời gian (tách đĩa tạm / output), kiểm đĩa trống (hệ số an toàn 3, chỉ 2 khi kho lưu được bằng hard-link), phép đo nhanh 3 s. |
| `src/zipwriter.rs` | Zip "stored" tự viết: stream từ đĩa 64 KiB, CRC32, ZIP64. |
| `src/presets.rs` | 12 preset builtin (kèm tier giới hạn + mức khuyến nghị) + override/thêm từ `presets_config.json`. |
| `src/storage.rs` | Kho video, giới hạn dung lượng/số file, dọn cũ nhất, `settings.json`. |
| `src/textover/` | drawtext / subtitles / watermark — biên filter, escape an toàn, safe-zone, font. |
| `src/project/` | `project.json`, kho dự án, validate, CLI render. |
| `static/index.html` | Khung HTML của UI (chỉ markup — không còn CSS/JS nội tuyến). |
| `static/css/` | 4 file CSS nối tiếp đúng thứ tự gốc (base → layout → components → theme) + `auto.css`. |
| `static/fonts/` · `static/favicon.svg` | Be Vietnam Pro 400/600/700/800 (latin + vietnamese) + JetBrains Mono 400–700 — OFL-1.1 (kèm file giấy phép), nhúng binary ~196 KB, không gọi mạng ngoài khi chạy; favicon SVG. |
| `static/js/` | 27 module ES (api, ui, state, presets, split, clips, trim, preview, mix, templates, export, projects, queue, batch (Lô dự án), overlay, post, fonts, library, main, ux…); nhúng qua bảng tài nguyên trong binary, phục vụ ở `/static/…`. |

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

**Nguyên tắc:** mỗi module sản phẩm ≤ 800 dòng; test đặt cạnh module (`*_tests.rs`) hoặc trong module nếu ngắn; API public của module giữ nguyên để `main.rs` và các route không phải đổi; không đổi tên trường JSON, đường dẫn API, hay thứ tự tham số ffmpeg — test golden `tests/golden/*.json` (449 vector) và OpenAPI `docs/openapi.json` chốt hành vi trước/sau.

</details>

Ví dụ filter `pad` cho TikTok 1080×1920:

```
[0:v]scale=w='min(1080,iw*1920/ih)':h='min(1920,ih*1080/iw)':
force_original_aspect_ratio=decrease:force_divisible_by=2,
pad=1080:1920:(ow-iw)/2:(oh-ih)/2:color=black[v]
```

## 🔌 API

Engine (Radio Video Studio) là một server HTTP duy nhất; mọi tính năng của giao diện đều đi qua các route `/api/*` dưới đây, nên một ứng dụng khác — trình dựng chạy ở `localhost:5173`, script, cron — có thể điều khiển engine y như người dùng bấm trong UI.

- **Base URL mặc định:** `http://127.0.0.1:3000` (đổi bằng `RVM_PORT` / `RVM_HOST`).
- **Dữ liệu:** JSON cho mọi phản hồi và mọi lỗi. Body của `POST /api/jobs`, `POST /api/preview`, template và dự án là `multipart/form-data`.
- **Bản mô tả dành cho máy đọc:** `GET /api/openapi.json` (OpenAPI 3.0), nhúng thẳng vào binary và có unit test khớp từng route của server với tài liệu. Mục này là bản đọc dành cho người, kèm lệnh `curl` chạy được cho từng nhóm.

Các ví dụ dùng hai biến shell, đặt một lần lúc đầu phiên làm việc:

```bash
BASE=http://127.0.0.1:3000
RVM_TOKEN='<giá trị đã đặt cho RVM_API_TOKEN>'   # chỉ cần khi server bật token
JOB_ID='<job_id trả về bởi POST /api/jobs>'
```

### 1. Bật điều khiển từ ứng dụng khác (mặc định tắt)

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

### 2. Xác thực bằng token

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

### 3. CORS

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

### 4. Mẫu lỗi chung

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

### 5. Khám phá engine

Gọi các route này trước khi gửi job để biết engine có đang chạy, phiên bản nào, hỗ trợ gì và giới hạn bao nhiêu.

| Method | Endpoint | Trả về |
| --- | --- | --- |
| `GET` | `/api/health` | `{ok, version, ffmpeg, encoders[], queue:{running, queued, max_parallel}}` — không cần token. |
| `GET` | `/api/version` | `{name, version}`. |
| `GET` | `/api/capabilities` | Preset, chế độ ghép, các tuỳ chọn được hỗ trợ và mọi giới hạn (mục 12). |
| `GET` | `/api/openapi.json` | Tài liệu OpenAPI 3.0 của chính API này. |

```bash
curl -s $BASE/api/health
# {"ok":true,"version":"0.10.0","ffmpeg":true,"encoders":["libx264"],"queue":{"running":0,"queued":0,"max_parallel":1}}

curl -s -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/version
# {"name":"Radio Video Studio","version":"0.10.0"}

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

### 6. Tạo job và đọc kết quả

#### 6.1 `POST /api/jobs` — tạo job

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

Các khoá âm thanh nhận cả hai dạng: phẳng ở gốc (`volume`, `fade_out`, `fast_mode`, `quality` — dạng giao diện gửi lên, như ví dụ trên) hoặc lồng trong `audio: {volume, fade_out, fast_mode, quality, encoder, audio_intermediate}`; nếu gửi cả hai thì dạng lồng thắng. Khi engine trả `options` trở lại (chi tiết dự án, template) thì luôn ở dạng lồng `audio`. Các khoá còn lại (`fit_mode`, `text`, `subtitle`, `watermark`, `split`, `mix`, `audio_trim`, `output_name`, `output_pattern`…) đúng như giao diện gửi lên; schema nằm trong `GET /api/openapi.json` (`components.schemas.JobUpload`), danh sách preset và encoder nhận được lấy từ `GET /api/capabilities`.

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

#### 6.2 `GET /api/jobs/{id}` — trạng thái (poll)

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

#### 6.3 `GET /api/jobs/{id}/events` — Server-Sent Events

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

#### 6.4 `callback_url` — thông báo khi job kết thúc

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

#### 6.5 Tải và phát file output

```bash
# Zip mọi output (hoặc file duy nhất khi chỉ có 1 file). -OJ lấy tên file từ Content-Disposition.
curl -s -OJ -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/jobs/$JOB_ID/download
# Một file theo khoá preset của job con (`key` trong children[]).
curl -s -OJ -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/jobs/$JOB_ID/download/tiktok_9x16
# Phát inline, hỗ trợ Range (seek được).
curl -s -o /dev/null -D - -H "Authorization: Bearer $RVM_TOKEN" -H "Range: bytes=0-1023" $BASE/api/jobs/$JOB_ID/stream/tiktok_9x16
```

Header `Content-Disposition` có cả `filename` (ASCII) và `filename*` (UTF-8, giữ dấu tiếng Việt); CORS đã phơi bày header này cho JavaScript (mục 3). Tên file thật nằm trong `children[].filename` của trạng thái job. Nếu chưa có file nào để tải, route trả `404`.

#### 6.6 Huỷ, thử lại, xoá job

```bash
curl -s -X POST   -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/jobs/$JOB_ID/cancel   # {"cancelled":true}
curl -s -X POST   -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/jobs/$JOB_ID/retry    # {"job_id":"…"}
curl -s -X DELETE -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/jobs/$JOB_ID           # {"deleted":true}
```

- `cancel`: huỷ job đang chờ hoặc đang chạy (kill mọi ffmpeg con). Job đã kết thúc trả `{"cancelled": false, "note": "…"}`.
- `retry`: chạy lại job **đang lỗi** bằng đúng input đã upload; không thử lại được thì `404`.
- `DELETE`: dừng ffmpeg nếu còn và xoá thư mục tạm của job. File đã vào kho video không bị xoá.

#### 6.7 `POST /api/asr` — nhận dạng giọng nói thành phụ đề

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

#### 6.8 Tệp đi kèm khi xuất: ảnh bìa, caption, ghi công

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

### 7. Hàng đợi

```bash
curl -s -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/queue
# {"jobs":[ …mỗi phần tử đúng dạng của GET /api/jobs/{id}… ], "max_jobs":1}

curl -s -X POST -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/queue/cancel-all
# {"cancelled":2}
```

`GET /api/queue` trả mọi job, mới nhất trước, cùng `max_jobs` — số job chạy cùng lúc (`RVM_MAX_JOBS`, mặc định 1, tối đa 4). `POST /api/queue/cancel-all` huỷ mọi job đang chờ và đang chạy, trả số job đã huỷ.

### 8. Bản xem thử và các tiện ích

#### 8.1 `POST /api/preview` — bản xem thử 10 giây

```bash
curl -s -X POST $BASE/api/preview \
  -H "Authorization: Bearer $RVM_TOKEN" \
  -F "videos=@clip1.mp4" -F "audio=@radio.mp3" \
  -F 'options={"presets":[{"id":"tiktok_9x16"}]}' \
  -F "preset=tiktok_9x16" -F "start_sec=12"
# {"job_id":"…","preset":"tiktok_9x16","start_sec":12,"seconds":10}
```

Các field giống `POST /api/jobs`, thêm `preset` (id của một preset có trong `options.presets`, chọn preset nào được dựng bản xem thử) và `start_sec` (thời điểm bắt đầu trong audio, mặc định 0). Từ 0.9.2: `"options": {"…", "preview": {"part": 2}}` đặt cửa sổ vào **đầu phần chia thứ N** theo đúng kế hoạch chia của bản xuất (đúng điểm tay/im lặng), video nền dịch đúng pha và nhạc nền đúng pha tại điểm đó — `start_sec` bị bỏ qua khi có `part`; phần không tồn tại → job lỗi với thông báo rõ. Kết quả đọc như một job thường (`GET /api/jobs/{id}` hoặc SSE); file phát qua `/api/jobs/{id}/stream/{preset}`. Bản xem thử không vào kho video.

#### 8.2 `POST /api/audio-silence` — dò đoạn im lặng

```bash
curl -s -X POST $BASE/api/audio-silence \
  -H "Authorization: Bearer $RVM_TOKEN" -F "audio=@radio.mp3"
# {"duration":3721.4,"silences":[[0.0,0.8],[3717.9,3721.4]],"start":0.8,"end":3717.9}
```

`silences` là các đoạn im lặng `[bắt đầu, kết thúc]` tính bằng giây; `start`/`end` là đoạn nên giữ sau khi bỏ im lặng đầu/cuối (bằng `0` và `duration` nếu không cần cắt).

#### 8.3 `POST /api/split-preview` — xem trước điểm chia phần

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

#### 8.4 `POST /api/output-names` — xem trước tên file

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

### 9. Dự án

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

Lưu dự án an toàn trước lỗi đĩa: bước lưu chuyển file mới vào `media/` với tên **không đè file cũ** (`bgm.mp3` đang có → `bgm-2.mp3`, `part_image_2-2.png`…), ghi `project.json` (file tạm + fsync + đổi tên) rồi mới xoá file cũ. Hết đĩa hay file bị khoá ở giữa → lăn ngược, dự án giữ nguyên bộ cũ (`507 disk_full` khi hết chỗ). Bị tắt đột ngột: luôn mở được bộ cũ hoặc bộ mới đầy đủ; file thừa được dọn ở lần lưu sau hoặc lúc khởi động. `files[]` của chi tiết dự án có thêm vai trò `part_title_image` (ảnh thẻ dùng chung) và `part_images` (`index` = số phần) để mở lại dự án nạp đủ ảnh thẻ.

#### Lô dự án (Batch Dashboard)

Chọn nhiều dự án rồi render lần lượt qua hàng đợi có sẵn (`RVM_MAX_JOBS`); theo dõi tiến độ trực tiếp, huỷ cả lô, tiếp tục các dự án chưa xong kể cả sau khi app bị tắt. Trạng thái lô nằm trong `<thư mục dữ liệu>/batches.json` (tối đa 50 lô).

```bash
# Tạo lô từ các slug đã chọn (theo thứ tự); `presets` tuỳ chọn ghi đè preset của mọi dự án.
curl -s -X POST $BASE/api/batches -H "Authorization: Bearer $RVM_TOKEN" -H "Content-Type: application/json" \
  -d '{"slugs":["tap-01","tap-02"]}'
# → 201: {"id":"3f9c…","created_at":"…","presets":null,"projects":[{"slug":"tap-01","name":"Tập 1","job_ids":["…"],
#          "status":"queued","progress":0,"done_count":0,"total_count":2,"error":null},…],
#         "total":2,"done":0,"failed":0,"cancelled":0,"interrupted":0,"queued":2,"running":0,"progress":0}

# Trạng thái trực tiếp (poll mỗi ~1,5 s khi còn job chạy/chờ) — dashboard dùng cái này.
curl -s -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/batches/$BATCH_ID
# Danh sách lô, mới nhất trước, kèm số theo trạng thái.
curl -s -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/batches
# Huỷ mọi job đang chạy / đang chờ của lô.
curl -s -X POST -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/batches/$BATCH_ID/cancel
# Xếp hàng lại mọi dự án chưa xong (bị gián đoạn vì app tắt, lỗi, đã huỷ); dự án done không bị đụng.
curl -s -X POST -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/batches/$BATCH_ID/resume
# Xoá lô khỏi danh sách (409 khi lô còn job đang chạy/chờ).
curl -s -X DELETE -H "Authorization: Bearer $RVM_TOKEN" $BASE/api/batches/$BATCH_ID
```

`status` của một dự án trong lô: `queued` · `running` · `done` · `error` (kèm `error`) · `cancelled` · `interrupted` (job của lần chạy trước không còn vì app khởi động lại — bấm resume để xếp lại). Slug không có hoặc dự án thiếu file → `400` và không tạo lô; lỗi khi xếp hàng (đĩa, giới hạn kho, preset lạ) được ghi vào dự án tương ứng, dự án khác vẫn chạy. Tiếp tục **từng phần** của một job chia phần trong cùng một phiên chạy vẫn dùng `POST /api/jobs/{id}/resume`; resume của lô xếp lại cả dự án.

### 10. Template kênh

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

### 11. Kho video và cài đặt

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

#### K2 — giới hạn nền tảng theo cấu hình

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

### 12. Giới hạn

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

### 13. Gọi từ JavaScript trong trình duyệt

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

### 14. Toàn bộ endpoint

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
| `GET` | `/api/batches` | Danh sách lô dự án (mới nhất trước) kèm tóm tắt. |
| `POST` | `/api/batches` | Tạo lô: render nhiều dự án lần lượt qua hàng đợi. |
| `GET` | `/api/batches/{id}` | Trạng thái trực tiếp của lô (tiến độ từng dự án). |
| `DELETE` | `/api/batches/{id}` | Xoá lô khỏi danh sách (409 khi còn job chạy/chờ). |
| `POST` | `/api/batches/{id}/cancel` | Huỷ mọi job đang chạy / đang chờ của lô. |
| `POST` | `/api/batches/{id}/resume` | Xếp hàng lại mọi dự án chưa xong của lô. |

`fit_mode`: `cover|pad|blur` · `position` chữ: `top|middle|bottom` · watermark: `top_left|top_right|bottom_left|bottom_right|center` · `font.kind`: `default|system|upload`. Mọi lỗi API trả JSON `{error: {code, message}}` với `code` ổn định (`bad_request`, `unauthorized`, `not_found`, `conflict`, `disk_full`, …).

## 🧪 Kiểm thử

```bash
cargo test --release   # 559 test (558 pass, 1 ignored; 0 warning)
cargo clippy --all-targets -- -D warnings   # CI: mọi cảnh báo = lỗi
```

Phạm vi: filter args từng preset × fit mode, offset xfade cộng dồn, escape hex↔ASS, drawtext/subtitles/watermark 5 vị trí + safe-zone + moving `mod(t/N,4)`, logo graph, zip CRC32, preset override, rotation 90/180/270, JSON brace-matching, cắt theo `max_duration_sec` (kể cả tính lại fade-out), **đơn vị lặp crossfade** (offset đúng với D và f khác nhau, f làm tròn theo khung, chuỗi quá ngắn → tắt/giảm), **trim audio** (chuỗi `atrim`/`asetpts`/fade đúng, độ dài sau trim, nhiều file trim khác nhau, 400 rõ ràng).

Bộ E2E encode thật (`scripts/`): input xoay metadata, VFR, 4K, MKV/WebM/MOV, file giả đuôi, SRT lệch, logo JPG, 7 preset song song, ASR autosub burn-in (verify pixel), 39 test UI trên browser thật (bố cục 1 cột, kho tự nạp, responsive 375px), stream Range + MD5, huỷ job.

C5: `scripts/e2e_c5_relocate.py` (45 — đóng gói bằng `scripts/package_release.sh`, giải nén sang thư mục khác, chạy từ CWD khác: `GET /` khớp md5 `static/index.html`, thư mục dữ liệu + `presets_config.json` cạnh exe, `--check`/`--version`, thiếu ffmpeg → thoát 1 + hướng dẫn Linux + `error.log`, zip giữ bit +x).

B4: `scripts/e2e_b4_loop_trim.py` (64 — E2E backend: clip 4s lặp cho audio 15s, đo sai khác điểm ảnh giữa 2 khung tại điểm nối, crossfade phải thấp rõ so với cắt cứng; trim 5→17s của audio 25s ra 12.04s; 2 file trim khác nhau; chia phần sau trim; 6 case 400) và `scripts/e2e_b4_ui.py` (63 — Playwright: kéo tay chuột/cảm ứng → tổng cập nhật, bàn phím, ô `mm:ss.s`, xuất thật audio 25s trim còn 12s → file ra 12.0s, cắt im lặng, file 220MB, 375px).

**Thí nghiệm codec trung gian** (`scripts/e2e_audio_intermediate.py` — chương trình tổng hợp 2 phút, nguồn MP3 128 kbps, 3 đoạn ghép; "SNR / lý tưởng" so với bản ghép WAV không nén nên chỉ đo tác động của bước trung gian):

| Đường | I (LUFS) | True peak (dBTP) | SNR / lý tưởng | SNR / số gốc | Thời gian CLI | File tạm |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 file, không ghép (mốc) | −14.6 | −1.8 | — | 23.33 dB | 3.03 s | 0 |
| ghép + `aac` (cách cũ) | −14.6 | −1.8 | 33.71 dB | 22.77 dB (−0.56 dB) | 5.09 s | 2.9 MB |
| ghép + `flac` (mặc định) | −14.6 | −1.8 | 54.70 dB | 23.33 dB (= mốc) | 3.59 s | 21.4 MB |
| ghép + `wav` | −14.6 | −1.8 | 54.78 dB | 23.33 dB (= mốc) | 3.53 s | 21.2 MB |

Bản cuối với `flac`/`wav` **khớp mốc 1 file** (độ ồn, true peak, SNR không đổi): nguồn chỉ còn đúng một lần nén AAC cuối thay vì hai. `flac` nhanh hơn `aac` ~1.4× (bỏ một lần nén) nhưng file tạm lớn ~7× (được dọn ngay khi job xong, đã tính trong ước tính đĩa trước khi xuất).

**Tài nguyên khi xuất nhiều phần** (`scripts/e2e_resources.py`, server 2 lõi, lấy mẫu `/proc` 100 ms): 40 phần → VmHWM server **12.7 MB** (+2.9 MB so với job 1 phần), tối đa **15 fd** đang mở, RSS cả cây (server + ffmpeg) đỉnh 408 MB; 100 phần × 2 s → VmHWM **12.5 MB** (+2.8 MB), **16 fd**, cây 410 MB, 162 s; kho là hard-link của output nên workspace + kho của job 100 phần chiếm **23.5 MB** trên đĩa (tổng kích thước file 46.9 MB). RAM/fd của server không tăng theo số phần.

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
| `e2e_batch.py` | Kiểm tra trước (`disk_plan` theo tạm/output), tiếp tục sau lỗi, dừng sớm, trùng tên, MP3/LUFS, MP4, Ctrl+C trên POSIX; **`--resume`**: giữ phần đã xong, chỉ render lại phần thiếu/hỏng (tên file gốc, không " (2)"), SIGINT giữa chừng rồi `--resume` không trùng file, đổi input/preset → render lại | Tự sinh media, không cần server |
| `e2e_k5_batch_dashboard.py` | Lô dự án: tạo lô nhiều dự án → poll tới xong (file có trong Kho, `batches.json`), request sai → 400/404 không tạo lô, huỷ → tiếp tục, SIGKILL server giữa chừng → mở lại thấy `interrupted`, không tự chạy lại → tiếp tục tới xong không trùng file, xoá lô, `batch.js` + thẻ Lô dự án | tự khởi server riêng, cần binary release + ffmpeg |
| `e2e_resources.py` | Tài nguyên khi xuất nhiều phần (mặc định 40 phần × 5 s; `RVM_E2E_PARTS=100` để đo hàng trăm phần): lấy mẫu `/proc` của server cứ 100 ms — VmHWM không phình theo số phần (≤ +48 MB so với mốc 1 phần), số file mở có trần (nén zip từng file một lần), dung lượng workspace lúc cao nhất / sau khi dọn, zip đủ phần + CRC, Kho là hard-link của output | tự khởi server riêng, cần binary release + ffmpeg (Linux `/proc`) |
| `e2e_audio_intermediate.py` | Thí nghiệm `audio_intermediate`: cùng một chương trình 2 phút render với `aac` / `flac` / `wav`, so với bản ghép WAV lý tưởng — độ dài, độ ồn (ebur128), true peak, SNR; thời gian, dung lượng tạm | CLI headless (không cần server), cần `numpy` + ffmpeg |
| `e2e_p1_projects.py` · `e2e_p2_cli.py` | kho dự án (API so với CLI render cùng `project.json`, đủ 50 dự án → 409, vượt `RVM_PROJECTS_MAX_GB` → 507) và CLI headless (`--json`, mã thoát 1/2/130) | tự khởi server riêng (cổng trống), cần binary `target/release/radio-video-merger` |
| `e2e_f2_control.py` · `e2e_f2_api_doc.py` · `e2e_f2_body_limits.py` | điều khiển engine từ ứng dụng khác (token, CORS + preflight, SSE, `callback_url` tới server nghe tạm, cảnh báo `RVM_HOST`, UI hỏi token), đối chiếu từng ví dụ của mục API trong README với server thật, trần body trả 413 | tự khởi server riêng (cổng trống), cần binary release; phần UI cần Playwright (thiếu thì bỏ qua), phần cú pháp ví dụ cần `node` (thiếu thì bỏ qua) |
| `e2e_f3_asr.py` · `e2e_f3_ui_asr.py` | ASR local whisper.cpp: job `/api/asr`, cấu trúc `.srt`, huỷ, nhãn engine + bảng cue sửa được | cần `whisper-cli` + model `tiny` (thiếu thì TỰ BỎ QUA kèm lý do rõ); bản UI cần Playwright |
| `e2e_f4_assets.py` | tệp đi kèm: 1 video 2 preset chia 2 phần → `.jpg` đúng kích thước, `.txt` đủ biến + PHẦN x/y + ghi công, `.credits.txt`, có trong zip + kho | cần binary release + ffmpeg |
| `e2e_c5_relocate.py` | đóng gói + chép exe sang thư mục khác, `--check`, thiếu ffmpeg, zip. Phần "thiếu ffmpeg": 6a luôn chạy (RVM_FFMPEG_PATH trỏ file hỏng); 6b chỉ áp dụng trên máy không tự tải được ffmpeg (máy có mạng → app tự tải, 6b bỏ qua) | `zip`/`unzip`, `ffmpeg` trong PATH |
| `e2e_m2_tiep_noi.py` · `e2e_m3_the_tieu_de.py` | nền nối tiếp giữa các phần (khung đầu phần 2/3 khớp bản không chia tại s_k — SSIM ≥ 0.9; 3 khung đầu khác nhau từng đôi; tần số trội nhạc nền khớp ±5%; Tiếp tục sau huỷ khớp framemd5) và thẻ tiêu đề từng phần (màu trội đúng từng phần; khung giây seconds+1 giống hệt bản không bật thẻ; thẻ kết có ở P1–2, không có ở P3; 3 ảnh bìa khác nhau; caption `danh_sach_phan`; validate 400; split-preview trả titles) | tự khởi server riêng, cần binary release + ffmpeg |
| `e2e_k5_ui.py` | giao diện thật của Lô dự án (Playwright): ô chọn dự án ↔ nút Xuất hàng loạt (n), thẻ Lô dự án tự mở → Xong ✓ 100%, nút Huỷ/Tiếp tục/Xoá hiện đúng lúc, mở dự án từ lô, tải lại trang, Huỷ → Tiếp tục, 375px không tràn | `pip install playwright && playwright install chromium` |
| `e2e_ui_front.py` · `e2e_m2_ui.py` · `e2e_m3_ui.py` | giao diện thật 0.9.1–0.9.3 (Playwright): định dạng thời lượng không bao giờ "x:60", trang Cơ bản ≤ 2500px, nút "Tiếp tục các phần chưa xong" hiện ngay; ô "Xem thử từ phần N"; nhóm thẻ tiêu đề đúng điều kiện hiện/ẩn theo số phần, bảng từng phần, ảnh riêng, lớp xem trước, payload preview mang đúng `part_title` | `pip install playwright && playwright install chromium` |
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
- `RVM_E2E_PARTS` — số phần của job đo tài nguyên trong `e2e_resources.py` (mặc định 40).

Bộ cũ giai đoạn 0.4 (giữ làm lịch sử): `e2e_test.sh`, `e2e_phase2.sh`, `e2e_phase3.sh`, `e2e_ui_v2.sh`, `e2e_b2_ui.sh` dùng
`agent-browser`/`ensure_server.sh` và một số đường dẫn còn tính theo máy phát triển — có thể cần chỉnh trước khi
chạy. Từ 0.9.0, `e2e_ui.py`, `e2e_v04.py`, `e2e_viz_wave.py`, `e2e_deep_*.py` đã được cập nhật cho giao diện Cơ bản / Nâng cao và chạy được trên máy dev.

## 🔄 Phát hành bản mới (GitHub Actions)

**CI** (`.github/workflows/ci.yml`) chạy với mọi push lên `main` và mọi pull request: `cargo clippy --all-targets -- -D warnings` (mọi cảnh báo rustc/clippy đều FAIL), `cargo build --release --locked`, `cargo test --release --locked`, rồi chạy thử `--version` và `--check` trên binary vừa build — trên Ubuntu, Windows, macOS. Ngoài ra có 2 job **E2E backend thật** (media test tự sinh bằng ffmpeg, không phụ thuộc máy phát triển): ubuntu chạy `scripts/e2e_c3.py` + `scripts/e2e_c4.py` + `scripts/e2e_c5_relocate.py` (trần 15 phút), macOS chạy `scripts/e2e_c5_relocate.py` (trần 30 phút — lần đầu cache cargo lạnh build ~10–14 phút), đều có cache cargo.

**Phát hành** (`.github/workflows/release.yml`) — quy trình:

1. Tăng `version` trong `Cargo.toml` (Cargo.lock cập nhật khi build), cập nhật badge + ghi chú bản mới vào mục **Lịch sử phiên bản** trong README.md (một gạch đầu dòng tóm tắt + một khối `<details>` "Bản x.y.z — chi tiết" như các bản trước), đồng bộ số kiểm trong SETUP.md. Tài liệu của dự án gồm **đúng 2 file**: `README.md` — tổng quan, tính năng, API, lịch sử phiên bản; `SETUP.md` — cài đặt, cấu hình, vận hành, chạy kiểm thử/CI (không còn `RELEASE-<version>.md` hay `scripts/README.md` riêng).
2. Commit rồi đẩy tag trùng version: `git tag v0.10.0 && git push origin v0.10.0`. Tag không khớp `Cargo.toml` → workflow FAIL ngay bước đầu (không phát hành nhầm).
3. Workflow build `--release --locked` cho `linux-x64` (ubuntu-24.04), `windows-x64` (windows-2025), `macos-arm64` (macos-15), `macos-x64` (macos-15 — cross-compile `x86_64-apple-darwin`, chạy kiểm binary bằng Rosetta 2; Homebrew ngừng build bottle cho macOS Intel từ 9/2026 nên không dùng runner Intel nữa); mỗi binary qua `--version` + `--check`. `scripts/package_release.sh` đóng gói zip/tar.gz (file chạy + `presets_config.json` + `README.md` + `LICENSE`); gói Linux được giải nén sang thư mục khác và chạy thử (`--check`, `GET /` so khớp `static/index.html`).
4. GitHub Release `v<version>` tạo với 4 gói + `SHA256SUMS.txt`; nội dung = lời dẫn tới mục *Lịch sử phiên bản* trong README + danh sách commit tự sinh.
5. **Kiểm chứng chéo** (job `verify`): tải đúng 4 gói từ Release vừa tạo (không phải artifact nội bộ), đối chiếu SHA256 từng gói, kiểm mỗi gói đủ 4 file (`scripts/verify_release_assets.py`), rồi giải nén và chạy `--check` trên runner đúng nền tảng của từng gói — 3 job độc lập (linux, windows, macos), job macOS kiểm CẢ HAI gói arm64 (native) + x64 (Rosetta 2) trên runner ARM, fail sớm nếu gói hỏng.

Chỉ thử build mà không phát hành: **Run workflow** (workflow_dispatch) — các gói nằm trong Artifacts `release-packages`. Toolchain pin ở `RUST_VERSION` trong cả hai workflow (hiện `1.100.1`) để kết quả "0 warning" ổn định giữa các lần chạy; nâng tại đó khi muốn kiểm với toolchain mới. Kiểm cú pháp workflow bằng `actionlint` (kèm shellcheck). Đóng gói thử ở máy Linux: `scripts/package_release.sh target/release/radio-video-merger 0.10.0 linux-x64 tar.gz dist`.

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
- Lô dự án (Batch Dashboard): **Tiếp tục** của lô xếp lại **cả dự án** (input đã lưu hoặc preset ghi đè của lô) — tiếp tục **từng phần** chỉ có ở `POST /api/jobs/{id}/resume` và phải trong cùng một phiên chạy; sau khi app tắt, dự án dở dang được render lại từ đầu. Lô chỉ chặn job còn chạy/chờ khi xoá; job của lô đã kết thúc vẫn nằm trong Hàng đợi/Kho như job thường. `batches.json` giữ tối đa 50 lô (cũ nhất tự rơi khỏi danh sách, job và file không bị đụng).
- File trung gian `flac` (mặc định từ bản này) **lớn hơn** bản `aac` cũ (~140 KB/s so với ~24 KB/s: 2 phút ≈ 21 MB so với 2,9 MB) và được dọn ngay sau khi job xong; đĩa trống cần thêm được tính trong ước tính trước khi xuất. Thí nghiệm đo trên tín hiệu tổng hợp — với lời nói + nhạc radio kết quả SNR/độ ồn như bảng ở mục *Kiểm thử*; nếu máy chậm/đĩa chật, `wav` nhanh hơn một chút nhưng tốn ~26% đĩa hơn `flac`, `aac` giữ hành vi cũ.
- CLI `--resume` trên ổ không có hard-link (FAT/exFAT, một số ổ mạng): nếu app bị tắt đúng lúc đang copy file ra thư mục `--out`, bản dở dang (chưa ghi vào trạng thái) không bị nhận diện là partial — lần resume có thể sinh tên ` (2)`; xoá tay file dở rồi chạy lại. Ổ có hard-link (ext4, APFS, NTFS) không gặp trường hợp này (publish là đổi tên nguyên vẹn).
- Kho video chỉ **không chiếm đĩa hai lần** (hệ số an toàn đĩa 2 thay vì 3) trên hệ file có hard-link (ext4, APFS, NTFS…); NFS/FAT/exFAT hoặc thư mục mạng → copy như cũ, hệ số 3.

## 📄 License

MIT — xem [LICENSE](LICENSE).

## 🙏 Cảm ơn

- [FFmpeg](https://ffmpeg.org/) — trái tim của mọi thứ.
- [Axum](https://github.com/tokio-rs/axum) / [Tokio](https://tokio.rs/) — async runtime.
- [z-ai-web-dev-sdk](https://www.npmjs.com/package/z-ai-web-dev-sdk) — ASR phụ đề tự động.

![Giao diện mobile](docs/screenshot-mobile.png)

## Lịch sử phiên bản

- **Chưa phát hành (02/01) — An toàn dữ liệu · Batch Resume · Batch Dashboard · FLAC trung gian · tối ưu RAM/đĩa** (theo 5 ưu tiên của `AUDIT-audio-video-studio.md`):
  - **Bảo toàn dữ liệu khi hết đĩa / lỗi ghi giữa chừng**: lưu dự án (`PUT/POST /api/projects`) trở thành một giao thức commit — plan tên file mới không đè file cũ (`bgm.mp3` đang có → `bgm-2.mp3`) → chuyển file vào `media/` → ghi `project.json` (file tạm + fsync + đổi tên + fsync thư mục) là **điểm commit** → mới xoá file cũ không còn tham chiếu → quét file mồ côi. Lỗi ở bước nào (hết đĩa `507 disk_full` kèm gợi ý, file bị khoá, app bị tắt đột ngột) đều lăn ngược về đúng bộ cũ; tắt máy giữa chừng luôn mở được bộ cũ hoặc bộ mới đầy đủ, không có trạng thái nửa vời; 16 test bơm lỗi tại từng bước (kể cả "crash" không lăn ngược rồi khởi động lại).
  - **Batch Resume (CLI)**: `radio-video-merger batch --resume` — trạng thái lô bền vững (`.rvm-batch.json` trong thư mục output: vân tay SHA-256 của mọi input + preset + từng phần đã xong), sau khi tắt máy chỉ render lại phần thiếu/hỏng (ffprobe xác thực file: đủ byte, còn audio/video, độ dài ±0.5 s), giữ nguyên tên file gốc (không sinh " (2)"), input hoặc `--preset` đổi → render lại dự án đó. Sự kiện JSON: `project_start.resume`, `project_end.reused`, `batch_end.reused/resume`, `disk_plan`/`disk_warning` (ước tính đĩa **tách phần tạm / phần output** cho cả lô trước khi chạy).
  - **Batch Dashboard (web)**: API `/api/batches` (tạo từ các slug, danh sách, trạng thái trực tiếp, huỷ cả lô, **Tiếp tục**, xoá) + thẻ **Lô dự án** trong UI: tick nhiều dự án → "Xuất hàng loạt (n)" → thẻ tự mở, poll 1,5 s khi còn job chạy/chờ, tiến độ + số file từng dự án, nút Huỷ / Tiếp tục dự án chưa xong / Xoá, bấm tên dự án để mở, toast khi lô kết thúc. Trạng thái lưu ở `batches.json` (tối đa 50 lô): app tắt giữa chừng → dự án dở dang hiện `interrupted` và **không tự chạy lại**, bấm Tiếp tục để xếp lại. Dự án có thể chọn ngay vì `GET /api/projects/{slug}` trả ảnh thẻ tiêu đề (`part_title_image`, `part_images`).
  - **Audio chất lượng cao — FLAC trung gian**: `options.audio_intermediate` = `flac` (mặc định) | `wav` | `aac` (cách cũ). Bước ghép/trim ghi file trung gian không nén mất mát → chỉ còn **một lần** nén AAC/MP3 cuối. Thử nghiệm (bảng ở mục *Kiểm thử*): bản cuối `flac` khớp mốc 1 file (SNR 23.33 dB so với số gốc, I −14.6 LUFS, TP −1.8 dBTP) trong khi `aac` mất 0.56 dB SNR; CLI nhanh hơn 5.09 s → 3.59 s; đổi lại file tạm 2.9 MB → 21.4 MB cho 2 phút (dọn ngay, đã tính trong ước tính đĩa). UI có ô chọn ở Nâng cao → Hiệu ứng, chất lượng.
  - **Tối ưu RAM/đĩa khi xuất hàng trăm phần**: zip nén **từng file một lúc** từ đĩa (64 KiB, tối đa ~16 fd đang mở thay vì mở đồng thời mọi output, dự phòng từ kho khi file workspace biến mất); lưu kho bằng **hard-link** (cùng thư mục dữ liệu → bản kho tốn 0 byte; hệ số an toàn đĩa 2 thay vì 3 khi ổ có hard-link, copy như cũ khi không); ước tính đĩa tách `temp`/`output`; dọn file mồ côi của mọi dự án lúc khởi động. Đo thật: 100 phần × 2 s → VmHWM server **12.5 MB** (+2.8 MB so với job 1 phần), **16 fd**, workspace + kho chiếm 23.5 MB trên đĩa (tổng kích thước 46.9 MB).
  - **Giao diện v3 “On Air”** (skill UI/UX Pro Max + hướng dẫn bộ skill web): token màu mới (OLED + đỏ-rose + teal), chữ Be Vietnam Pro/JetBrains Mono nhúng binary (woff2, `unicode-range` tiếng Việt, preload), icon SVG sprite thay emoji (HTML + JS), favicon/`theme-color`/mô tả trang, mọi màu hard-code trong CSS quy về biến, ảnh README chụp lại bằng `scripts/ui_shots.py --docs`; bố cục, id, class, hành vi và 375px giữ nguyên (bộ E2E giao diện vẫn xanh).
  - **Tài liệu còn đúng 2 file**: nội dung `RELEASE-0.10.0.md` gộp vào *Lịch sử phiên bản* (khối `<details>`), `scripts/README.md` gộp vào SETUP.md mục 5.3; hai file cũ xoá.
  - **Rà soát mã nguồn trước khi đẩy** (tìm lỗi cụ thể, có test hồi quy): (1) test hard-link chỉ chạy trên Unix (`cfg(unix)`) — bản trước làm CI Windows không compile được; (2) lô có nhiều biến thể ghép: một job lỗi nhưng job anh em còn chạy → dự án vẫn `running` (không hiện nút Tiếp tục / không cho xoá lô đang chạy); (3) `POST /api/batches/{id}/resume` đọc-ghi một lượt nguyên vẹn trong khoá — bấm đúp chỉ xếp hàng một lần, request sau 400; (4) watcher ghi lại trạng thái khi job dừng dù không có dashboard poll — đóng tab ngay sau khi job xong không làm dự án bị coi là gián đoạn; (5) lỗi khi ghi `project.json`/đổi tên lúc tạo dự án → dọn thư mục tạm, và quét `.incoming-*` còn sót lúc khởi động (trước đây rò rỉ đĩa vô hình với giới hạn kho); (6) kiểm đĩa đo đúng **ổ của thư mục dữ liệu** (trước đo ổ của thư mục chạy) và tính thêm bản copy của kho trên ổ không có hard-link; (7) quét mồ côi không xoá file được tham chiếu bằng đường dẫn tuyệt đối trỏ vào `media/` của chính dự án; (8) `batch.js`: bỏ kết quả poll của lô cũ khi đã đổi lô, khoá nút trong lúc gửi; (9) `e2e_b4_ui.py` tự tạo thư mục output (trước phụ thuộc script khác chạy trước).
  - Sửa kèm: `project_detail` đẩy ảnh thẻ vào `files[]`; `resume` của job chia phần báo rõ mọi input trong vân tay; `e2e_f2_api_doc.py` đếm đúng 47 path / 57 thao tác; README/SETUP cập nhật 556 test.
  - **Kiểm chứng**: `cargo test --release --locked` 558 pass, 1 ignored; `cargo clippy --all-targets --locked -- -D warnings` sạch (rustc 1.101); 27 module ES cú pháp OK; E2E: `e2e_k5_batch_dashboard.py` 56/56 · `e2e_k5_ui.py` 31/31 (Playwright) · `e2e_resources.py` 15/15 với 40 phần và 15/15 với 100 phần · `e2e_audio_intermediate.py` PASS · `e2e_batch.py` PASS (kể cả `--resume` và SIGINT) · `e2e_f2_api_doc.py` 119/119 · `e2e_p1_projects.py` 50/50 · bộ giao diện Playwright sau thiết kế lại: `e2e_ui_front.py` 71/71 · `e2e_c2_ui.py` 36/36 · `e2e_m2_ui.py` 20/20 · `e2e_m3_ui.py` 24/24 · `e2e_v08_ui.py` 17/17 · `e2e_ui_k3.py` 29/29 · `e2e_b4_ui.py` 63/63 · `e2e_k5_ui.py` 31/31 · `e2e_f4_assets.py` PASS.
- **Bản 0.10.0 (18/12) — Khoá hành vi chuẩn + nút Tiếp tục chủ động + CI macOS xanh** (chi tiết bên dưới):
  - **Nút "Tiếp tục các phần chưa xong" chủ động**: job bị huỷ/lỗi khi đã có ≥ 1 phần xong → app **tự mở rộng thẻ Hàng đợi**, **cuộn tới đúng job** và hiện toast **"Đã huỷ — N/M phần xong"** kèm nút **"Tiếp tục"** — nhìn thấy được ngay trong 1 giây, không nằm trong phần thu gọn; bấm nút trong toast hoặc trên thẻ job đều chạy nốt đúng phần còn thiếu (Playwright: kịch bản C4 mới trong `scripts/e2e_ui_front.py`, ngưỡng "hiện trong 1 giây" siết từ 1,5s cũ).
  - **Caption `.txt`**: `{tieu_de_phan}` **luôn có giá trị** — 3 mức ưu tiên: tiêu đề riêng của phần (`part_title.per_part`) → tiêu đề tự động (first_cue) → chuỗi `text_template` của thẻ tiêu đề đã thay biến (mặc định `"{ten} — Phần {phan}/{tong_phan}"`); `{danh_sach_phan}` giờ MỌI dòng đều có dạng "Phần n/N — <tiêu đề>" (không còn dòng trơ "Phần n/N"); unit test cho đủ 3 mức + danh sách phần.
  - **CI/Release macOS xanh**: Homebrew ngừng build bottle cho macOS Intel (9/2026) — job trên `macos-15-intel` từng compile ffmpeg + 17 dependency từ mã nguồn 75+ phút rồi bị huỷ vì timeout ("Cancelled after 20m"), job ARM bị "not acquired by Runner" do GitHub thiếu capacity. Sửa: build `macos-x64` cross-compile trên runner ARM + chạy kiểm bằng Rosetta 2; gộp 2 job `Kiểm chứng gói` macOS thành 1 (arm64 native + x64 Rosetta); job E2E macOS nâng trần 15 → 30 phút.
  - Khôi phục **`scripts/README.md`** (script nào chạy trong CI, script nào chạy tay, thứ tự `make_media.py`; từ bản sau 0.10.0 nội dung này gộp vào SETUP.md mục 5.3); `e2e_ui_k3.py` / `e2e_m2_ui.py` / `e2e_m3_ui.py` tự tạo `e2e_media/` khi thiếu (gọi `make_media.py` + `ensure_media()`) — clone sạch chạy ngay không FileNotFoundError.
- **Bản 0.9.4 (17/12) — Gộp tài liệu về đúng 2 file · rà soát 0.9.3**:
  - Tài liệu dự án gộp về **README.md** (tổng quan, kiến trúc, API đầy đủ, lịch sử) + **SETUP.md** (cài đặt & vận hành): gộp `docs/API.md` thành mục **API** trong README; gộp ghi chú kỹ thuật M2/M3 (`docs/REFACTOR_NOTES.md`) và nội dung RELEASE-0.9.2/0.9.3 vào Lịch sử phiên bản; rồi xoá 4 file đó. README bỏ trùng lặp với SETUP (bảng biến đầy đủ, bảng khắc phục sự cố, cài Windows từng bước) — mỗi nội dung chỉ nằm ở một nơi.
  - Test ràng buộc tài liệu API theo kịp: unit test `control.rs` và E2E `scripts/e2e_f2_api_doc.py` giờ đối chiếu **README.md** với server thật — mọi route của `openapi.json` phải có mặt trong README, mọi route README nhắc phải tồn tại, mọi khối `bash`/`python`/`js` trong README phải đúng cú pháp.
  - Workflow CI + Release: bước cài ffmpeg trên macOS đặt `HOMEBREW_NO_AUTO_UPDATE=1` + thử lại 2 lần — runner `macos-15-intel` từng treo 73 phút ở bước brew auto-update rồi fail làm release 0.9.4 lần đầu hỏng (không phải lỗi code; 3 nền tảng còn lại xanh).
  - Sửa nhỏ: `Cargo.toml` khai 6 keyword (crates.io chỉ cho tối đa 5 — bỏ `axum`); `docs/openapi.json` còn ghi phiên bản 0.9.1 — đồng bộ về 0.9.4; SETUP cập nhật bảng biến môi trường đầy đủ (thêm `RVM_ASR_THREADS`, `RVM_FAKE_GPU_ENCODERS`, `RVM_PROJECTS_MAX_GB`, `RVM_WHISPER_CLI_PATH`, `RVM_WORKSPACE`), số liệu test (522 unit, golden 449 vector) và các script E2E mới M2/M3.
  - Rà soát lại toàn bộ mã nguồn 0.9.3 trước khi gộp: 522 unit test pass, clippy `-D warnings` sạch, cú pháp 25 module JS sạch, không còn TODO/nợ kỹ thuật; không phát hiện lỗi mới.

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
  - Hiệu năng: dịch pha bằng input seek `-ss φ` trước `-stream_loop -1` — chi phí chỉ tỉ lệ với φ, không dựng lại nền cho mỗi phần (chi tiết: khối **Ghi chú kỹ thuật 0.9.2** bên dưới). E2E `scripts/e2e_m2_tiep_noi.py` (60): khung đầu phần 2/3 khớp bản không chia tại s_k (SSIM ≥ 0.9), 3 khung đầu khác nhau, tần số trội nhạc nền khớp ±5%.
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
<summary><strong>Bản 0.10.0 — chi tiết (ghi chú phát hành)</strong></summary>

Bản 0.10.0 khoá các tính năng đã ra mắt từ 0.9.1–0.9.3 thành hành vi chuẩn,
bổ sung tiện ích "Tiếp tục" rõ ràng hơn và sửa hẳn lỗi CI/Release trên
macOS. Ai nâng cấp từ 0.9.0 trở về trước cần đọc mục **Hành vi mặc định mới**
bên dưới.

### Hành vi mặc định mới: video nền và nhạc nền nối tiếp giữa các phần

Từ 0.9.2 (giờ là hành vi MẶC ĐỊNH chính thức): khi chia phần, nền video của
phần k bắt đầu **đúng chỗ phần k-1 kết thúc** (pha `s_k mod U` của chu kỳ
lặp), như thể một video nền lặp liên tục bị cắt ra làm nhiều phần. Nhạc nền
(BGM) cũng nối tiếp theo đúng pha; watermark di chuyển chạy theo đồng hồ của
toàn bộ audio.

- Không muốn nối tiếp (mỗi phần nền bắt đầu lại từ đầu như bản ≤ 0.9.1):
  đặt `options.split.continuous_background` = **`false`** trong request
  `POST /api/jobs` (UI: Nâng cao → *Cắt cụt / chia phần* → tắt công tắc
  "Video nền nối tiếp giữa các phần").
- Giao diện có ô **"Xem thử từ phần N"** để kiểm tra mối nối trước khi xuất.
- Thanh tiến độ có phạm vi `visuals.progress_scope`: `part` (mặc định — mỗi
  phần chạy 0→100%) hoặc `overall` (chạy theo vị trí trên toàn bộ audio).

### Thẻ tiêu đề và ảnh bìa từng phần

Chia ≥ 2 phần có thể gắn **thẻ tiêu đề** hiện ở `part_title.seconds` giây
đầu mỗi phần (mặc định 3s, mờ vào/ra), nền là ảnh (dùng chung hoặc **ảnh
riêng từng phần**), khung đầu của phần (mờ + tối) hoặc màu đặc; thẻ kết
"Xem tiếp Phần {phan_sau}" ở cuối mỗi phần trừ phần cuối. Tiêu đề tự động
lấy **câu phụ đề đầu của phần** (`auto_titles: "first_cue"`, ≤ 60 ký tự).

**Ảnh bìa từng phần** (`thumbnail.per_part`): mỗi phần có một file
`<tên>_phanNN.jpg` chụp đúng khung giữa thẻ — đúng thiết kế thẻ (ảnh +
chữ), 3 phần ra 3 ảnh bìa khác nhau.

Caption `.txt` từ 0.10: biến `{tieu_de_phan}` **luôn có giá trị** — ưu tiên
tiêu đề riêng của phần → tiêu đề tự động (first_cue) → chuỗi `text_template`
của thẻ đã thay biến (mặc định `"{ten} — Phần {phan}/{tong_phan}"`). Mọi dòng
của `{danh_sach_phan}` đều có dạng `Phần n/N — <tiêu đề>` (dán vào bình luận
ghim được).

### Nút "Tiếp tục các phần chưa xong" thông minh hơn

Job bị **huỷ/lỗi mà đã có ≥ 1 phần hoàn tất** → app tự **mở rộng thẻ Hàng
đợi**, **cuộn tới đúng job đó** và hiện toast **"Đã huỷ — N/M phần xong"**
kèm nút **"Tiếp tục"** (nút luôn nhìn thấy được ngay trong 1 giây, không nằm
trong phần đang thu gọn). Bấm "Tiếp tục" — trên thẻ job hoặc trong toast —
job chạy nốt đúng các phần còn thiếu, phần đã xong không render lại.

### Giới hạn theo nền tảng

Đủ bảng giới hạn thời lượng theo nền tảng (TikTok 10 phút, Reels/Shorts 3
phút, Facebook 90 phút, YouTube 12 giờ, v.v.), tuỳ chỉnh được từng preset
qua `PUT /api/preset-limits` (giây, tính bằng đơn vị GB thập phân khi gắn
dung lượng). Giới hạn là **mặc định khuyến nghị**, không ép: audio dài hơn
giới hạn sẽ được **chia phần** (xem dưới) trừ khi tắt chia.

### Chiến lược chia phần

Audio dài hơn giới hạn nền tảng được chia tự động theo chiến lược chọn được
(`split.strategy`):

- `even` — chia đều theo thời lượng (mặc định);
- `silence` — ưu tiên điểm im lặng gần mốc chia (silencedetect, lệch tối đa
  ±30% độ dài phần) để cắt tại chỗ nghỉ tự nhiên;
- `manual` — chỉ dùng điểm cắt tay.

Điểm chia xem trước được bằng `POST /api/split-preview` (cùng hàm
`plan_splits` + `silencedetect` với job thật, sai lệch ≤ 0,05s); kèm SRT thì
trả luôn tiêu đề đề xuất từng phần. Chạy nhiều phần song song (mặc định số
luồng = ncpu/4, tối đa 4, chỉnh bằng `RVM_PART_PARALLEL`); huỷ giữa chừng rồi
"Tiếp tục" ra file giống hệt chạy thẳng (framemd5).

### Khác

- `scripts/README.md` trở lại: bảng script nào chạy trong CI, script nào chạy
  tay, thứ tự `make_media.py`; `e2e_ui_k3.py` / `e2e_m2_ui.py` / `e2e_m3_ui.py`
  tự tạo `e2e_media/` khi thiếu (gọi `make_media.py`) — clone sạch chạy ngay,
  không còn FileNotFoundError.
- Sửa CI/Release trên macOS cho xanh: Homebrew ngừng build bottle cho macOS
  Intel (9/2026) khiến job trên runner `macos-15-intel` compile ffmpeg từ mã
  nguồn 75+ phút rồi bị huỷ vì timeout. Bản 0.10 build macos-x64 bằng
  cross-compile trên runner ARM và chạy kiểm bằng Rosetta 2; gộp 2 job kiểm
  chứng gói macOS thành 1; job E2E macOS nâng trần 15 → 30 phút (cache lạnh
  lần đầu).
- Đóng gói phát hành: 4 gói `linux-x64` / `windows-x64` / `macos-arm64` /
  `macos-x64` + `SHA256SUMS.txt`, kiểm chứng chéo từng gói bằng đúng
  `--check` trên runner đúng nền tảng (gói x64 qua Rosetta).

Nâng cấp: chép binary mới đè file cũ hoặc giải nén gói phát hành mới —
`project.json` / template kênh đọc được từ mọi bản 0.9+ (hành vi
`continuous_background` mặc định mới xem mục đầu).

</details>

<details>
<summary><strong>Ghi chú kỹ thuật 0.9.2 — nền nối tiếp giữa các phần (M2)</strong></summary>

- Dòng thời gian đầu ra `T` = audio sau trim + nối. Phần k phủ `[s_k, e_k)` trên T (đúng điểm cắt thật, kể cả cắt tại im lặng hoặc kéo tay). Đơn vị lặp `U` = độ dài chuỗi video (sau ghép + xfade giữa clip) trừ `loop_crossfade_sec` **khi tuỳ chọn áp dụng**. Pha video của phần k: `φ_k = s_k mod U` (hàm thuần `ffmpeg::video_phase`); phần k đọc chuỗi/lặp bắt đầu từ `φ_k` trong chu kỳ rồi lặp tiếp — như thể một video nền lặp liên tục bị cắt ra. Nhạc nền: `bgm_k = s_k mod bgm_len` (bản trộn một lần cả timeline rồi từng phần cắt đúng đoạn vốn đã nối tiếp; manifest giờ ghi lại để đối chiếu).
- Dịch pha bằng **input seek `-ss φ_k` đặt trước `-stream_loop -1 -i chain`**: chi phí chỉ tỉ lệ với φ (bỏ giải mã tối đa một chu kỳ lặp, từ keyframe trước φ), không phụ thuộc độ dài phần hay số phần, không dựng file pha riêng. Phần 1 (φ = 0) và tuỳ chọn tắt → không thêm `-ss`, lệnh ffmpeg giữ nguyên hệt cũ. Phương án đã loại: dựng "đơn vị lặp lệch pha" riêng từng phần rồi `concat` — tốn thêm mỗi phần một lần encode trung gian bằng đúng độ dài chu kỳ.
- Hiệu ứng theo thời gian dùng **đồng hồ toàn bộ T** khi nền nối tiếp: watermark di chuyển `mod((t + s_k)/p, 4)`; thanh tiến độ có `visuals.progress_scope` = `part` (mặc định, mỗi phần 0→100%) | `overall` (chạy theo vị trí trên cả bài); phụ đề giữ nguyên cách dời về 0 theo từng phần. Chế độ ghép C4: mỗi output là một job riêng → φ = 0 ở phần đầu mỗi output (tự đúng, không cần xử lý).
- Cờ nằm trong options → nằm trong vân tay input của `parts.json` → đổi cờ giữa hai lần chạy thì **không Tiếp tục được** (route `resume` trả 400), tránh pha lẫn giữa các phần của cùng một job.
- Điểm cắm pipeline: `jobs/run.rs` (U chung mọi preset cố định → mọi preset có cùng φ_k cho cùng phần k), `jobs/filters.rs` (chuỗi preset "giữ nguyên gốc" dựng **trước** phần đầu dở để tính φ ngay khi resume; watermark nhận `time_offset = s_k`), `ffmpeg/args.rs` (`AudioSegment.video_seek > 0` → đẩy `-ss φ`), `jobs/manifest.rs` (ghi `video_phase` + `bgm_phase` **trước khi render** qua một khoá toàn cục serialise đọc→sửa→ghi), `preview.rs` (`options.preview.part` + `PreviewPlan.video_seek`).

</details>

<details>
<summary><strong>Ghi chú kỹ thuật 0.9.3 — thẻ tiêu đề từng phần (M3)</strong></summary>

- Thẻ hiện ở `seconds` giây **đầu** mỗi phần khi chia ≥ 2 phần (`PartTitleOptions::active(total)`) — đồng hồ **cục bộ** của phần (khác dòng thời gian audio như M2): thẻ luôn tính `t = 0..seconds`. Thẻ kết ở `[part_len − end_seconds, part_len)`, chỉ khi đủ chỗ (`part_len > seconds + end_seconds + 0.5` — tự bỏ ở phần ngắn) và **không có** ở phần cuối.
- Dựng bằng filter ngay trong **pass cuối**, không render trước file trung gian nào. Nền ảnh: input cuối của pass (index 3 khi có logo) với `-loop 1 -t <độ dài phần>` — **bắt buộc `-loop 1`**: ảnh tĩnh 1 khung thì `fade=alpha` không có khung để chạy (xác nghiệm bằng ffmpeg thật). Sau đó `scale+crop` (cover theo preset) → `format=rgba` → `split=2` → 2 nhánh fade in/out → 2 `overlay enable='between(t,…)'`. `blur_frame`: lấy chính dòng chính `[vpre]split=2` → nhánh `select='eq(n\,0)',loop=loop=-1:size=1,setpts=N/(fps*TB)` (khung đầu lặp vô hạn) → `boxblur` + tối. `color`: nguồn `color=c=0x…:s=WxH:r=fps` ngay trong filtergraph. Chữ: `drawtext` (textfile — nội dung không lọt vào filtergraph) tái dùng đúng bộ kiểu chữ overlay, `alpha='clip((t-st)/fade,0,1)*clip((en-t)/fade,0,1)'`.
- **Bảng học filtergraph** (đã trả giá bằng 3 lần E2E hỏng): nhãn phải nối **thẳng** vào filter đầu tiên — `[ptv]drawtext…` đúng, `[ptv],drawtext` **sai** ("No such filter: ''"); `split` mà một nhánh không nối → "output unconnected" — khi chỉ có thẻ đầu thì **không split**, fade thẳng `[ptbase]`.
- Thứ tự lớp trong `compose_filter_complex`: nền → pre_scale → **thẻ** (base + 2 overlay + chữ thẻ) → chain (chữ overlay/phụ đề) → visualizer → thanh tiến độ → watermark logo — thẻ nằm dưới mọi lớp chữ/hiệu ứng nên **không che watermark**.
- Tiêu đề dùng chung `jobs::part_title_of`: tiêu đề riêng của phần → câu phụ đề đầu (SRT/ASR) giao trong `[s_k, e_k)`, cắt ≤ 60 ký tự tại ranh giới từ. Dùng cho thẻ, caption (`{tieu_de_phan}`), ảnh bìa (khung giữa thẻ = đúng thiết kế thẻ, không render riêng) và `{danh_sach_phan}` (tính **một lần** theo preset trong `run.rs`, kể cả khi resume bỏ qua phần đã xong).

</details>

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
- **Tài liệu API** đầy đủ (nguyên `docs/API.md` — từ 0.9.4 gộp thành mục **API** trong README; mỗi ví dụ `curl` chạy được, đối chiếu bằng E2E) +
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
