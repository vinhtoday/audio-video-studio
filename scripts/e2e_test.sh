#!/bin/bash
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SCRIPTS="$ROOT/scripts"
# Test end-to-end cho radio-video-merger
set -u
cd $ROOT

MEDIA=$ROOT/e2e_media/legacy
mkdir -p "$MEDIA"

echo "=== 1. Tạo media mẫu ==="
# Video 5s, có TIẾNG (sine 440Hz) để kiểm tra tiếng gốc bị bỏ, 640x360 (tỷ lệ 16:9)
ffmpeg -y -hide_banner -loglevel error \
  -f lavfi -i "testsrc2=size=640x360:rate=24:duration=5" \
  -f lavfi -i "sine=frequency=440:duration=5" \
  -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac \
  "$MEDIA/video5s.mp4"

# Audio radio 12s (sine 880Hz + ampestereo) — DÀI HƠN video → video phải lặp ~2.4 lần
ffmpeg -y -hide_banner -loglevel error \
  -f lavfi -i "sine=frequency=880:duration=12" \
  -ac 2 -c:a libmp3lame -b:a 128k \
  "$MEDIA/radio12s.mp3"

# Audio dài 3s — NGẮN HƠN video → video phải bị cắt còn 3s
ffmpeg -y -hide_banner -loglevel error \
  -f lavfi -i "sine=frequency=660:duration=3" \
  -ac 2 -c:a libmp3lame -b:a 128k \
  "$MEDIA/radio3s.mp3"

# File giả không phải media (để test validate)
echo "day khong phai file media" > "$MEDIA/fake.txt"

for f in "$MEDIA"/*; do
  echo "$f: $(du -h "$f" | cut -f1)"
done

echo ""
echo "=== 2. Khởi động server ==="
./target/release/radio-video-merger > /tmp/rvm-server.log 2>&1 &
SERVER_PID=$!
sleep 2

if ! curl -s -o /dev/null http://127.0.0.1:3000/; then
  echo "SERVER KHÔNG CHẠY:"; cat /tmp/rvm-server.log; kill $SERVER_PID 2>/dev/null; exit 1
fi
echo "Server OK (PID $SERVER_PID)"
echo "Trang chủ: $(curl -s http://127.0.0.1:3000/ | head -c 60)..."

probe_out() {
  ffprobe -v error -show_entries stream=codec_type:format=duration -of json "$1"
}

echo ""
echo "=== 3. Test A: video 5s + audio 12s, volume 80%, fade 2s (video phải lặp) ==="
JOB_A=$(curl -s -X POST http://127.0.0.1:3000/api/jobs \
  -F "video=@$MEDIA/video5s.mp4" \
  -F "audio=@$MEDIA/radio12s.mp3" \
  -F 'options={"volume":80,"fade_out":2,"fast_mode":false}' \
  | sed 's/.*"job_id":"\([^"]*\)".*/\1/')
echo "job_id: $JOB_A"

for i in $(seq 1 60); do
  STATUS=$(curl -s http://127.0.0.1:3000/api/jobs/$JOB_A)
  S=$(echo "$STATUS" | sed 's/.*"status":"\([^"]*\)".*/\1/')
  if [ "$S" = "done" ] || [ "$S" = "error" ] || [ "$S" = "cancelled" ]; then break; fi
  sleep 1
done
echo "Trạng thái cuối: $STATUS"
curl -s -o "$MEDIA/out_A.mp4" http://127.0.0.1:3000/api/jobs/$JOB_A/download
echo "--- Output A ---"
probe_out "$MEDIA/out_A.mp4"

echo ""
echo "=== 4. Test B: video 5s + audio 3s, fast mode (video phải bị cắt còn ~3s) ==="
JOB_B=$(curl -s -X POST http://127.0.0.1:3000/api/jobs \
  -F "video=@$MEDIA/video5s.mp4" \
  -F "audio=@$MEDIA/radio3s.mp3" \
  -F 'options={"volume":100,"fade_out":0,"fast_mode":true}' \
  | sed 's/.*"job_id":"\([^"]*\)".*/\1/')
echo "job_id: $JOB_B"

for i in $(seq 1 60); do
  STATUS=$(curl -s http://127.0.0.1:3000/api/jobs/$JOB_B)
  S=$(echo "$STATUS" | sed 's/.*"status":"\([^"]*\)".*/\1/')
  if [ "$S" = "done" ] || [ "$S" = "error" ] || [ "$S" = "cancelled" ]; then break; fi
  sleep 1
done
echo "Trạng thái cuối: $STATUS"
curl -s -o "$MEDIA/out_B.mp4" http://127.0.0.1:3000/api/jobs/$JOB_B/download
echo "--- Output B ---"
probe_out "$MEDIA/out_B.mp4"

echo ""
echo "=== 5. Test C: file fake (phải lỗi validate rõ ràng) ==="
JOB_C=$(curl -s -X POST http://127.0.0.1:3000/api/jobs \
  -F "video=@$MEDIA/fake.txt" \
  -F "audio=@$MEDIA/radio3s.mp3" \
  -F 'options={"volume":100,"fade_out":0,"fast_mode":false}')
echo "Response: $JOB_C"
JOB_C_ID=$(echo "$JOB_C" | sed 's/.*"job_id":"\([^"]*\)".*/\1/')
sleep 2
echo "Trạng thái: $(curl -s http://127.0.0.1:3000/api/jobs/$JOB_C_ID)"

echo ""
echo "=== 6. Test D: cancel ==="
# Job dài: audio 12s + transcode chậm
JOB_D=$(curl -s -X POST http://127.0.0.1:3000/api/jobs \
  -F "video=@$MEDIA/video5s.mp4" \
  -F "audio=@$MEDIA/radio12s.mp3" \
  -F 'options={"volume":100,"fade_out":0,"fast_mode":false}' \
  | sed 's/.*"job_id":"\([^"]*\)".*/\1/')
sleep 1
echo "Trước cancel: $(curl -s http://127.0.0.1:3000/api/jobs/$JOB_D)"
curl -s -X POST http://127.0.0.1:3000/api/jobs/$JOB_D/cancel
sleep 2
echo "Sau cancel: $(curl -s http://127.0.0.1:3000/api/jobs/$JOB_D)"

echo ""
echo "=== 7. Test E: DELETE job A (thư mục tạm phải biến mất) ==="
curl -s -X DELETE http://127.0.0.1:3000/api/jobs/$JOB_A
if [ -d "./workspace/$JOB_A" ]; then echo "LỖI: thư mục vẫn còn"; else echo "OK: thư mục đã xoá"; fi
echo "Sau delete: $(curl -s http://127.0.0.1:3000/api/jobs/$JOB_A)"

echo ""
echo "=== 8. Tắt server (Ctrl+C graceful) ==="
kill -INT $SERVER_PID
sleep 2
if [ -d "./workspace" ]; then
  echo "Còn trong workspace: $(ls ./workspace 2>/dev/null | wc -l) mục"
  ls ./workspace 2>/dev/null
else
  echo "OK: workspace đã được dọn sạch"
fi
echo ""
echo "=== HOÀN TẤT TEST ==="
