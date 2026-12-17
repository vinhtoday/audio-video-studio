# Ghi chú tái cấu trúc — M2: video nền nối tiếp giữa các phần

> Ngày: 2026-12-17 · Bản 0.9.2 · Liên quan: `src/ffmpeg/{video,args}.rs`,
> `src/jobs/{run,filters,manifest,model,prepare}.rs`, `src/preview.rs`,
> `src/textover/{watermark,compose}.rs`, `src/routes/validate.rs`.

## Vấn đề

Khi chia phần (B2), mỗi phần dựng **video nền từ giây 0** của chuỗi lặp.
Audio thì đúng đoạn nhưng nền "quay lại" ở mỗi phần — ghép các phần lại xem
thì nền nhảy về đầu. Nhạc nền (bgm) may mắn không bị: bản trộn
`audio_mix.wav` trộn trên TOÀN BỘ timeline một lần rồi từng phần cắt đúng
đoạn (`-ss s_k`), nên pha nhạc vốn đã nối tiếp — nhưng không có gì kiểm chứng
điều đó và bản xem thử từng phần lại trộn theo cửa sổ riêng (dùng đúng pha
qua `MixWindow.bgm_offset`, giữ nguyên).

## Quy tắc M2

- Dòng thời gian đầu ra `T` = audio sau trim + nối. Phần k phủ `[s_k, e_k)`
  trên T (đúng điểm cắt thật — kể cả cắt tại im lặng hoặc kéo tay).
- Đơn vị lặp `U` = độ dài chuỗi video (sau ghép + xfade giữa clip) trừ
  `loop_crossfade_sec` **khi tuỳ chọn áp dụng** (`loop_crossfade_sec(D,
  requested)` trả `Some(f)`; chuỗi ngắn quá → crossfade tắt → `U = D`).
- Pha video của phần k: `φ_k = s_k mod U` (hàm thuần `ffmpeg::video_phase`).
  Phần k đọc chuỗi/lặp bắt đầu từ `φ_k` trong chu kỳ rồi lặp tiếp — như thể
  một video nền lặp liên tục bị cắt ra thành các phần.
- Nhạc nền: pha `bgm_k = s_k mod bgm_len` (`preview::bgm_phase`, tái dùng
  `MixWindow.bgm_offset` cho bản xem thử). Export vốn nối tiếp theo cấu
  trúc (trộn một lần rồi cắt); manifest giờ ghi lại `bgm_k` để đối chiếu.
- Hiệu ứng theo thời gian dùng đồng hồ TOÀN BỘ T (không reset mỗi phần):
  nhịp đổi góc của watermark di chuyển (`mod((t + s_k)/p, 4)`), seam
  crossfade (tự đúng vì pha dịch tại input). Thanh tiến độ có tuỳ chọn
  phạm vi `visuals.progress_scope`: `"part"` (mặc định — hành vi cũ, mỗi
  phần chạy 0→100%) hoặc `"overall"` (thanh chạy theo vị trí trên cả bài,
  phần k bắt đầu từ s_k). Phụ đề giữ nguyên cách dời về 0 theo từng phần.
- Chế độ ghép C4 (`video_per_audio` / `audio_per_video`): mỗi output là một
  job riêng với timeline riêng → φ = 0 ở phần đầu mỗi output, liên tục chỉ
  áp dụng giữa các phần của cùng một output (tự đúng, không cần xử lý).

## Cách dịch pha đã chọn — và hiệu năng

**Chọn: input seek `-ss φ_k` đặt TRƯỚC `-stream_loop -1 -i chain`.** Không
dựng lại video nền cho mỗi phần, không dựng file pha riêng:

- `ffmpeg` đọc file chuỗi/đơn vị lặp từ đúng pha φ_k (demuxer seek tới
  keyframe trước đó rồi decode-bỏ qua đúng φ), `-stream_loop -1` tiếp tục
  quặp về 0 và lặp vô hạn như thường — đã xác nghiệm bằng đo khung thật:
  `-ss 1.5 -stream_loop -1 -i base.mp4` cho ra `base[1.5..4)` rồi
  `base[0..0.5)` (khớp pixel RMS ≈ 1–2 so khung nguồn, khác hẳn khi sai pha).
- Chi phí dịch pha **chỉ tỉ lệ với φ** (bỏ giải mã từ keyframe trước φ,
  tối đa một chu kỳ lặp), không phụ thuộc độ dài phần hay số phần. Phần 1
  và tuỳ chọn tắt có φ = 0 → **không thêm `-ss`**, lệnh ffmpeg giữ nguyên
  hệt cũ (golden không đổi; 5 vector mới cho phần k ≥ 2).
- Phương án loại: dựng "đơn vị lặp lệch pha" riêng từng phần rồi `concat`
  với `inpoint` — đúng nghĩa đen nhưng thêm MỖI PHẦN một lần encode trung
  gian bằng đúng độ dài chu kỳ, tốn nhiều hơn cả chi phí bỏ giải mã, lại
  sinh file trung gian phải dọn.

