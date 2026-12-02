#!/bin/bash
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SCRIPTS="$ROOT/scripts"
# E2E GIAI ĐOẠN 3: chữ overlay (drawtext UTF-8 + ký tự đặc biệt), phụ đề burn-in,
# watermark text (safe-zone + moving) + logo PNG, fast_mode tự tắt.
set -u
BASE=${BASE:-http://127.0.0.1:81}
MEDIA=$ROOT/e2e_media/legacy
rm -rf "$MEDIA"; mkdir -p "$MEDIA"
declare -a JOBS

echo "=== 1. Server bản mới ==="
bash $SCRIPTS/ensure_server.sh

echo ""
echo "=== 2. Media mẫu ==="
ffmpeg -y -hide_banner -loglevel error \
  -f lavfi -i "testsrc2=size=640x360:rate=30:duration=4" \
  -f lavfi -i "sine=frequency=440:duration=4" \
  -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac "$MEDIA/clip1.mp4"
ffmpeg -y -hide_banner -loglevel error \
  -f lavfi -i "testsrc2=size=1280x720:rate=24:duration=5" \
  -f lavfi -i "sine=frequency=550:duration=5" \
  -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac "$MEDIA/clip2.mp4"
ffmpeg -y -hide_banner -loglevel error \
  -f lavfi -i "sine=frequency=880:duration=8" -ac 2 \
  -c:a libmp3lame -b:a 128k "$MEDIA/radio8s.mp3"
# Logo PNG trong suốt 200x80.
python3 - <<'EOF'
import struct, zlib
def png(path, w, h):
    raw = b''
    for y in range(h):
        raw += b'\x00'
        for x in range(w):
            # logo đỏ nửa trong suốt với dải trắng
            a = 200 if 10 <= x <= w-10 and 10 <= y <= h-10 else 0
            raw += bytes((255, 60, 60, a))
    def chunk(t, d):
        c = t + d
        return struct.pack('>I', len(d)) + c + struct.pack('>I', zlib.crc32(c) & 0xffffffff)
    ihdr = struct.pack('>IIBBBBB', w, h, 8, 6, 0, 0, 0)
    open(path, 'wb').write(b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', ihdr) + chunk(b'IDAT', zlib.compress(raw)) + chunk(b'IEND', b''))
png('$ROOT/e2e_media/legacy/logo.png', 200, 80)
print('logo.png OK')
EOF
# File .srt phụ đề tiếng Việt với ký tự đặc biệt.
cat > "$MEDIA/subs.srt" <<'EOF'
1
00:00:00,000 --> 00:00:03,000
Xin chào: phụ đề 100% tiếng Việt!

2
00:00:03,500 --> 00:00:08,000
Dòng 2 — don't miss, 50% off!
EOF
echo "Media OK"

wait_done() {
  local job="$1"; local s=""
  for i in $(seq 1 180); do
    s=$(curl -s "$BASE/api/jobs/$job" | sed 's/.*"status":"\([^"]*\)".*/\1/')
    [ "$s" = "done" ] || [ "$s" = "error" ] || [ "$s" = "cancelled" ] && break
    sleep 1
  done
  echo "$s"
}

echo ""
echo "=== 3. Test A: CHỮ OVERLAY + phụ đề + watermark text, preset tiktok (safe-zone) ==="
OPTS_A='{
  "volume":100,"fade_out":0,"fast_mode":true,"fit_mode":"pad","xfade_duration":0,
  "presets":[{"id":"tiktok_9x16"}],
  "text":{"enabled":true,"content":"Radio: 100% don'"'"'t stop — đậm chất!","size_px":48,"color":"#FFE082","border_w":4,"border_color":"#000000","position":"top","start_sec":1,"end_sec":6},
  "subtitle":{"enabled":true,"font_size":30,"color":"#FFFF00"},
  "watermark":{"enabled":true,"kind":"text","channel_name":"@Kênh.Radio.99","opacity_pct":60,"position":"bottom_right","margin_px":20,"shadow":true}
}'
RESP=$(curl -s -X POST "$BASE/api/jobs" \
  -F "videos=@$MEDIA/clip1.mp4" \
  -F "videos=@$MEDIA/clip2.mp4" \
  -F "audio=@$MEDIA/radio8s.mp3" \
  -F "subtitle=@$MEDIA/subs.srt" \
  -F "options=$OPTS_A")
echo "$RESP"
JOB_A=$(echo "$RESP" | sed 's/.*"job_id":"\([^"]*\)".*/\1/')
JOBS+=("$JOB_A")
S=$(wait_done "$JOB_A")
echo "trạng thái: $S (kỳ vọng done + note fast_mode tự tắt)"
curl -s -o "$MEDIA/out_A.mp4" "$BASE/api/jobs/$JOB_A/download/tiktok_9x16"
ffprobe -v error -select_streams v:0 -show_entries stream=width,height -show_entries format=duration -of csv "$MEDIA/out_A.mp4"

echo ""
echo "=== 4. Test B: WATERMARK LOGO + moving + preset 720p X ==="
OPTS_B='{
  "volume":100,"fade_out":0,"fast_mode":false,"fit_mode":"cover","xfade_duration":0,
  "presets":[{"id":"x_16x9"}],
  "watermark":{"enabled":true,"kind":"logo","opacity_pct":80,"logo_scale_pct":15,"position":"bottom_right","moving":true,"move_every_sec":2,"margin_px":30}
}'
RESP=$(curl -s -X POST "$BASE/api/jobs" \
  -F "videos=@$MEDIA/clip2.mp4" \
  -F "audio=@$MEDIA/radio8s.mp3" \
  -F "logo=@$MEDIA/logo.png" \
  -F "options=$OPTS_B")
JOB_B=$(echo "$RESP" | sed 's/.*"job_id":"\([^"]*\)".*/\1/')
JOBS+=("$JOB_B")
S=$(wait_done "$JOB_B")
echo "trạng thái: $S"
curl -s -o "$MEDIA/out_B.mp4" "$BASE/api/jobs/$JOB_B/download/x_16x9"
ffprobe -v error -select_streams v:0 -show_entries stream=width,height -show_entries format=duration -of csv "$MEDIA/out_B.mp4"

echo ""
echo "=== 5. Test C: WATERMARK LOGO nhưng KHÔNG upload file (phải lỗi rõ) ==="
RESP=$(curl -s -X POST "$BASE/api/jobs" \
  -F "videos=@$MEDIA/clip2.mp4" \
  -F "audio=@$MEDIA/radio8s.mp3" \
  -F "options=$OPTS_B")
echo "response: $RESP"

echo ""
echo "=== 6. Test D: FONT UPLOAD .ttf cho drawtext ==="
OPTS_D='{
  "volume":100,"fade_out":0,"fast_mode":false,"fit_mode":"cover","xfade_duration":0,
  "presets":[{"id":"ig_feed_1x1"}],
  "text":{"enabled":true,"content":"Font uploadtest: đậm & nét","font":{"kind":"upload","id":"MyFont-Bold.ttf"},"size_px":44}
}'
RESP=$(curl -s -X POST "$BASE/api/jobs" \
  -F "videos=@$MEDIA/clip1.mp4" \
  -F "audio=@$MEDIA/radio8s.mp3" \
  -F "options=$OPTS_D" \
  -F "font=@/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf;filename=MyFont-Bold.ttf")
