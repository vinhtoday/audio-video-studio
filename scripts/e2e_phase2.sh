#!/bin/bash
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SCRIPTS="$ROOT/scripts"
# E2E test GIAI ĐOẠN 2: chạy server thật, upload qua HTTP (đường Caddy :81 như
# preview domain), render đa preset + xfade + zip, kiểm tra output bằng ffprobe.
set -u

BASE=${BASE:-http://127.0.0.1:81}
MEDIA=$ROOT/e2e_media/legacy
rm -rf "$MEDIA"; mkdir -p "$MEDIA"

echo "=== 1. Đảm bảo server chạy (build mới) ==="
bash $SCRIPTS/ensure_server.sh

echo ""
echo "=== 2. Tạo media mẫu ==="
# 3 clip KHÁC kích thước + KHÁC độ dài để test chuẩn hoá + concat:
#  - clip1: 640x360 (16:9), 4s
#  - clip2: 480x480 (1:1), 3s
#  - clip3: 1280x720 (16:9), 5s
ffmpeg -y -hide_banner -loglevel error \
  -f lavfi -i "testsrc2=size=640x360:rate=30:duration=4" \
  -f lavfi -i "sine=frequency=440:duration=4" \
  -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac "$MEDIA/clip1.mp4"
ffmpeg -y -hide_banner -loglevel error \
  -f lavfi -i "testsrc2=size=480x480:rate=25:duration=3" \
  -f lavfi -i "sine=frequency=330:duration=3" \
  -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac "$MEDIA/clip2.mp4"
ffmpeg -y -hide_banner -loglevel error \
  -f lavfi -i "testsrc2=size=1280x720:rate=24:duration=5" \
  -f lavfi -i "sine=frequency=550:duration=5" \
  -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac "$MEDIA/clip3.mp4"
# Audio radio 12s (chuỗi 12s clip - 2 transition 0.5s = 11s → lặp ~1.1 lần)
ffmpeg -y -hide_banner -loglevel error \
  -f lavfi -i "sine=frequency=880:duration=12" \
  -ac 2 -c:a libmp3lame -b:a 128k "$MEDIA/radio12s.mp3"
echo "Clips + radio OK"

echo ""
echo "=== 3. GET /api/presets ==="
curl -s "$BASE/api/presets" | python3 -c "
import json,sys
d = json.load(sys.stdin)
ps = d['presets']
print(f'{len(ps)} preset:')
for p in ps:
    dims = f\"{p['width']}x{p['height']}\" if p.get('width') else '-'
    sz = ' có' if p.get('safe_zone') else ' không'
    md = p.get('max_duration_sec') or '-'
    print(f\"  {p['id']:14} {dims:10} {p['ratio']:5} max={md} safe-zone={sz}\")
"

echo ""
echo "=== 4. Test A: 3 clip + 3 preset (tiktok/fb_4x5/x_16x9), fit=pad, xfade 0.5s ==="
OPTS_A='{"volume":80,"fade_out":1,"fast_mode":false,"fit_mode":"pad","xfade_duration":0.5,"xfade_transition":"fade","presets":[{"id":"tiktok_9x16"},{"id":"fb_feed_4x5"},{"id":"x_16x9"}]}'
JOB_A=$(curl -s -X POST "$BASE/api/jobs" \
  -F "videos=@$MEDIA/clip1.mp4" \
  -F "videos=@$MEDIA/clip2.mp4" \
  -F "videos=@$MEDIA/clip3.mp4" \
  -F "audio=@$MEDIA/radio12s.mp3" \
  -F "options=$OPTS_A" \
  | sed 's/.*"job_id":"\([^"]*\)".*/\1/')
echo "job: $JOB_A"
for i in $(seq 1 240); do
  S=$(curl -s "$BASE/api/jobs/$JOB_A" | sed 's/.*"status":"\([^"]*\)".*/\1/')
  [ "$S" = "done" ] || [ "$S" = "error" ] || [ "$S" = "cancelled" ] && break
  sleep 1
done
echo "trạng thái: $S"
curl -s "$BASE/api/jobs/$JOB_A" | python3 -m json.tool | head -40

echo ""
echo "--- Download zip ---"
curl -s -o "$MEDIA/out_A.zip" "$BASE/api/jobs/$JOB_A/download"
ls -la "$MEDIA/out_A.zip"
unzip -l "$MEDIA/out_A.zip" | head -10
echo "--- Kiểm tra từng file trong zip ---"
cd "$MEDIA" && rm -rf zA && mkdir zA && cd zA && unzip -q ../out_A.zip
for f in */*.mp4 *.mp4; do
  [ -f "$f" ] || continue
  echo "$f:"
  ffprobe -v error -select_streams v:0 -show_entries stream=width,height,r_frame_rate -show_entries format=duration -of csv "$f"
done
cd $ROOT

echo ""
echo "=== 5. Test B: 2 clip + preset blur + custom 500x500, fit=blur, không xfade ==="
OPTS_B='{"volume":100,"fade_out":0,"fast_mode":false,"fit_mode":"blur","xfade_duration":0,"presets":[{"id":"ig_feed_1x1"},{"id":"custom","custom_width":500,"custom_height":500}]}'
JOB_B=$(curl -s -X POST "$BASE/api/jobs" \
  -F "videos=@$MEDIA/clip1.mp4" \
  -F "videos=@$MEDIA/clip3.mp4" \
  -F "audio=@$MEDIA/radio12s.mp3" \
  -F "options=$OPTS_B" \
  | sed 's/.*"job_id":"\([^"]*\)".*/\1/')
for i in $(seq 1 240); do
  S=$(curl -s "$BASE/api/jobs/$JOB_B" | sed 's/.*"status":"\([^"]*\)".*/\1/')
  [ "$S" = "done" ] || [ "$S" = "error" ] || [ "$S" = "cancelled" ] && break
  sleep 1
done
echo "trạng thái: $S"
curl -s -o "$MEDIA/out_B_ig.mp4" "$BASE/api/jobs/$JOB_B/download/ig_feed_1x1"
curl -s -o "$MEDIA/out_B_custom.mp4" "$BASE/api/jobs/$JOB_B/download/custom_500x500"
for f in "$MEDIA/out_B_ig.mp4" "$MEDIA/out_B_custom.mp4"; do
  echo "$f:"
  ffprobe -v error -select_streams v:0 -show_entries stream=width,height -show_entries format=duration -of csv "$f"
done

echo ""
echo "=== 6. Test C: giữ nguyên gốc + 2 clip cùng kích thước (phải OK) ==="
ffmpeg -y -hide_banner -loglevel error \
  -f lavfi -i "testsrc2=size=640x360:rate=30:duration=3" \
  -c:v libx264 -preset veryfast -pix_fmt yuv420p "$MEDIA/same1.mp4"
ffmpeg -y -hide_banner -loglevel error \
  -f lavfi -i "testsrc2=size=640x360:rate=30:duration=2" \
  -c:v libx264 -preset veryfast -pix_fmt yuv420p "$MEDIA/same2.mp4"
OPTS_C='{"volume":100,"fade_out":0,"fast_mode":true,"fit_mode":"cover","xfade_duration":0,"presets":[{"id":"original"}]}'
JOB_C=$(curl -s -X POST "$BASE/api/jobs" \
  -F "videos=@$MEDIA/same1.mp4" \
  -F "videos=@$MEDIA/same2.mp4" \
  -F "audio=@$MEDIA/radio12s.mp3" \
  -F "options=$OPTS_C" \
  | sed 's/.*"job_id":"\([^"]*\)".*/\1/')
for i in $(seq 1 240); do
  S=$(curl -s "$BASE/api/jobs/$JOB_C" | sed 's/.*"status":"\([^"]*\)".*/\1/')
  [ "$S" = "done" ] || [ "$S" = "error" ] || [ "$S" = "cancelled" ] && break
  sleep 1
done
echo "trạng thái: $S"
curl -s -o "$MEDIA/out_C.mp4" "$BASE/api/jobs/$JOB_C/download/original"
ffprobe -v error -select_streams v:0 -show_entries stream=width,height -show_entries format=duration -of csv "$MEDIA/out_C.mp4" 2>/dev/null || echo "(không có file — xem lỗi ở trên)"

echo ""
echo "=== 7. Test D: giữ nguyên gốc + 2 clip KHÁC kích thước (phải lỗi rõ ràng) ==="
OPTS_D='{"volume":100,"fade_out":0,"fast_mode":false,"fit_mode":"cover","xfade_duration":0,"presets":[{"id":"original"}]}'
JOB_D=$(curl -s -X POST "$BASE/api/jobs" \
  -F "videos=@$MEDIA/clip1.mp4" \
  -F "videos=@$MEDIA/clip2.mp4" \
  -F "audio=@$MEDIA/radio12s.mp3" \
  -F "options=$OPTS_D" \
  | sed 's/.*"job_id":"\([^"]*\)".*/\1/')
for i in $(seq 1 60); do
  S=$(curl -s "$BASE/api/jobs/$JOB_D" | sed 's/.*"status":"\([^"]*\)".*/\1/')
  [ "$S" = "done" ] || [ "$S" = "error" ] || [ "$S" = "cancelled" ] && break
  sleep 1
done
echo "trạng thái: $S"
curl -s "$BASE/api/jobs/$JOB_D" | python3 -c "import json,sys; d=json.load(sys.stdin); print('error:', d.get('error'))"

echo ""
echo "=== 8. Test E: xfade 2s (ngoài phạm vi 0-1s, phải bị reject ngay) ==="
RESP=$(curl -s -X POST "$BASE/api/jobs" \
  -F "videos=@$MEDIA/clip1.mp4" \
  -F "audio=@$MEDIA/radio12s.mp3" \
  -F 'options={"volume":100,"fade_out":0,"fast_mode":false,"fit_mode":"cover","xfade_duration":2,"presets":[{"id":"tiktok_9x16"}]}')
echo "response: $RESP"

echo ""
echo "=== 9. Test F: cancel giữa chừng ==="
JOB_F=$(curl -s -X POST "$BASE/api/jobs" \
  -F "videos=@$MEDIA/clip1.mp4" \
  -F "videos=@$MEDIA/clip3.mp4" \
  -F "audio=@$MEDIA/radio12s.mp3" \
  -F 'options={"volume":100,"fade_out":0,"fast_mode":false,"fit_mode":"blur","xfade_duration":0,"presets":[{"id":"tiktok_9x16"},{"id":"fb_yt_16x9"}]}' \
  | sed 's/.*"job_id":"\([^"]*\)".*/\1/')
sleep 3
curl -s -X POST "$BASE/api/jobs/$JOB_F/cancel"
sleep 3
echo "sau cancel: $(curl -s "$BASE/api/jobs/$JOB_F" | python3 -c 'import json,sys; d=json.load(sys.stdin); print(d["status"], [ (c["preset_id"], c["status"]) for c in d["children"]])')"

echo ""
echo "=== 10. Dọn các job test ==="
for j in $JOB_A $JOB_B $JOB_C $JOB_D $JOB_F; do
  [ -n "$j" ] && curl -s -X DELETE "$BASE/api/jobs/$j" > /dev/null && echo "đã xoá $j"
done

echo ""
echo "=== HOÀN TẤT E2E GIAI ĐOẠN 2 ==="
