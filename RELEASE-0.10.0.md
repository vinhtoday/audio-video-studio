# Radio Video Studio 0.10.0

Bản 0.10.0 khoá các tính năng đã ra mắt từ 0.9.1–0.9.3 thành hành vi chuẩn,
bổ sung tiện ích "Tiếp tục" rõ ràng hơn và sửa hẳn lỗi CI/Release trên
macOS. Ai nâng cấp từ 0.9.0 trở về trước cần đọc mục **Hành vi mặc định mới**
bên dưới.

## Hành vi mặc định mới: video nền và nhạc nền nối tiếp giữa các phần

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

## Thẻ tiêu đề và ảnh bìa từng phần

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

## Nút "Tiếp tục các phần chưa xong" thông minh hơn

Job bị **huỷ/lỗi mà đã có ≥ 1 phần hoàn tất** → app tự **mở rộng thẻ Hàng
đợi**, **cuộn tới đúng job đó** và hiện toast **"Đã huỷ — N/M phần xong"**
kèm nút **"Tiếp tục"** (nút luôn nhìn thấy được ngay trong 1 giây, không nằm
trong phần đang thu gọn). Bấm "Tiếp tục" — trên thẻ job hoặc trong toast —
job chạy nốt đúng các phần còn thiếu, phần đã xong không render lại.

## Giới hạn theo nền tảng

Đủ bảng giới hạn thời lượng theo nền tảng (TikTok 10 phút, Reels/Shorts 3
phút, Facebook 90 phút, YouTube 12 giờ, v.v.), tuỳ chỉnh được từng preset
qua `PUT /api/preset-limits` (giây, tính bằng đơn vị GB thập phân khi gắn
dung lượng). Giới hạn là **mặc định khuyến nghị**, không ép: audio dài hơn
giới hạn sẽ được **chia phần** (xem dưới) trừ khi tắt chia.

## Chiến lược chia phần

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

## Khác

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
