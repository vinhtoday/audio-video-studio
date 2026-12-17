# Bản 0.9.2 — Video nền nối tiếp giữa các phần (M2)

**Ngày 17/12/2026 · Thay đổi HÀNH VI MẶC ĐỊNH** so với bản 0.9.1 và trước đó.

## Video nền nối tiếp giữa các phần (mặc định BẬT)

Trước đây, khi chia phần (audio dài hơn giới hạn nền tảng), **mỗi phần dựng
video nền lại từ giây 0** — ghép các phần lại xem thì nền "nhảy về đầu" ở
mỗi phần. Từ bản này, phần k bắt đầu **đúng chỗ phần k-1 kết thúc**, như thể
một video nền lặp liên tục bị cắt ra thành các phần:

- Pha video của phần k: `φ_k = s_k mod U` với `s_k` là điểm bắt đầu thật của
  phần trên dòng thời gian audio (kể cả khi cắt tại đoạn im lặng hoặc kéo
  tay), `U` là đơn vị lặp (độ dài chuỗi video trừ crossfade điểm nối nếu
  có). Phần k đọc chuỗi/lặp từ φ_k rồi lặp tiếp bình thường.
- Phần 1 (φ = 0) và mọi job không chia phần: **lệnh ffmpeg không đổi**.
- Nhạc nền vốn đã nối tiếp theo cấu trúc trộn (trộn một lần cả timeline rồi
  từng phần cắt đúng đoạn); bản xem thử từng phần trộn theo cửa sổ với đúng
  pha (`bgm_k = s_k mod độ dài nhạc nền`).
- Hiệu ứng theo thời gian chạy theo đồng hồ TOÀN BỘ audio khi nền nối tiếp:
  nhịp đổi góc của watermark di chuyển, mốc thanh tiến độ (tuỳ chọn phạm vi
  `visuals.progress_scope` = `part` (mặc định, mỗi phần 0→100%) hoặc
  `overall` (chạy theo vị trí trên cả bài)); phụ đề giữ nguyên cách dời về
  0 theo từng phần.
- Hiệu năng: dịch pha bằng input seek `-ss φ_k` trước `-stream_loop -1` —
  chi phí chỉ tỉ lệ với φ (bỏ giải mã tối đa một chu kỳ lặp), không dựng lại
  video nền cho mỗi phần. Chi tiết kỹ thuật: `docs/REFACTOR_NOTES.md`.

### Tuỳ chọn

| Tuỳ chọn | Mặc định | Ý nghĩa |
| --- | --- | --- |
| `split.continuous_background` | **`true`** | Nền nối tiếp giữa các phần. `false` = hành vi cũ (mỗi phần nền từ đầu). project.json/template cũ không có trường vẫn đọc ra `true`. |
| `visuals.progress_scope` | `"part"` | Phạm vi thanh tiến độ khi chia phần: `part` hoặc `overall`. |
| `options.preview.part` (chỉ `POST /api/preview`) | — | Xem thử 10 giây đầu của một phần chia với đúng pha nền + pha nhạc nền. |

Giao diện: công tắc **"Video nền nối tiếp giữa các phần"** trong nhóm
*Cắt cụt / chia phần* (Nâng cao), nhãn tương ứng trong thẻ **Tóm tắt tự
động**, ô chọn **"Xem thử từ phần N"** cạnh nút Xem thử 10 giây.

### Tiếp tục sau khi huỷ

`parts.json` giờ lưu thêm `video_phase` (φ_k), `bgm_phase` (bgm_k) của từng
phần và cờ `continuous_background`. "Tiếp tục các phần chưa xong" cho ra
kết quả **không khác gì lần chạy thẳng** (đã kiểm bằng so sánh framemd5 từng
phần). **Đổi cờ (hoặc tuỳ chọn bất kỳ) giữa hai lần chạy → không tiếp tục
được** — vân tay input đổi, route trả 400 yêu cầu tạo job mới.

### Kiểm thử

- 516 unit test (thêm: pha video theo chu kỳ lặp, `-ss` đứng trước
  `-stream_loop`, đồng hồ watermark toàn cục, manifest mới đọc được bản cũ);
  `cargo clippy --all-targets -- -D warnings` sạch.
- Golden: 101 vector cũ **không đổi một ký tự** (phần 1 giữ nguyên lệnh);
  thêm 5 vector mới cho phần k ≥ 2 có `-ss φ`.
- E2E mới `scripts/e2e_m2_tiep_noi.py` — 60 kiểm: khung đầu phần 2/3 khớp
  bản KHÔNG chia tại s_2/s_3 (SSIM ≥ 0.9) với nền có đồng hồ đếm thời gian;
  3 khung đầu của 3 phần khác nhau từng đôi (lỗi cũ: giống hệt nhau); nhạc
  nền quét tần số: tần số trội đầu phần 2/3 khớp bản không chia (±5%);
  huỷ sau phần 1 → Tiếp tục → nội dung từng phần khớp tuyệt đối; xem thử
  từ phần N đúng pha; giá trị tuỳ chọn lạ bị chặn 400.

### Nâng cấp

Không cần làm gì: bản nâng cấp tự bật nền nối tiếp (mặc định mới). Muốn giữ
hành vi cũ thì tắt **"Video nền nối tiếp giữa các phần"** hoặc gửi
`"split": {"continuous_background": false}`. Job chia phần bị huỷ từ bản cũ
("Tiếp tục" trước khi nâng cấp) vẫn tiếp tục được như cũ nếu input không đổi.
