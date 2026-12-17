# Bản 0.9.3 — Thẻ tiêu đề từng phần khi chia (M3)

**Ngày 17/12/2026.**

## Thẻ tiêu đề từng phần (mặc định TẮT)

Khi chia phần (≥ 2 phần), thẻ tiêu đề hiện ở `options.part_title.seconds`
giây đầu của MỖI phần (mặc định 3 giây, 1–10), mờ vào/ra theo `fade`
(0–1.5 giây, mặc định 0.4):

- **Nền thẻ** `bg.kind`: `image` — ảnh dùng chung (field
  `part_title_image`) hoặc ảnh riêng từng phần (`part_image_<index>`,
  tham chiếu qua `per_part[].image_ref`); `blur_frame` — khung đầu của
  phần, làm mờ + tối; `color` — màu đặc. Ảnh PNG/JPG/WEBP ≤ 10 MB, kiểm
  bằng ffprobe. Nền phủ kín khung (cover) theo từng preset.
- **Chữ thẻ** dùng đúng bộ kiểu chữ overlay (`options.text`: font/cỡ/màu/
  viền/viết hoa), tự xuống dòng (tiếng Việt có dấu), nằm trong vùng an
  toàn của preset. Mẫu `text_template` (mặc định
  `{ten} — Phần {phan}/{tong_phan}`) với biến `{ten}` `{phan}`
  `{tong_phan}` `{phan_truoc}` `{phan_sau}` `{tieu_de_phan}`;
  đệm số phần theo tổng phần (10+ phần → `02`, 100+ → `002`).
- **Tiêu đề tự động** `auto_titles`: `"off"` (mặc định) | `"first_cue"` —
  lấy câu phụ đề đầu của phần (từ SRT/ASR), cắt ≤ 60 ký tự tại ranh giới
  từ; thiếu thì dùng mẫu.
- **Thẻ kết** `end_card` (mặc định "Xem tiếp Phần {phan_sau}") hiện ở cuối
  mỗi phần TRỪ phần cuối, tự bỏ khi phần quá ngắn để không chồng thẻ đầu.
- **Ảnh bìa từng phần** `thumbnail.per_part` — `<tên>_phanNN.jpg` lấy
  khung GIỮA thẻ (đúng thiết kế thẻ: ảnh + chữ), thay cho khung tự chọn.
  Nhãn "Phần i/n" cũ vẫn dùng được, độc lập.
- **Caption/hashtag** thêm biến `{tieu_de_phan}` `{phan}` `{tong_phan}`
  `{phan_truoc}` `{phan_sau}` `{danh_sach_phan}` (mỗi dòng
  "Phần n/N — tiêu đề", dán được vào bình luận ghim); giới hạn ký tự theo
  nền tảng giữ nguyên.
- Thứ tự lớp: video nền → thẻ tiêu đề/thẻ kết → chữ overlay/phụ đề →
  watermark → visualizer/thanh tiến độ — **thẻ không che watermark**.

## API / lưu trữ

- Multipart mới: `part_title_image` (1 ảnh), `part_image_<index>` (nhiều).
- `/api/split-preview` nhận thêm field `subtitle` (tuỳ chọn) và trả thêm
  `titles` — tiêu đề đề xuất từng phần (câu phụ đề đầu, ≤ 60 ký tự).
- project.json lưu tham chiếu tương đối trong `media/` (`part_title_image`,
  `part_images["part_image_<n>"]`); template kênh chỉ lưu thiết kế (không
  lưu ảnh riêng từng phần).

## Giao diện

- **Cơ bản**: khối chỉ hiện khi số phần ≥ 2 — 1 công tắc "Thẻ tiêu đề
  từng phần", ô mẫu tiêu đề, nút chọn ảnh dùng chung.
- **Nâng cao**: nhóm riêng với thời lượng, fade, vị trí, nền, ảnh dùng
  chung, tiêu đề tự động, thẻ kết, ảnh bìa từng phần và **bảng từng phần**
  (số, khoảng thời gian, ô tiêu đề sửa được, chọn/kéo-thả ảnh riêng).
- Chọn một hàng → **lớp CSS** trên khung xem trước hiện đúng thẻ của phần
  đó (nền + chữ + vị trí); nút "Xem thử từ phần N" (0.9.2) dựng thẻ thật.
- Thẻ tóm tắt tự động ghi "Thẻ tiêu đề: N giây đầu mỗi phần".

## Dựng (hiệu năng)

Thẻ dựng bằng filter ngay trong pass cuối — không render trước video:
ảnh nền là input riêng `-loop 1 -t <độ dài phần>` (bắt buộc `-loop 1`:
ảnh tĩnh 1 khung thì fade alpha không có khung để chạy), `overlay` với
`enable='between(t,0,seconds)'`, mờ bằng `fade=alpha`. Chỉ các phần có
thẻ mới thêm input/lọc; **bật thẻ không đổi lệnh của các tuỳ chọn khác**
(golden: 105 vector cũ không đổi, 4 vector mới cho thẻ). Chi tiết kỹ
thuật: `docs/REFACTOR_NOTES.md`.

## Kiểm thử

- 522 unit test (thêm: thay biến tiếng Việt + đệm số, cắt 60 ký tự tại
  ranh giới từ, tự xuống dòng, graph 3 kiểu nền, không split khi không có
  thẻ kết, drawtext kiểu chữ overlay, serde project cũ); `cargo clippy
  --all-targets -- -D warnings` sạch.
- E2E `scripts/e2e_m3_the_tieu_de.py` — **52 kiểm PASS**: audio 25s /
  giới hạn 10s (3 phần), ảnh đỏ phần 2 / xanh lá phần 3 / xanh dương dùng
  chung phần 1 — khung giây 1 có màu trội đúng; khung giây
  `seconds`+1 giống hệt bản không bật thẻ; thẻ kết có ở phần 1–2, không
  có ở phần cuối; 3 ảnh bìa .jpg riêng, khác nhau; caption .txt có
  `{danh_sach_phan}` + `{tieu_de_phan}` đúng; chỉ khác tiêu đề (cùng nền)
  ảnh bìa vẫn khác nhau (chữ thẻ khác nhau); `auto_titles=first_cue` lấy
  đúng câu phụ đề đầu; tiếp tục sau khi huỷ ra nội dung từng phần giống
  hệt lần chạy thẳng (framemd5); 400 cho ảnh > 10 MB / đuôi lạ / kind=
  image không có ảnh / seconds ngoài khoảng / tham chiếu ảnh không có
  file; `/api/split-preview` trả đúng tiêu đề từng phần.
- Playwright `scripts/e2e_m3_ui.py` — **24 kiểm PASS**: nhóm thẻ đúng
  điều kiện hiện/ẩn theo số phần; bảng 3 hàng; tải ảnh riêng + ảnh dùng
  chung; lớp xem trước đúng tiêu đề; payload `/api/preview` mang đúng
  `part_title` + `per_part` + ảnh `part_image_N`; trang Cơ bản ≤ 2500px;
  mobile 375px không tràn ngang; không lỗi console.
