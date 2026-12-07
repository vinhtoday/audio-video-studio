# Thư mục `scripts/`

Các script kiểm thử và tiện ích của Radio Video Studio. Mọi script E2E đều tự
sinh media test bằng ffmpeg (trừ khi đã có sẵn) và chạy với binary
`target/release/radio-video-merger`.

## Chạy trong CI (`.github/workflows/ci.yml`)

| Script | Việc kiểm |
| --- | --- |
| `e2e_c3.py` | Bản xem thử 10 giây + chọn encoder (Ubuntu). |
| `e2e_c4.py` | Chế độ ghép nhiều video + hàng đợi nhiều job (Ubuntu). |
| `e2e_c5_relocate.py` | Chép exe sang thư mục trống, chạy độc lập + gói phát hành (Ubuntu, macOS). |

CI còn chạy `cargo clippy --all-targets -- -D warnings`, `cargo test --release`
và smoke test `--version` / `--check` trên Windows, Linux, macOS.

## Kiểm đơn vị JavaScript (chạy tay hoặc trước khi gửi PR)

```bash
python3 scripts/check_index_js.py
```

Kiểm cú pháp từng module ES trong `static/js/` bằng `node --check`, rồi chạy
thật các hàm thuần (ví dụ `formatBytes` hệ 1000: 784 300 B → `784.3 KB`,
5 000 000 000 B → `5 GB`).

## E2E chạy tay (cần ffmpeg + Python)

| Script | Việc kiểm |
| --- | --- |
| `e2e_v08_split_preview.py` | `/api/split-preview` + so điểm preview với điểm job thật cắt (≤ 0.05s). |
| `e2e_v08_ui.py` | Playwright: "5 GB", chia phần, Esc trả focus, `.to-top` ≥ 44px, lưu/mở dự án, nhãn ô nhập, `--help`. |
| `e2e_a1_audio_only.py` … `e2e_a3_storage.py` | Các bộ nghiệm thu theo giai đoạn A. |
| `e2e_b2_split.py`, `e2e_b2_ui.sh`, `e2e_b4_loop_trim.py`, `e2e_b4_ui.py` | Chia phần, trim audio, crossfade điểm nối. |
| `e2e_c2*.py`, `e2e_c3.py`, `e2e_c4.py`, `e2e_c5_relocate.py` | Template kênh, bản xem thử, hàng đợi, chạy độc lập. |
| `e2e_f2_*.py`, `e2e_f3_*.py`, `e2e_f4_assets.py` | API/tài liệu, ASR, ảnh bìa + caption. |
| `e2e_p1_projects.py`, `e2e_p2_cli.py` | Dự án và CLI headless. |
| `e2e_v04.py`, `e2e_viz_wave.py`, `e2e_verify_fixes.py`, `e2e_sweep.py` | Hồi quy tổng hợp, visualizer, quét lỗi. |
| `e2e_ui.py`, `e2e_ui_v2.sh`, `e2e_phase2.sh`, `e2e_phase3.sh`, `e2e_test.sh` | Các bộ UI/giai đoạn cũ. |

`e2e_p2_cli.py` dùng `psutil` để dò tiến trình ffmpeg (không đọc `/proc`), tự
thêm `.exe` trên Windows; thiếu `psutil` thì bỏ qua bước dò tiến trình.

## Tiện ích

| Script | Việc làm |
| --- | --- |
| `make_media.py` | Sinh bộ media test (`e2e_media/`). |
| `e2e_lib.py` | Thư viện dùng chung: POST multipart, chờ job, tải output, trích frame. |
| `refactor_compare.py`, `refactor_generate.py`, `refactor_shots.py` | So ảnh trước/sau khi tái cấu trúc giao diện. |
| `package_release.sh`, `package_refactor.sh`, `verify_release_assets.py` | Đóng gói và kiểm tài nguyên phát hành. |
| `ensure_server.sh` | Chạy server E2E trên cổng cố định. |
