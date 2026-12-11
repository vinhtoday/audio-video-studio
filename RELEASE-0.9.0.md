# Bản 0.9.0 — Giao diện Cơ bản / Nâng cao · Tách mã nguồn · Kiểm khói Windows

Bản này tập trung vào **dễ dùng hơn** và **dễ bảo trì hơn**: người dùng thường chỉ cần
tải file → chọn nền tảng → bấm Xuất; mọi tính năng cũ vẫn còn nguyên, chỉ gọn lại sau
công tắc "Nâng cao". Phần server gần như không đổi — API, `project.json`, tên trường
gửi lên và hành vi render giữ nguyên bản 0.8.0.

## 🧠 Giao diện hai chế độ — "Cơ bản" cho người dùng thường, "Nâng cao" như cũ

- Công tắc **Cơ bản / Nâng cao** trên thanh trên, ghi nhớ vào localStorage (cài đặt
  phiên bản 2, tự nâng cấp từ phiên bản 1 — không mất tuỳ chọn đã lưu).
- **Cơ bản (mặc định)**: chỉ còn ~11 ô nhập/chọn (trước đây 106): nguồn, 4 nền tảng hay
  dùng + nút "Thêm nền tảng", hiệu ứng âm thanh (Tắt / Sóng / Thanh / Thanh tiến độ),
  tên sản phẩm, xuất. Chiều cao trang giảm từ ~5.500px xuống ~4.100px (mục tiêu 2.600px — đang tối ưu tiếp, xem báo cáo).
- **Nâng cao**: hiện lại đúng 106 ô như bản cũ, gom thành nhóm mở/được (`<details>`).
  Ô điều khiển bị ẩn ở Cơ bản **vẫn gửi giá trị mặc định/tự động** lên server như thường.
- **Thẻ "Tóm tắt tự động"** ngay trên nút Xuất: liệt kê các quyết định app tự đưa ra
  ("Chia 3 phần (audio 30:00 > 10:00)", "Khung: nền mờ (video 16:9 → 9:16)", "Chuẩn hoá
  âm lượng −14 LUFS"…). Mỗi dòng có nút **Đổi** (nhảy thẳng tới đúng ô trong Nâng cao)
  và **Tự động** (trả ô đó về chế độ tự). Cập nhật ngay khi đổi file / nền tảng.
- **Quy tắc tự động** (áp dụng ở cả hai chế độ trừ khi người dùng tự chỉnh ô đó):
  khung nền mờ/che lấp theo độ lệch tỷ lệ > 10%; tự **chia phần** khi audio vượt giới hạn
  nền tảng ("Cắt cụt" chỉ còn ở Nâng cao, kèm hộp xác nhận khi mất > 20% audio);
  chuẩn hoá âm lượng **−14 LUFS** bật mặc định; ducking tự bật khi có nhạc nền;
  fade-out 1s / chuyển cảnh `fade` 0.5s / crossfade lặp 0.5s; chất lượng Cân bằng +
  bộ mã hoá Tự động; **chế độ nhanh tự tắt** khi có lớp chữ / watermark / khung;
  phụ đề tự bật khi tải `.srt`; watermark + tiêu đề đăng bài tự điền từ Template kênh;
  màu hiệu ứng lấy từ màu nhấn của template.
- Nhẹ hơn nữa: thư mục thư viện thu gọn còn 5 mục mới nhất + "Xem tất cả", giới thiệu
  3 bước tự thu gọn sau lần xuất thành công đầu tiên, các ô cấu hình (Template kênh /
  Dự án / JSON / Đặt lại) gom vào menu **Cấu hình**.
- Logic quyết định tách riêng ở `static/js/auto.js` (hàm thuần) — 28 test node
  (`scripts/auto_test.mjs`), không cần npm.

## 🧹 Tách mã nguồn `src/` (không đổi hành vi)

- `src/ffmpeg.rs` (3.471 dòng) tách thành `src/ffmpeg/{mod,args,audio,probe,progress}.rs`
  + test tương ứng; `jobs.rs` / `routes.rs` / `project.rs` / `textover.rs` tách tiếp
  thành module ≤ 800 dòng. Xem bảng file + dòng ở `docs/REFACTOR_NOTES.md`.
- Nghiệm thu: build 0 warning; `cargo test --release` 469 pass; **test golden 431 lệnh
  ffmpeg** (4 file vector) so trước/sau giống hệt; OpenAPI trước/sau trùng từng byte;
  E2E c3/c4/c5_relocate pass.

## 🪟 Windows: kiểm khói + hướng dẫn rõ hơn

- `scripts/win_smoke.ps1` — kiểm khói tự động trên máy Windows đã giải nén gói phát
  hành: `--version`, `--check` (in rõ ffmpeg có/không), chạy server nền cổng 3011,
  `GET /api/health`, tạo job từ media tự sinh bằng ffmpeg, đợi xong, kiểm `.mp4` tồn tại
  và `ffprobe` đọc được, tắt server — in PASS/FAIL từng bước, thoát mã ≠ 0 khi lỗi;
  tham số `-Dir` để chạy từ thư mục khác chỗ exe.
- CI thêm job **`e2e-windows`** (windows-latest) chạy `win_smoke.ps1` sau khi build —
  mọi job cũ giữ nguyên. YAML đã qua `actionlint`.
- `--check` khi thiếu ffmpeg trên Windows giờ in lệnh `winget install --id Gyan.FFmpeg -e`
  (hoặc choco, hoặc tải gyan.dev) **kèm cách thêm thư mục `bin` vào PATH**, rồi thoát 1.
- Biến `RVM_NO_OPEN=1` tắt tự mở trình duyệt lúc khởi động — cho script, CI, docker.
- README thêm mục **Cài trên Windows** (tải gói, `Get-FileHash`, winget, SmartScreen,
  `--check`, mở http://127.0.0.1:3000) và bổ sung **Khắc phục sự cố**.

## Số kiểm (máy dev Linux, Playwright 1366×900)

- Cơ bản: 11 ô hiển thị (2 input/select + 6 nút nhóm + 3 công tắc) — trước 106;
  Nâng cao: 106 ID gốc còn đủ, không mất ô.
- `POST /api/jobs` ở Cơ bản với audio 30:00 + TikTok: `fit_mode=blur`, `split=split`,
  `loudnorm=true (-14, không chính xác)`, `fade_out=1`, `quality=balanced`,
  `encoder=auto`, crossfade lặp 0.5s — đúng quy tắc.
- Mobile 375px: không tràn ngang; 0 lỗi console (desktop + mobile).

## Kiểm thử

`cargo test --release`: **469 pass / 0 fail** (1 ignored như cũ) ·
`cargo clippy --all-targets -- -D warnings`: sạch · `actionlint` 1.7.12 sạch ·
28 test hàm thuần `auto.js` (`scripts/auto_test.mjs`, node) · E2E tự khởi server
(cả bộ mới lẫn bộ cũ 0.4) đều pass sau khi cập nhật 9 script cho giao diện mới —
chi tiết trong mục **Lịch sử phiên bản** của `README.md` và `docs/REFACTOR_NOTES.md`.

## Không đổi

API và tên trường (`/api/jobs`, `project.json`), hành vi render (test golden), tên file
output, template kênh, mọi tính năng 0.8.0 và cũ hơn.
