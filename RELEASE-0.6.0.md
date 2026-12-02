# Bản 0.6.0 — Tải về chạy ngay + Template kênh · Xem thử · Chế độ ghép & Hàng đợi

Bản đầu tiên có **binary chạy sẵn** cho Windows x64, macOS (Apple Silicon và Intel) và Linux x64 —
không cần cài Rust. Kèm theo là 3 nhóm tính năng lớn đã hoàn thiện trên nhánh 0.5.0 (C2, C3, C4),
mỗi nhóm có unit test + E2E thật.

## 📦 Tải bản chạy sẵn (C5)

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

## C2 — Template kênh · Nhạc nền · Chuẩn hoá âm lượng · Mẫu đặt tên

- **Template kênh**: lưu/tải/xuất/nhập toàn bộ tuỳ chọn (kể cả logo, font) — `GET/PUT/DELETE /api/templates/{slug}`.
- **Nhạc nền (BGM)** với ducking sidechain, fade-in/out, trộn stereo; **loudnorm** 1 hoặc 2 lượt (mặc định −14 LUFS).
- **Mẫu đặt tên** `{ten} {preset} {ngay} {phan}` (+ `{stt}` ở C4), `GET /api/name-tokens`.

## C3 — Bản xem thử 10 giây · Encoder phần cứng

- **Xem thử 10 giây** đúng chuỗi filter bản xuất (khung, chữ, phụ đề, watermark, visualizer, BGM), khung cạnh
  dài 540, libx264 ultrafast, không vào kho, tự xoá sau 10 phút — `POST /api/preview`.
- **Encoder GPU**: dò lúc khởi động (`ffmpeg -encoders` + thử encode 1 khung), UI chọn Tự động / CPU /
  từng GPU, GPU lỗi giữa chừng tự thử lại bằng libx264 (`GET /api/encoders`).

## C4 — Chế độ ghép · Hàng đợi

- **Cách xử lý nhiều file**: Nối tiếp (cũ) · 1 audio × N video · N audio × 1/N video (ghép cặp theo thứ tự);
  mỗi biến thể là 1 job, đặt tên bằng thẻ `{stt}` hoặc bảng CSV/TSV "tên nguồn → tên sản phẩm"; cảnh báo
  tổng số file + dung lượng ước tính trước khi xuất.
- **Hàng đợi** `RVM_MAX_JOBS` (1–4, mặc định 1), trạng thái `queued` + vị trí, `GET /api/queue`,
  huỷ từng job / huỷ tất cả / **Thử lại** job lỗi (`POST /api/jobs/{id}/retry`), kiểm đĩa + giới hạn kho
  trước khi xếp hàng.

## Kiểm thử

| Bộ | Kết quả |
| --- | --- |
| `cargo test --release` | **351/351 pass**, 0 warning |
| `cargo clippy --all-targets -- -D warnings` | sạch (đặt thành điều kiện CI) |
| `actionlint` 1.7.12 + shellcheck 0.11.0 trên `ci.yml`, `release.yml` | 0 lỗi |
| E2E `scripts/e2e_c5_relocate.py` (đóng gói, chép exe sang thư mục khác, `--check`, thiếu ffmpeg, zip) | **45/45 pass** |
| Hồi quy C3 (`e2e_c3.py`) / C4 (`e2e_c4.py`) | 24/24 · 33/33 |

## Chưa kiểm chứng được trên máy phát triển

- **GitHub Actions chưa chạy thật** (chưa push tag `v0.6.0`): workflow chỉ kiểm bằng `actionlint` + shellcheck;
  các bước build được mô phỏng thủ công trên Linux (đóng gói + chạy thử bằng đúng script `scripts/package_release.sh`).
- Chưa chạy binary **Windows / macOS thật** (chỉ build Linux x64 tại chỗ); macOS x64 dùng runner `macos-15-intel`.
- GPU thật chưa chạy thử (máy không có GPU) — bảng tham số encoder đối chiếu mã nguồn FFmpeg, E2E dùng encoder giả.
- Binary chưa ký số (SmartScreen/Gatekeeper sẽ cảnh báo lần đầu).

## Hạn chế đã biết

- Bản Linux cần glibc ≥ 2.39 (build trên Ubuntu 24.04); distro cũ hơn phải build từ source.
- MP3 cố định 320 kbps / 44,1 kHz; watermark/chữ overlay không áp dụng cho MP3.
- ASR phụ đề tự động vẫn là dịch vụ online duy nhất (z.ai) — ngoài ra mọi thứ chạy trên máy.