## Điểm cắm trong pipeline

| Chỗ | Việc làm |
| --- | --- |
| `ffmpeg::video_phase(s, U, fps)` | Hàm thuần: `U` không xác định/≤ 0 → 0; `s < 1/fps` → 0; pha sát cuối chu kỳ (sai số dấu phẩy động kiểu 59.999 khi `s` là bội của `U`) → 0. Unit test: bội U, `s ≥ 10^5`, U có crossfade, U lạ. |
| `jobs/run.rs` (preset cố định) | `U_common = D_chuỗi_chung − f` khi crossfade áp dụng; mọi preset cố định dùng chung U nên **mọi preset có cùng φ_k** cho cùng phần k. |
| `jobs/filters.rs` (`prepare_original_chain`) | Chuỗi của preset "giữ nguyên gốc" được dựng **trước** phần đầu dở (tách khỏi `render_preset_original`) — cần độ dài chuỗi để tính φ ngay, kể cả khi "Tiếp tục" bỏ qua phần đã xong và phần dở là phần k ≥ 2. U tính theo chuỗi riêng của preset đó. |
| `ffmpeg/args.rs` (`build_final_args_tweaked`) | `AudioSegment.video_seek > 0` → đẩy `-ss φ` trước `-stream_loop -1 -i chain`; = 0 → không đụng lệnh cũ. |
| `jobs/filters.rs` (`build_overlay_spec`) | Watermark di chuyển nhận `time_offset = s_k` khi nền nối tiếp; thanh tiến độ dùng `timeline_total` (phạm vi `overall`). |
| `jobs/manifest.rs` | `ManifestPart.video_phase` + `bgm_phase`, `PartsManifest.continuous_background`; ghi **trước khi render** (job huỷ giữa chừng vẫn có đủ) qua `PartsManifest::update` — một khoá toàn cục serialise đọc→sửa→ghi vì các task render song song cùng chạm `parts.json`. |
| `preview.rs` | `options.preview.part` (chỉ cho `POST /api/preview`): cửa sổ đặt vào đầu phần N theo đúng `plan_splits_for_job` (đúng điểm tay/im lặng); pha nền tính trên chu kỳ của chuỗi bản xem thử (chuỗi xem thử chỉ dựng 11s đầu mỗi clip — pha tương đối, nhạc nền thì chính xác tuyệt đối nhờ `MixWindow`); `PreviewPlan.video_seek` đưa `-ss` vào pass cuối. |

## Tuỳ chọn và tương thích

- `split.continuous_background` — **mặc định `true`** (thay đổi hành vi so
  với bản ≤ 0.9.1). `serde(default = ...)`: project.json/template cũ không
  có trường vẫn đọc ra `true`. `false` = hành vi cũ (mỗi phần nền từ đầu).
- Cờ nằm trong options → nằm trong vân tay input của `parts.json` → **đổi
  cờ giữa hai lần chạy là không tiếp tục được** (route `resume` trả 400
  "Input đã đổi…"), tránh pha lẫn giữa các phần của cùng một job.
- `visuals.progress_scope` — `"part"` mặc định; giá trị lạ bị `validate`
  chặn 400.
- Golden: 101 vector cũ không đổi một ký tự; thêm 5 vector mới
  (`noi-tiep-nen/*` + watermark đồng hồ toàn cục) trong
  `tests/golden/{final_pass,filters}.json`.

## Kiểm thử

- Unit: `video_phase` (6 nhóm ca), `-ss` trước `-stream_loop`, watermark
  offset, `PreviewPlan.video_seek`, manifest serde (manifest 0.9.1 cũ đọc
  được, default 0/false). **516 pass, 0 fail; clippy `-D warnings` sạch.**
- E2E `scripts/e2e_m2_tiep_noi.py` — **60/60 PASS**:
  nền 4s có đồng hồ đếm + audio 25s + giới hạn 10s (3 phần): khung đầu
  phần 2/3 khớp bản KHÔNG chia tại s_2/s_3 (SSIM ≥ 0.9, kể cả lệch ±1
  khung), 3 khung đầu khác nhau từng đôi; tắt cờ → phần 2 như phần 1 (hành
  vi cũ); bgm chirp 8s: tần số trội đầu phần 2/3 khớp bản không chia tại
  s_k (±5%) và parts.json ghi đúng `bgm_k`; huỷ sau phần 1 → tiếp tục →
  từng phần khớp **framemd5 + md5 audio** lần chạy thẳng; vân tay đổi →
  400; `options.preview.part` render đúng tần số tại s_2, nền khác phần 1,
  phần không tồn tại → lỗi rõ.

---