echo "$RESP"
JOB_D=$(echo "$RESP" | sed 's/.*"job_id":"\([^"]*\)".*/\1/')
JOBS+=("$JOB_D")
S=$(wait_done "$JOB_D")
echo "trạng thái: $S"
curl -s -o "$MEDIA/out_D.mp4" "$BASE/api/jobs/$JOB_D/download/ig_feed_1x1"
ffprobe -v error -select_streams v:0 -show_entries stream=width,height -of csv "$MEDIA/out_D.mp4"

echo ""
echo "=== 7. Test E: watermark text TÊN TRỐNG = không filter (so pixel với bản thường) ==="
OPTS_E1='{"volume":100,"fade_out":0,"fast_mode":false,"fit_mode":"cover","xfade_duration":0,"presets":[{"id":"x_16x9"}],"watermark":{"enabled":true,"kind":"text","channel_name":""}}'
OPTS_E2='{"volume":100,"fade_out":0,"fast_mode":false,"fit_mode":"cover","xfade_duration":0,"presets":[{"id":"x_16x9"}]}'
J1=$(curl -s -X POST "$BASE/api/jobs" -F "videos=@$MEDIA/clip2.mp4" -F "audio=@$MEDIA/radio8s.mp3" -F "options=$OPTS_E1" | sed 's/.*"job_id":"\([^"]*\)".*/\1/')
J2=$(curl -s -X POST "$BASE/api/jobs" -F "videos=@$MEDIA/clip2.mp4" -F "audio=@$MEDIA/radio8s.mp3" -F "options=$OPTS_E2" | sed 's/.*"job_id":"\([^"]*\)".*/\1/')
JOBS+=("$J1" "$J2")
echo "E1 (tên rỗng): $(wait_done "$J1"), E2 (không wm): $(wait_done "$J2")"
curl -s -o "$MEDIA/out_E1.mp4" "$BASE/api/jobs/$J1/download/x_16x9"
curl -s -o "$MEDIA/out_E2.mp4" "$BASE/api/jobs/$J2/download/x_16x9"
python3 - <<'EOF'
import subprocess
from PIL import Image, ImageChops
import io
def frame(path, t):
    r = subprocess.run(['ffmpeg','-loglevel','error','-ss',str(t),'-i',path,'-frames:v','1','-f','image2pipe','-vcodec','png','-'], capture_output=True)
    return Image.open(io.BytesIO(r.stdout)).convert('RGB')
