# Ghi chú tách module `src/` (0.9.0)

Bản 0.9.0 tách các file nguồn lớn thành module nhỏ để dễ bảo trì, **không đổi
hành vi**: API, tên trường `project.json`, lệnh ffmpeg và giao diện giữ nguyên
như 0.8.0. Mọi module con có test đi kèm; test golden chốt 431 lệnh ffmpeg.

## Trước → sau

| File cũ (0.8.0) | Dòng | Sau tách (0.9.0) | File | Dòng (gồm test) |
| --- | ---: | --- | ---: | ---: |
| `src/ffmpeg.rs` | 3.471 | `src/ffmpeg/{mod,args,audio,probe,progress,sidecar,video}.rs` + test | 12 | 3.667 |
| `src/jobs.rs` | 4.775 | `src/jobs/{mod,model,prepare,queue,run,filters,post,cleanup,srt}.rs` + test | 16 | 5.247 |
| `src/routes.rs` | 2.682 | `src/routes/{mod,jobs,projects,library,misc,settings,staging,templates,validate,project_inputs,asr}.rs` + test | 14 | 4.204 |
| `src/project.rs` | 2.321 | `src/project/{mod,schema,store,validate}.rs` + test | 7 | 1.365 |
| `src/textover.rs` | 2.307 | `src/textover/{mod,compose,escape,font,layout,options,subtitle,text,watermark}.rs` + test | 17 | 2.515 |

Tổng `src/` sau tách: **33.274 dòng** (gồm test trong file). Số dòng tăng so
với bản cũ một phần do test tách ra file riêng và boilerplate module; logic
sản phẩm không tăng.

## Nguyên tắc

- Mỗi module sản phẩm **≤ 800 dòng**; test đặt cạnh module (`*_tests.rs`) hoặc
  trong module nếu ngắn.
- API public của module giữ nguyên để `main.rs` và các route không phải đổi.
- Không đổi tên trường JSON, đường dẫn API, hay thứ tự tham số ffmpeg — test
  golden `tests/golden/*.json` (431 case) và OpenAPI `docs/openapi.json` chốt
  hành vi trước/sau.

## Nghiệm thu

- `cargo build --release`: 0 warning.
- `cargo clippy --all-targets -- -D warnings`: sạch.
- `cargo test --release`: **469 pass / 0 fail** (1 ignored).
- Test golden: 431 lệnh ffmpeg, 4 file vector, so trước/sau giống hệt.
- OpenAPI trước/sau trùng từng byte; E2E `c3`/`c4`/`c5_relocate` pass.

## Việc tiếp theo (ngoài phạm vi 0.9.0)

Một số file vẫn trên 800 dòng và là ứng viên cho đợt tách sau:

| File | Dòng | Gợi ý |
| --- | ---: | --- |
| `src/control.rs` | 1.060 | tách `openapi`, `capabilities`, `sse` |
| `src/asr.rs` | 977 | tách `download`, `model`, `transcribe` |
| `src/preview.rs` | 872 | tách `preview_jobs` khỏi handler |
| `src/subtitle.rs` | 853 | tách parse SRT/VTT khỏi render |
| `src/naming.rs` | 807 | tách parse mẫu khỏi sanitize |

Các file này chưa gây khó bảo trì vì đã có test bao phủ; chỉ nên tách khi có
nhu cầu sửa logic lớn, tránh đổi hành vi không cần thiết.