# M3 — Thẻ tiêu đề từng phần khi chia (bản 0.9.3)

> Liên quan: `src/textover/part_title.rs` (mới), `src/jobs/{model,manifest,
> filters,run,post}.rs`, `src/routes/{staging,validate,misc}.rs`,
> `src/textover/compose.rs`, `src/ffmpeg/args.rs`, `static/js/part_title.js`
> (mới), `scripts/e2e_m3_{the_tieu_de,ui}.py`.

## Quy tắc

- Thẻ hiện ở `seconds` giây ĐẦU của mỗi phần khi chia ≥ 2 phần
  (`PartTitleOptions::active(total)`) — đồng hồ CỤC BỘ của phần (không phải
  dòng thời gian audio như chữ overlay M2): thẻ luôn tính t = 0..seconds.
- Thẻ kết hiện ở `[part_len − end_seconds, part_len)`, chỉ khi đủ chỗ
  (`part_len > seconds + end_seconds + 0.5` — tự bỏ ở phần ngắn), và KHÔNG có
  ở phần cuối.
- Nền: ảnh riêng phần (`per_part[].image_ref` → upload `part_image_<n>`) →
  ảnh dùng chung (`part_title_image`) → `blur_frame` (khung đầu) → `color`.
  Ảnh là input CUỐI của pass cuối (index 3 khi có logo, 2 khi không —
  `build_overlay_spec` tính đúng index cho graph).

## Cách dựng đã chọn (không render trước)

Filter trong pass cuối — không dựng file trung gian nào:

- **Ảnh**: `-loop 1 -t <độ dài phần> -i ảnh` — BẮT BUỘC `-loop 1`: ảnh tĩnh
  1 khung thì `fade=alpha` không có khung để chạy (xác nghiệm bằng ffmpeg
  thật). Sau đó `scale+crop` (cover theo preset) → `format=rgba` →
  `split=2` → 2 nhánh `fade in/out` theo cửa sổ thẻ đầu/thẻ kết → 2
  `overlay enable='between(t,…)'`.
- **blur_frame**: lấy chính dòng chính `[vpre]split=2` → nhánh
  `select='eq(n,0)',loop=loop=-1:size=1,setpts=N/(fps*TB)` (khung đầu lặp
  vô hạn) → `boxblur` + `eq=brightness=-0.15`.
- **color**: nguồn `color=c=0x…:s=WxH:r=fps` ngay trong filtergraph (như
  thanh tiến độ vẫn làm).
- **Chữ**: `drawtext` (textfile — nội dung không lọt vào filtergraph) tái
  dùng đúng bộ kiểu chữ overlay, `alpha='clip((t-st)/fade,0,1)*clip((en-t)/fade,0,1)'`.

BẢNG HỌC (đã trả giá bằng 3 lần E2E hỏng): **nhãn filtergraph phải nối
THẲNG vào filter đầu tiên** — `[ptv],drawtext` hoặc `[ptv][v0]` là cú pháp
SAI ("No such filter: ''"); đúng là `[ptv]drawtext…` hoặc `[ptv]null[v0];`.
Và `split` mà một nhánh không nối (không có thẻ kết) → "output unconnected"
— khi chỉ có thẻ đầu, KHÔNG split, fade thẳng `[ptbase]`.

## Thứ tự lớp

`compose_filter_complex`: `[0:v]` → pre_scale → **thẻ (base + 2 overlay +
chữ thẻ)** → chain (chữ overlay/phụ đề) → visualizer → thanh tiến độ →
watermark logo. Thẻ nằm DƯỚI mọi lớp chữ/hiệu ứng nên không che watermark —
đúng thứ tự đề bài.

## Tiêu đề dùng chung

`jobs::part_title_of(options, uploads, part)` — thứ tự: tiêu đề riêng của
phần → câu phụ đề đầu (`cues_from_srt`, giao trong `[s_k, e_k)`), cắt ≤ 60
ký tự tại ranh giới từ. Dùng cho thẻ, caption (`{tieu_de_phan}`), ảnh bìa
và `{danh_sach_phan}` (tính MỘT lần theo preset trong `run.rs`, kể cả khi
resume bỏ qua phần đã xong).

## Ảnh bìa từng phần

`thumbnail.per_part` → `generate_thumbnail` với `at_sec = seconds/2` —
khung GIỮA thẻ (thẻ đã burn vào video) = đúng thiết kế thẻ (ảnh + chữ),
không cần render riêng.

## Kiểm thử

Golden: 105 vector cũ KHÔNG đổi một ký tự (bật thẻ không đổi lệnh của tuỳ
chọn khác — thẻ tắt = `part_card: None`); 4 vector mới cho 3 kiểu nền +
tiêu đề riêng. E2E `e2e_m3_the_tieu_de.py` (52) + Playwright
`e2e_m3_ui.py` (24) — xem `RELEASE-0.9.3.md`.