a = frame('$ROOT/e2e_media/legacy/out_E1.mp4', 2.0)
b = frame('$ROOT/e2e_media/legacy/out_E2.mp4', 2.0)
diff = ImageChops.difference(a, b).getbbox()
print('E1 vs E2 pixel giống nhau (tên rỗng = ẩn hoàn toàn)?', diff is None)
EOF

echo ""
echo "=== 8. Verify pixel: A có watermark + chữ + phụ đề tại các mốc thời gian ==="
python3 - <<'EOF'
import subprocess, io
from PIL import Image
def frame(path, t):
    r = subprocess.run(['ffmpeg','-loglevel','error','-ss',str(t),'-i',path,'-frames:v','1','-f','image2pipe','-vcodec','png','-'], capture_output=True)
    return Image.open(io.BytesIO(r.stdout)).convert('RGB')
# TikTok 1080x1920: watermark bottom-right trong safe-zone (margin 20*k + right 180*k)
im = frame('$ROOT/e2e_media/legacy/out_A.mp4', 4.0)
w, h = im.size
# Vùng watermark: gần góc phải dưới (trong safe-zone: cách mép phải ~180-230px, dưới ~440-500px)
box = im.crop((w-260, h-540, w-140, h-420))
px = list(box.getdata())
n_nonblack = sum(1 for p in px if sum(p) > 120)
print(f'A @4s vùng watermark: {n_nonblack}/{len(px)} pixel sáng (kỳ vọng > 50)')
# Chữ overlay top (0-1080, y~80-190) t=2s (đang enable 1→6s)
im2 = frame('$ROOT/e2e_media/legacy/out_A.mp4', 2.0)
top = im2.crop((200, 70, 880, 200))
px2 = list(top.getdata())
n2 = sum(1 for p in px2 if p[0] > 180 and p[1] > 120)  # màu #FFE082 ấm
print(f'A @2s vùng chữ overlay: {n2}/{len(px2)} pixel ấm (kỳ vọng > 100)')
# Phụ đề @1s (cue 1 đang hiện 0-3s)
sub = im2.crop((300, h-560, w-300, h-460))
px3 = list(sub.getdata())
n3 = sum(1 for p in px3 if p[0] > 180 and p[1] > 180 and p[2] < 120)  # vàng #FFFF00
print(f'A @2s vùng phụ đề: {n3}/{len(px3)} pixel vàng (kỳ vọng > 50)')
# Chữ overlay TẮT tại t=7 (enable 1→6)
im3 = frame('$ROOT/e2e_media/legacy/out_A.mp4', 7.2)
top3 = im3.crop((200, 70, 880, 200))
px4 = list(top3.getdata())
n4 = sum(1 for p in px4 if p[0] > 180 and p[1] > 120)
print(f'A @7.2s vùng chữ overlay: {n4} pixel ấm (kỳ vọng ≈ 0 vì enable hết hạn)')
EOF

echo ""
echo "=== 9. Verify pixel B: logo moving đổi vị trí giữa t=1 và t=5 ==="
python3 - <<'EOF'
import subprocess, io
from PIL import Image, ImageChops
def frame(path, t):
    r = subprocess.run(['ffmpeg','-loglevel','error','-ss',str(t),'-i',path,'-frames:v','1','-f','image2pipe','-vcodec','png','-'], capture_output=True)
    return Image.open(io.BytesIO(r.stdout)).convert('RGB')
a = frame('$ROOT/e2e_media/legacy/out_B.mp4', 1.0)   # góc 1 (top-left)
b = frame('$ROOT/e2e_media/legacy/out_B.mp4', 5.0)   # góc 3 (bottom-right) — mod(5/2,4)=2.5→góc 3
diff = ImageChops.difference(a, b).getbbox()
print('B logo đổi vị trí t=1 vs t=5?', diff is not None)
# Logo đỏ: tìm pixel đỏ ở góc trên-trái tại t=1
tl = a.crop((0, 0, 260, 140))
n_red_tl = sum(1 for p in tl.getdata() if p[0] > 150 and p[1] < 110 and p[2] < 110)
print(f'B @1s góc trên-trái có {n_red_tl} pixel đỏ (kỳ vọng > 100)')
br = b.crop((1280-260, 720-180, 1280, 720))
n_red_br = sum(1 for p in br.getdata() if p[0] > 150 and p[1] < 110 and p[2] < 110)
print(f'B @5s góc dưới-phải có {n_red_br} pixel đỏ (kỳ vọng > 100)')
EOF

echo ""
echo "=== 10. Dọn job test ==="
for j in "${JOBS[@]}"; do
  [ -n "$j" ] && curl -s -X DELETE "$BASE/api/jobs/$j" > /dev/null && echo "xoá $j"
done
echo "=== HOÀN TẤT E2E GIAI ĐOẠN 3 ==="
