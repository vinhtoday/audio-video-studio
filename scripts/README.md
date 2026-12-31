# Thư mục `scripts/`

Các script kiểm thử và tiện ích của Radio Video Studio. Mọi script E2E đều
tự sinh media test bằng ffmpeg khi thiếu (clone sạch chạy được ngay) và chạy
với binary `target/release/radio-video-merger` (build trước bằng
`cargo build --release`).

## Thứ tự chạy bộ media

Từ 0.10, các script tự gọi `make_media.py` + `e2e_lib.ensure_media()` khi
thấy thiếu — **không cần chạy tay**. Muốn chuẩn bị sẵn (vd để nhiều script
dùng chung, hoặc chạy offline lần đầu):

```bash
python3 scripts/make_media.py   # bộ legacy: e2e_media/legacy/{clip1.mp4, radio8s.mp3, gray.mp4…}
# e2e_media/ gốc (v1.mp4, v2.mp4, a30s.wav, bg.mp4, logo.png, cover.jpg, font.ttf)
#    được sinh tự động bởi e2e_lib.ensure_media() khi script E2E khởi động.
```

Thư mục đổi được bằng biến môi trường: `RVM_E2E_MEDIA` (bộ gốc) và
`RVM_E2E_MEDIA_LEGACY` (bộ legacy) — xem bảng biến trong SETUP.md.

## Chạy trong CI (`.github/workflows/ci.yml`)

| Script | Việc kiểm | Runner |
| --- | --- | --- |
| `e2e_batch.py` | CLI nhiều dự án, dừng/tiếp tục, trùng tên, LUFS, MP3 và MP4 | ubuntu-24.04 |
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

## Kiểm đơn vị JavaScript (chạy tay hoặc trước khi gửi PR)

```bash
python3 scripts/check_index_js.py   # node --check 25+ module + chạy hàm thuần
node scripts/auto_test.mjs          # hàm thuần auto.js (tóm tắt, ước tính…)
```

## E2E chạy tay (cần ffmpeg + Python; Playwright cho các script UI)

| Script | Việc kiểm |
| --- | --- |
| `e2e_ui_front.py` | Playwright 0.9.1+0.10: định dạng thời lượng, trang Cơ bản ≤ 2500px, nút "Tiếp tục" hiện < 1s, tự mở rộng thẻ Hàng đợi + toast "Đã huỷ — N/M phần xong" kèm nút Tiếp tục. |
| `e2e_ui_k3.py` | Playwright K1–K3: chiến lược chia, tier dung lượng, ước tính, tóm tắt tự động. |
| `e2e_m2_ui.py` | Playwright M2: công tắc "video nền nối tiếp", ô "Xem thử từ phần N", phạm vi thanh tiến độ. |
| `e2e_m3_ui.py` | Playwright M3: nhóm thẻ tiêu đề từng phần, bảng tiêu đề/ảnh, lớp xem trước. |
| `e2e_v08_split_preview.py` | `/api/split-preview` + so điểm preview với điểm job thật cắt (≤ 0.05s). |
| `e2e_v08_ui.py` | Playwright: "5 GB", chia phần, Esc trả focus, `.to-top` ≥ 44px, lưu/mở dự án. |
| `e2e_a1_audio_only.py` … `e2e_a3_storage.py` | Các bộ nghiệm thu giai đoạn A. |
| `e2e_b2_split.py`, `e2e_b2_ui.sh`, `e2e_b4_loop_trim.py`, `e2e_b4_ui.py` | Chia phần, trim audio, crossfade điểm nối. |
| `e2e_c2*.py` | Template kênh + BGM. |
| `e2e_f2_api_doc.py`, `e2e_f2_body_limits.py`, `e2e_f2_control.py` | API đối chiếu README.md/OpenAPI, trần body, cấu hình runtime. |
| `e2e_f3_asr.py`, `e2e_f3_ui_asr.py` | ASR (Whisper) backend + giao diện. |
| `e2e_f4_assets.py` | Ảnh bìa + caption + ghi công. |
| `e2e_p1_projects.py`, `e2e_p2_cli.py` | Dự án và CLI headless. |
| `e2e_m2_tiep_noi.py` | M2: video/nhạc nền nối tiếp giữa các phần — so khung giữa các phần. |
| `e2e_m3_the_tieu_de.py` | M3: thẻ tiêu đề từng phần — màu nền, ảnh bìa riêng, caption, resume. |
| `e2e_autosub.py`, `e2e_long.py`, `e2e_multiaudio.py` | Phụ đề tự động, job dài, nhiều audio. |
| `e2e_v04.py`, `e2e_viz_wave.py`, `e2e_verify_fixes.py`, `e2e_sweep.py`, `e2e_review_probe.py`, `e2e_deep_*.py` | Hồi quy tổng hợp, visualizer, quét lỗi. |
| `e2e_ui.py`, `e2e_ui_v2.sh`, `e2e_phase2.sh`, `e2e_phase3.sh`, `e2e_test.sh` | Các bộ UI/giai đoạn cũ. |

Script UI cần `pip install playwright && playwright install chromium`.
`e2e_p2_cli.py` dùng `psutil` để dò tiến trình ffmpeg; thiếu thì bỏ qua bước
dò (không fail).

## Tiện ích

| Script | Việc làm |
| --- | --- |
| `make_media.py` | Sinh bộ media legacy (`e2e_media/legacy/`), idempotent. |
| `e2e_lib.py` | Thư viện dùng chung: POST multipart, chờ job, tải output, trích frame, `ensure_media()` / `ensure_legacy_media()`. |
| `refactor_compare.py`, `refactor_generate.py`, `refactor_shots.py` | So ảnh trước/sau khi tái cấu trúc giao diện. |
| `package_release.sh`, `package_refactor.sh`, `verify_release_assets.py` | Đóng gói và kiểm tài nguyên phát hành. |
| `ensure_server.sh` | Chạy server E2E trên cổng cố định. |
| `win_smoke.ps1` | Smoke test bản phát hành Windows (PowerShell 5.1 như máy người dùng). |
| `auto_test.mjs`, `check_index_js.py` | Kiểm đơn vị JavaScript. |
