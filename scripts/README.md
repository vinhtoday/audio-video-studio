# Script kiểm thử (E2E) — Radio Video Studio

Mọi script chạy từ **thư mục gốc repo** (nơi có `Cargo.toml`), sau khi đã build:

```bash
cargo build --release
python3 scripts/e2e_c3.py        # ví dụ
```

CI (`.github/workflows/ci.yml`) chạy bộ C3+C4+C5 trên ubuntu và C5 trên macOS
sau mỗi push/PR — media test tự sinh bằng ffmpeg, không cần máy phát triển.

## Bộ E2E đang bảo trì (khớp các mục README)

| Script | Kiểm gì | Cần |
| --- | --- | --- |
| `e2e_a1_audio_only.py` · `e2e_a2_output_name.py` · `e2e_a3_storage.py` | tách MP3, tên sản phẩm, giới hạn kho | server đang chạy ở `RVM_E2E_BASE` (mặc định :3201) |
| `e2e_b2_split.py` · `e2e_b4_loop_trim.py` · `e2e_c2.py` · `e2e_c3.py` · `e2e_c4.py` | chia phần, loop mượt + trim, template/BGM, xem thử + encoder, chế độ ghép + hàng đợi | tự khởi server riêng (cổng 3204/3205/3213/3214), cần binary `target/release/radio-video-merger` |
| `e2e_c5_relocate.py` | đóng gói + chép exe sang thư mục khác, `--check`, thiếu ffmpeg, zip. Phần "thiếu ffmpeg": 6a luôn chạy (RVM_FFMPEG_PATH trỏ file hỏng); 6b chỉ áp dụng trên máy không tự tải được ffmpeg (máy có mạng → app tự tải, 6b bỏ qua) | `zip`/`unzip`, `ffmpeg` trong PATH |
| `e2e_templates.py` · `e2e_autosub.py` · `e2e_sweep.py` · `e2e_verify_fixes.py` · `e2e_multiaudio.py` | template, phụ đề tự động (cần mạng + khoá z.ai), quét preset, sửa lỗi cụ thể, nhiều audio | server đang chạy (`RVM_BASE`, mặc định :3000) |
| `e2e_b4_ui.py` · `e2e_c2_ui.py` | giao diện thật (Playwright Chromium). `e2e_c2_ui.py` kiểm cả pill "N job đang chạy" trên header (bấm Xuất → hiện ≥ 1 trong 1 giây, bấm Huỷ → về 0 trong 1 giây, khớp thẻ hàng đợi) và slug template có Đ/đ | `pip install playwright && playwright install chromium` |
| `package_release.sh` | đóng gói 1 bản phát hành (dùng bởi release.yml) | bash, `zip`/`tar` |
| `verify_release_assets.py` | kiểm 4 gói phát hành: đủ 5 file + bit +x (dùng bởi job verify của release.yml) | python3 |
| `make_media.py` | sinh media test cho bộ cũ | ffmpeg |
| `check_index_js.py` | cú pháp JS của `static/index.html` + kiểm đơn vị hàm JS thuần (hiện: `sanitizeSlugCtpl` — "Kênh Radio Đêm" → `kenh-radio-dem`) | `node` |

## Biến môi trường

- `RVM_BASE` / `RVM_E2E_BASE` — địa chỉ server mặc định cho script không tự khởi server.
- `RVM_E2E_MEDIA` — thư mục media test (mặc định `<repo>/e2e_media`, tự sinh khi thiếu bằng ffmpeg; không commit). Máy thiếu Pillow hoặc font hệ thống thì `logo.png`/`cover.jpg`/`font.ttf` được bỏ qua với cảnh báo — chỉ bộ C2/C4-UI cần các file này.
- `RVM_E2E_MEDIA_LEGACY` — thư mục media cho bộ cũ (mặc định `<repo>/e2e_media/legacy`, sinh bằng `make_media.py`).
- `RVM_E2E_*_PORT` — cổng của server riêng từng bộ (3204, 3205, 3213, 3214…).

## Bộ cũ (giai đoạn 0.4, giữ làm lịch sử)

`e2e_test.sh`, `e2e_phase2.sh`, `e2e_phase3.sh`, `e2e_ui_v2.sh`, `e2e_b2_ui.sh`, `e2e_ui.py`,
`e2e_v04.py`, `e2e_viz_wave.py`, `e2e_deep_*.py` dùng `agent-browser`/`ensure_server.sh` và một số
đường dẫn còn tính theo máy phát triển — có thể cần chỉnh trước khi chạy.
