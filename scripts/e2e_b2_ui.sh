#!/bin/bash
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SCRIPTS="$ROOT/scripts"
# Kiểm UI "Chia phần" (B2) bằng agent-browser trên server 3202 (giới hạn 10s).
# Chạy: bash scripts/b2_ui_server.sh start && bash scripts/e2e_b2_ui.sh
AB="agent-browser"
BASE=${RVM_E2E_BASE:-http://127.0.0.1:3202}
ROOT=$ROOT
VID=$ROOT/e2e_media/v1.mp4
AUD=$ROOT/e2e_run/b2/out/tone25.wav
OUTD=$ROOT/e2e_run/b2/out
DUR=25
PRESET=tiktok_9x16
PNAME="TikTok / Reels / Shorts"
PASS=0; FAIL=0
ok()   { PASS=$((PASS+1)); echo "  ✓ $1"; }
bad()  { FAIL=$((FAIL+1)); echo "  ✗ $1 — $2"; }
check(){ if [ "$2" = "$3" ]; then ok "$1"; else bad "$1" "got='$2' want='$3'"; fi; }
near() { python3 -c "import sys; sys.exit(0 if abs(float('$2')-float('$3'))<=$4 else 1)" 2>/dev/null && ok "$1 ($2)" || bad "$1" "got='$2' want≈'$3'"; }
ev()   { $AB eval "$1" 2>/dev/null | tr -d '\n' | sed -E 's/^"(.*)"$/\1/'; }
# Nhận kết quả JSON (object) từ eval và in dạng gọn để so chuỗi.
evj()  { $AB eval "$1" 2>/dev/null | python3 -c "
import sys, json
s = sys.stdin.read().strip()
d = json.loads(s)
if isinstance(d, str):
    d = json.loads(s[1:-1].replace('\\\\\"', '\"'))
print(json.dumps(d, separators=(',', ':'), ensure_ascii=False, sort_keys=True))" 2>/dev/null; }
# Chờ tới khi biểu thức JS trả "true" (tối đa $2 giây).
wait_ev() { for i in $(seq 1 $(($2 * 2))); do [ "$(ev "$1")" = "true" ] && return 0; $AB wait 500 >/dev/null 2>&1; done; return 1; }
# Cuộn điểm cắt thứ $1 vào giữa màn hình rồi lấy toạ độ tâm + độ rộng thanh.
geom() {
  ev "document.querySelectorAll('.sp-cut')[$1].scrollIntoView({block:'center',behavior:'instant'})" >/dev/null
  $AB wait 700 >/dev/null 2>&1
  ev "(()=>{const h=document.querySelectorAll('.sp-cut')[$1];const r=h.getBoundingClientRect();const t=document.querySelector('.sp-timeline').getBoundingClientRect();return {cx:r.left+r.width/2,cy:r.top+r.height/2,tw:t.width}})()"
}
# Kéo điểm cắt thứ $1 tới $2 giây; in giá trị sau khi kéo.
drag_cut() {
  local G CX CY TW CUR TX
  G=$(geom "$1")
  read -r CX CY TW <<<"$(printf '%s' "$G" | python3 -c "
import sys, json
s = sys.stdin.read().strip()
d = json.loads(s)
if isinstance(d, str):
    d = json.loads(s[1:-1].replace('\\\\\"', '\"'))
print(int(round(d['cx'])), int(round(d['cy'])), d['tw'])" 2>/dev/null)"
  CUR=$(ev "document.querySelectorAll('.sp-cut')[$1].getAttribute('aria-valuenow')")
  [ -n "$CX" ] && [ -n "$CUR" ] || { echo ""; return; }
  TX=$(python3 -c "print(int(round($CX + (float('$2') - float('$CUR')) * $TW / $DUR)))")
  $AB mouse move "$CX" "$CY" >/dev/null 2>&1
  $AB mouse down left >/dev/null 2>&1
  $AB mouse move "$TX" "$CY" --steps 5 >/dev/null 2>&1
  $AB mouse up left >/dev/null 2>&1
  $AB wait 300 >/dev/null 2>&1
  ev "document.querySelectorAll('.sp-cut')[$1].getAttribute('aria-valuenow')"
}
cuts_now() { ev "[...document.querySelectorAll('.sp-cut')].map(h=>h.getAttribute('aria-valuenow')).join(',')"; }
# Chọn preset nếu chưa chọn (cấu hình đã lưu có thể chọn sẵn → click sẽ bỏ chọn).
ensure_preset() { ev "(()=>{const c=document.querySelector(\".preset-chip[data-id='$1']\");if(!c.classList.contains('selected'))c.click();return c.classList.contains('selected')})()" >/dev/null; }
ffmpeg_count() { local n; n=$(pgrep -c -x ffmpeg 2>/dev/null); echo "${n:-0}"; }
stored() { $AB storage local rvm-settings 2>/dev/null | python3 -c "
import sys, json
s = sys.stdin.read().strip()
s = s[s.index('{'):]
print(json.loads(s).get('$1'))"; }

[ -f "$AUD" ] || ffmpeg -y -v error -f lavfi -t 25 -i "sine=frequency=440" -ac 2 -ar 44100 "$AUD"
mkdir -p "$OUTD"
rm -f "$OUTD"/ui_*

$AB open "$BASE" >/dev/null 2>&1
$AB set viewport 1280 900 >/dev/null 2>&1
$AB wait --load networkidle >/dev/null 2>&1
# beforeunload của app ghi lại cấu hình → vô hiệu hoá setItem trước khi xoá, rồi tải lại.
$AB eval "Storage.prototype.setItem = function(){}; localStorage.clear()" >/dev/null 2>&1
$AB reload >/dev/null 2>&1
$AB wait --load networkidle >/dev/null 2>&1

echo "[1] mặc định: Cắt cụt, không có ô nhãn"
check "cấu hình lưu về mặc định (chế độ cắt)" "$(stored __splitMode)" "cut"
check "cấu hình lưu về mặc định (chưa chọn preset)" "$(stored __presets)" "[]"
check "cấu hình lưu về mặc định (nhãn tắt)" "$(stored opt-label-enable)" "False"
check "chế độ mặc định = cut" "$(ev 'document.querySelector("#split-mode .seg-btn.selected").dataset.split')" "cut"
check "aria-checked của nút đang chọn" "$(ev 'document.querySelector("#split-mode .seg-btn.selected").getAttribute("aria-checked")')" "true"
check "ô nhãn ẩn" "$(ev 'document.getElementById("split-label-opts").hidden')" "true"
check "chưa chọn preset nào" "$(ev 'document.querySelectorAll(".preset-chip.selected").length')" "0"

echo "[2] thêm video + audio 25s, chọn preset giới hạn 10s"
$AB upload "#file-video" "$VID" >/dev/null 2>&1
$AB upload "#file-audio" "$AUD" >/dev/null 2>&1
ensure_preset "$PRESET"
wait_ev '!!document.querySelector("#dur-warnings .warn-row")' 10 || bad "chờ cảnh báo" "không thấy .warn-row"
check "cảnh báo cắt cụt (văn bản cũ)" "$(ev 'document.querySelector("#dur-warnings .warn-row")?.innerText')" \
  "⚠ $PNAME: audio 0:25 vượt giới hạn 0:10 — bản xuất sẽ được cắt còn 0:10 (đúng chuẩn nền tảng)."
check "chưa có bản xem trước chia" "$(ev 'document.querySelectorAll(".split-plan").length')" "0"
check "chưa có điểm cắt" "$(ev 'document.querySelectorAll(".sp-cut").length')" "0"

echo "[3] chuyển sang Chia phần"
$AB eval 'document.querySelector("#split-mode [data-split=split]").click()' >/dev/null 2>&1
wait_ev 'document.querySelectorAll(".sp-cut").length === 2' 5 || bad "chờ bản xem trước" "không thấy 2 điểm cắt"
check "cảnh báo chia phần" "$(ev 'document.querySelector("#dur-warnings .warn-row")?.innerText')" \
  "⚠ $PNAME: Audio 0:25 > 0:10 → sẽ chia thành 3 phần."
check "tiêu đề bản xem trước (số phần + thời lượng)" "$(ev 'document.querySelector(".split-plan .sp-head span").innerText')" "3 phần · 8.3s · 8.3s · 8.3s"
check "thời lượng ghi trên từng phần" "$(ev '[...document.querySelectorAll(".sp-part")].map(e=>e.textContent).join(",")')" "8.3s,8.3s,8.3s"
check "bề rộng từng phần (%)" "$(ev '[...document.querySelectorAll(".sp-part")].map(e=>e.style.flexBasis).join(",")')" "33.32%,33.36%,33.32%"
check "2 điểm cắt (role=slider)" "$(ev 'document.querySelectorAll(".sp-cut[role=slider]").length')" "2"
check "aria-label điểm cắt" "$(ev 'document.querySelectorAll(".sp-cut")[1].getAttribute("aria-label")')" "$PNAME: điểm cắt 2"
check "aria-valuetext điểm cắt 1" "$(ev 'document.querySelectorAll(".sp-cut")[0].getAttribute("aria-valuetext")')" "Điểm cắt 1 tại 0:08"
check "điểm cắt ban đầu" "$(cuts_now)" "8.33,16.67"
check "nút Tự động ẩn khi chưa kéo" "$(ev 'document.querySelector(".sp-reset").hidden')" "true"
check "ô nhãn hiện" "$(ev 'document.getElementById("split-label-opts").hidden')" "false"
check "nhãn tắt mặc định → chi tiết ẩn" "$(ev 'document.getElementById("label-detail").hidden')" "true"
check "thước thời gian 0:00 … 0:25" "$(ev '[...document.querySelector(".sp-scale").children].map(e=>e.textContent).join(" ")')" "0:00 0:25"
$AB fill "#opt-name" "Kem chong nang" >/dev/null 2>&1
$AB wait 900 >/dev/null 2>&1
check "xem trước tên file theo chia phần" "$(ev 'document.getElementById("name-preview").innerText')" "📁 Kem chong nang_phan1 … Kem chong nang_phan3.mp4"

echo "[4] kéo điểm cắt 1 bằng chuột"
V=$(drag_cut 0 11)
near "kéo sang phải quá tay → chặn ở 10s (phần 1 không vượt giới hạn)" "$V" 10 0.05
check "nút Tự động hiện sau khi kéo" "$(ev 'document.querySelector(".sp-reset").hidden')" "false"
check "3 phần đánh dấu kéo tay" "$(ev 'document.querySelectorAll(".sp-part.manual").length')" "3"
check "tiêu đề cập nhật" "$(ev 'document.querySelector(".split-plan .sp-head span").innerText')" "3 phần · 10.0s · 6.7s · 8.3s"
check "mọi phần ∈ [5s, 10s]" "$(ev "(()=>{const b=[0,...[...document.querySelectorAll('.sp-cut')].map(h=>+h.getAttribute('aria-valuenow')),$DUR];return b.slice(1).map((e,i)=>+(e-b[i]).toFixed(2)).every(l=>l>=5&&l<=10.0001)})()")" "true"
check "khoảng cho phép của điểm 2 (aria-valuemin-max)" "$(ev '[document.querySelectorAll(".sp-cut")[1].getAttribute("aria-valuemin"), document.querySelectorAll(".sp-cut")[1].getAttribute("aria-valuemax")].join("-")')" "15-20"
V=$(drag_cut 0 -5)
near "kéo ngược về trái quá tay → chặn ở 6.67s (phần 2 không vượt 10s)" "$V" 6.67 0.05

echo "[5] bàn phím trên điểm cắt 1 (đang ở 6.67s)"
$AB focus ".sp-cut[data-index='0']" >/dev/null 2>&1
$AB press ArrowRight >/dev/null 2>&1
near "mũi tên phải = +1s" "$(ev 'document.querySelectorAll(".sp-cut")[0].getAttribute("aria-valuenow")')" 7.67 0.01
$AB press End >/dev/null 2>&1
near "End → chặn ở 10s" "$(ev 'document.querySelectorAll(".sp-cut")[0].getAttribute("aria-valuenow")')" 10 0.01
$AB press ArrowRight >/dev/null 2>&1
near "mũi tên phải ở mép → vẫn 10s" "$(ev 'document.querySelectorAll(".sp-cut")[0].getAttribute("aria-valuenow")')" 10 0.01
$AB press ArrowLeft >/dev/null 2>&1
near "mũi tên trái = −1s" "$(ev 'document.querySelectorAll(".sp-cut")[0].getAttribute("aria-valuenow")')" 9 0.01
$AB press Shift+ArrowLeft >/dev/null 2>&1
near "Shift+mũi tên trái = −5s → chặn ở 6.67s" "$(ev 'document.querySelectorAll(".sp-cut")[0].getAttribute("aria-valuenow")')" 6.67 0.01
$AB press Shift+ArrowRight >/dev/null 2>&1
near "Shift+mũi tên phải = +5s → chặn ở 10s (không Shift sẽ là 7.67s)" "$(ev 'document.querySelectorAll(".sp-cut")[0].getAttribute("aria-valuenow")')" 10 0.01
$AB press Home >/dev/null 2>&1
near "Home → chặn ở 6.67s" "$(ev 'document.querySelectorAll(".sp-cut")[0].getAttribute("aria-valuenow")')" 6.67 0.01
$AB eval 'document.querySelector(".sp-reset").click()' >/dev/null 2>&1
check "↺ Tự động → về 8.33/16.67" "$(cuts_now)" "8.33,16.67"
check "↺ Tự động → nút ẩn lại" "$(ev 'document.querySelector(".sp-reset").hidden')" "true"

echo "[6] tuỳ chọn nhãn"
$AB check "#opt-label-enable" >/dev/null 2>&1
check "bật nhãn → hiện chi tiết" "$(ev 'document.getElementById("label-detail").hidden')" "false"
check "vị trí mặc định Trên" "$(ev 'document.querySelector("#label-position .seg-btn.selected").dataset.lpos')" "top"
$AB eval 'document.querySelector("#label-position [data-lpos=bottom]").click()' >/dev/null 2>&1
$AB eval 'const e=document.getElementById("opt-label-size"); e.value=60; e.dispatchEvent(new Event("input",{bubbles:true})); e.dispatchEvent(new Event("change",{bubbles:true}))' >/dev/null 2>&1
check "đổi vị trí Dưới" "$(ev 'document.querySelector("#label-position .seg-btn.selected").dataset.lpos')" "bottom"
check "cỡ chữ 60" "$(ev 'document.getElementById("label-size-value").innerText')" "60 px"

echo "[7] ghi nhớ cấu hình (rvm-settings) qua tải lại trang"
$AB wait 700 >/dev/null 2>&1
check "lưu __splitMode=split" "$(stored __splitMode)" "split"
check "lưu __labelPosition=bottom" "$(stored __labelPosition)" "bottom"
check "lưu opt-label-enable" "$(stored opt-label-enable)" "True"
check "lưu opt-label-size=60" "$(stored opt-label-size)" "60"
check "lưu opt-name" "$(stored opt-name)" "Kem chong nang"
$AB reload >/dev/null 2>&1
$AB wait --load networkidle >/dev/null 2>&1
check "tải lại: chế độ chia" "$(ev 'document.querySelector("#split-mode .seg-btn.selected").dataset.split')" "split"
check "tải lại: vị trí Dưới" "$(ev 'document.querySelector("#label-position .seg-btn.selected").dataset.lpos')" "bottom"
check "tải lại: cỡ chữ 60" "$(ev 'document.getElementById("opt-label-size").value')" "60"
check "tải lại: nhãn bật → chi tiết hiện" "$(ev 'document.getElementById("opt-label-enable").checked + "/" + document.getElementById("label-detail").hidden')" "true/false"
check "tải lại: ô nhãn hiện vì đang ở chế độ chia" "$(ev 'document.getElementById("split-label-opts").hidden')" "false"
check "tải lại: preset đã chọn được khôi phục" "$(ev '[...document.querySelectorAll(".preset-chip.selected")].map(c=>c.dataset.id).join(",")')" "$PRESET"

echo "[8] xuất thật qua UI (chia phần + nhãn Dưới 60px + điểm cắt tay thứ 2 = 16s)"
# Bắt options gửi đi + job_id trả về (buildOptions nằm trong IIFE → không gọi được từ eval).
$AB eval 'window.__lastOpts=null; window.__lastJobId=null; const f=window.fetch; window.fetch=async (u,o)=>{ if(o&&o.body instanceof FormData && o.body.get("options")) window.__lastOpts=JSON.parse(o.body.get("options")); const r=await f(u,o); if(o&&o.method==="POST"&&String(u).endsWith("/api/jobs")){ r.clone().json().then(d=>{window.__lastJobId=d.job_id}).catch(()=>{}); } return r; }' >/dev/null 2>&1
$AB upload "#file-video" "$VID" >/dev/null 2>&1
$AB upload "#file-audio" "$AUD" >/dev/null 2>&1
ensure_preset "$PRESET"
wait_ev 'document.querySelectorAll(".sp-cut").length === 2' 10 || bad "chờ bản xem trước sau tải lại" "không thấy 2 điểm cắt"
check "cảnh báo hiện lại sau tải lại + thêm file" "$(ev 'document.querySelector("#dur-warnings .warn-row")?.innerText')" \
  "⚠ $PNAME: Audio 0:25 > 0:10 → sẽ chia thành 3 phần."
check "điểm tay không còn sau khi tải lại" "$(cuts_now)" "8.33,16.67"
V=$(drag_cut 1 16)
near "kéo điểm cắt 2 tới 16s" "$V" 16 0.1
$AB eval 'document.getElementById("btn-export").click()' >/dev/null 2>&1
wait_ev 'document.querySelectorAll("#child-list .child-row").length === 3' 15 || bad "chờ 3 hàng job con" "$(ev 'document.querySelectorAll("#child-list .child-row").length')"
check "tiến trình đang chạy: đơn vị đếm là 'file'" "$(ev 'document.getElementById("progress-label").innerText')" \
  "Đang xử lý… (0/3 file)"
check "gửi đi: chế độ + điểm tay của preset" "$(evj '(({mode,cuts})=>({mode,cuts}))(window.__lastOpts.split)')" "{\"cuts\":{\"$PRESET\":[8.33,16]},\"mode\":\"split\"}"
check "gửi đi: tuỳ chọn nhãn" "$(evj '(({label_enabled,label_position,label_size_px,label_color})=>({label_enabled,label_position,label_size_px,label_color}))(window.__lastOpts.split)')" \
  '{"label_color":"#ffffff","label_enabled":true,"label_position":"bottom","label_size_px":60}'
LAST=0; MONO=true
for i in $(seq 1 150); do
  P=$(ev 'document.getElementById("progress-pct").innerText.replace("%","")')
  if [ -n "$P" ]; then
    python3 -c "import sys; sys.exit(0 if $P >= $LAST else 1)" 2>/dev/null || MONO=false
    LAST=$P
  fi
  [ "$(ev 'document.getElementById("btn-download-zip").style.display')" = "inline-flex" ] && break
  $AB wait 700 >/dev/null 2>&1
done
check "tiến độ không lùi (mẫu mỗi 0.7s, cuối = 100%)" "$MONO/$LAST" "true/100"
check "nút tải zip hiện ngay khi xong" "$(ev 'document.getElementById("btn-download-zip").style.display')" "inline-flex"
check "3 hàng job con" "$(ev 'document.querySelectorAll("#child-list .child-row").length')" "3"
check "nhãn hàng con" "$(ev '[...document.querySelectorAll("#child-list .c-label")].map(e=>e.childNodes[0].textContent).join(" | ")')" \
  "$PNAME — Phần 1/3 | $PNAME — Phần 2/3 | $PNAME — Phần 3/3"
check "khoảng thời lượng từng phần" "$(ev '[...document.querySelectorAll("#child-list .c-range")].map(e=>e.textContent.trim()).join(" | ")')" "· 0:00–0:08 | · 0:08–0:16 | · 0:16–0:25"
check "mọi phần xong" "$(ev '[...document.querySelectorAll("#child-list .c-status")].map(e=>e.innerText).join(",")')" "Xong ✓,Xong ✓,Xong ✓"
check "hoàn tất" "$(ev 'document.getElementById("progress-label").innerText')" "Hoàn tất! Sẵn sàng tải xuống."
JID=$(ev 'document.querySelector("#child-list .c-dl").getAttribute("href").split("/")[3]')
check "link tải theo khoá phần" "$(ev '[...document.querySelectorAll("#child-list .c-dl")].map(a=>a.getAttribute("href")).join(" ")')" \
  "/api/jobs/$JID/download/$PRESET.phan1 /api/jobs/$JID/download/$PRESET.phan2 /api/jobs/$JID/download/$PRESET.phan3"
check "link zip" "$(ev 'document.getElementById("btn-download-zip").getAttribute("href")')" "/api/jobs/$JID/download"
J=$(curl -s "$BASE/api/jobs/$JID")
check "API: done, has_zip, progress 100" "$(echo "$J" | python3 -c "import json,sys; d=json.load(sys.stdin); print(d['status'], d['has_zip'], d['progress'])")" "done True 100.0"
check "API: điểm cắt tay được dùng đúng (bắt đầu phần 2,3 + độ dài từng phần)" "$(echo "$J" | python3 -c "import json,sys; d=json.load(sys.stdin); print([round(c['part']['start'],2) for c in d['children'][1:]], [round(c['part']['end']-c['part']['start'],2) for c in d['children']])")" "[8.33, 16.0] [8.33, 7.67, 9.0]"
check "API: khoá + preset_id của job con" "$(echo "$J" | python3 -c "import json,sys; d=json.load(sys.stdin); print([c['key'] for c in d['children']], sorted({c['preset_id'] for c in d['children']}))")" "['$PRESET.phan1', '$PRESET.phan2', '$PRESET.phan3'] ['$PRESET']"
check "API: tên file từng phần" "$(echo "$J" | python3 -c "import json,sys; d=json.load(sys.stdin); print([c['filename'] for c in d['children']])")" "['Kem chong nang_phan1.mp4', 'Kem chong nang_phan2.mp4', 'Kem chong nang_phan3.mp4']"
# Xem phần 2
$AB eval 'document.querySelectorAll("#child-list .out-view-btn")[1].click()' >/dev/null 2>&1
$AB wait 500 >/dev/null 2>&1
check "modal mở phần 2 (tiêu đề + src theo khoá)" "$(ev 'document.getElementById("video-modal-title").innerText + " | " + document.getElementById("video-modal-player").getAttribute("src")')" \
  "Xem trước — $PNAME — Phần 2/3 | /api/jobs/$JID/stream/$PRESET.phan2"
check "modal: link tải phần 2" "$(ev 'document.getElementById("video-modal-dl").getAttribute("href")')" "/api/jobs/$JID/download/$PRESET.phan2"
check "stream phần 2 (Range) trả 206" "$(curl -s -o /dev/null -w '%{http_code}' -H 'Range: bytes=0-1023' "$BASE/api/jobs/$JID/stream/$PRESET.phan2")" "206"
$AB press Escape >/dev/null 2>&1
$AB wait 300 >/dev/null 2>&1
check "Escape đóng modal" "$(ev 'document.getElementById("video-modal").hidden')" "true"
# Tải từng phần + zip, kiểm bằng ffprobe
for n in 1 2 3; do
  curl -s -o "$OUTD/ui_phan$n.mp4" "$BASE/api/jobs/$JID/download/$PRESET.phan$n"
done
DURS=$(python3 "$ROOT/scripts/b2_durs.py" "$OUTD/ui_phan1.mp4" "$OUTD/ui_phan2.mp4" "$OUTD/ui_phan3.mp4")
check "ffprobe thời lượng 3 phần (≈ 8.33 / 7.67 / 9.0)" "$DURS" "[8.33, 7.7, 9.0]"
check "mỗi phần ≤ 10s, tổng ≈ 25s (sai số ≤ 0.05s)" "$(echo "$DURS" | python3 -c "import json,sys; v=json.load(sys.stdin); print(all(x<=10.0 for x in v), abs(sum(v)-25.0)<=0.05, round(sum(v),2))")" "True True 25.03"
check "Content-Disposition phần 2" "$(curl -sI "$BASE/api/jobs/$JID/download/$PRESET.phan2" | tr -d '\r' | grep -i '^content-disposition' | sed -E 's/^[^:]*: *//; s/; filename\*=.*//')" 'attachment; filename="Kem chong nang_phan2.mp4"'
curl -s -D "$OUTD/ui_zip.hdr" -o "$OUTD/ui_parts.zip" "$BASE/api/jobs/$JID/download"
check "tên zip" "$(grep -i '^content-disposition' "$OUTD/ui_zip.hdr" | tr -d '\r' | sed -E 's/.*filename="([^"]+)".*/\1/')" "Kem chong nang.zip"
check "zip chứa 3 phần (1 preset → không có thư mục con)" "$(unzip -Z1 "$OUTD/ui_parts.zip" | sort | tr '\n' ' ')" "Kem chong nang_phan1.mp4 Kem chong nang_phan2.mp4 Kem chong nang_phan3.mp4 "
echo "  nhãn 'Phần 1/3' trên frame t=2s của phần 1 — pixel trắng theo dải cao 4%:"
python3 "$ROOT/scripts/b2_bands.py" "$OUTD/ui_phan1.mp4" 2.0 | sed 's/^/    /' > "$OUTD/ui_bands_label.txt"
grep -E 'hàng *(64|68|72|76|80)-' "$OUTD/ui_bands_label.txt" | grep -qv ': 0$' && ok "nhãn ở dải dưới (64–84% chiều cao)" || bad "nhãn ở dải dưới" "$(tr '\n' ';' < "$OUTD/ui_bands_label.txt")"

echo "[9] điện thoại 375px: không tràn ngang, thanh chia vẫn dùng được"
$AB set viewport 375 740 >/dev/null 2>&1
$AB wait 500 >/dev/null 2>&1
check "scrollWidth <= innerWidth" "$(ev 'document.documentElement.scrollWidth + "/" + window.innerWidth')" "375/375"
check "thanh chia vẫn đủ 3 phần + 2 điểm cắt" "$(ev 'document.querySelectorAll(".sp-part").length + "/" + document.querySelectorAll(".sp-cut").length')" "3/2"
check "thanh chia nằm trong khung nhìn" "$(ev '(()=>{const r=document.querySelector(".sp-timeline").getBoundingClientRect();return r.left>=0 && r.right<=window.innerWidth && r.width>200})()')" "true"
V=$(drag_cut 1 17)
near "kéo được ở 375px (điểm 2 → 17s)" "$V" 17 0.2
$AB set viewport 1280 900 >/dev/null 2>&1
$AB wait 400 >/dev/null 2>&1

echo "[10] huỷ job chia phần: UI báo 'Đã huỷ.', không còn ffmpeg, không thành 'lỗi'"
# $1 = tên, $2 = chờ bao giây sau khi hàng job con xuất hiện rồi mới bấm Huỷ.
cancel_case() {
  local N="$1" DELAY="$2"
  $AB eval "document.querySelectorAll('#child-list .child-row').forEach(r => r.dataset.old = '1')" >/dev/null 2>&1
  $AB eval 'window.__lastJobId = null' >/dev/null 2>&1
  $AB eval 'document.getElementById("btn-export").click()' >/dev/null 2>&1
  wait_ev 'document.querySelectorAll("#child-list .child-row:not([data-old])").length === 3' 15 || bad "$N: chờ 3 hàng job con mới" "$(ev 'document.querySelectorAll("#child-list .child-row:not([data-old])").length')"
  check "$N: hàng con mới đang chờ/chạy" "$(ev "[...document.querySelectorAll('#child-list .child-row:not([data-old]) .c-status')].map(e=>e.innerText).every(s=>s==='Chờ…'||s==='Đang chạy…')")" "true"
  check "$N: nút Huỷ hiện, nút zip ẩn" "$(ev 'document.getElementById("btn-cancel").style.display + "/" + document.getElementById("btn-download-zip").style.display')" "inline-flex/none"
  [ "$DELAY" = "0" ] || $AB wait "$DELAY" >/dev/null 2>&1
  $AB eval 'document.getElementById("btn-cancel").click()' >/dev/null 2>&1
  wait_ev 'document.getElementById("progress-label").innerText === "Đã huỷ."' 15 || bad "$N: chờ 'Đã huỷ.'" "$(ev 'document.getElementById("progress-label").innerText')"
  check "$N: nhãn 'Đã huỷ.' (không phải 'Thất bại.')" "$(ev 'document.getElementById("progress-label").innerText')" "Đã huỷ."
  check "$N: không có hộp lỗi" "$(ev 'document.getElementById("error-box").classList.contains("show")')" "false"
  check "$N: nút Huỷ ẩn, nút xuất bật lại" "$(ev 'document.getElementById("btn-cancel").style.display + "/" + document.getElementById("btn-export").disabled')" "none/false"
  CJ=$(ev 'window.__lastJobId')
  check "$N: API status = cancelled, không có error" "$(curl -s "$BASE/api/jobs/$CJ" | python3 -c "import json,sys; d=json.load(sys.stdin); print(d['status'], d.get('error'), [c['status'] for c in d['children']])")" "cancelled None ['cancelled', 'cancelled', 'cancelled']"
  $AB wait 1500 >/dev/null 2>&1
  check "$N: không còn ffmpeg" "$(ffmpeg_count)" "0"
}
# (a) bấm Huỷ NGAY khi hàng job con xuất hiện — pipeline đang ở bước chuẩn hoá chuỗi chung.
cancel_case "Huỷ sớm (bước chuẩn hoá)" 0
# (b) bấm Huỷ khi các phần đang render.
cancel_case "Huỷ giữa (đang render phần)" 2500

echo "[11] màu nhãn cũng được ghi nhớ"
$AB eval 'const e=document.getElementById("opt-label-color"); e.value="#ffff00"; e.dispatchEvent(new Event("input",{bubbles:true})); e.dispatchEvent(new Event("change",{bubbles:true}))' >/dev/null 2>&1
$AB wait 700 >/dev/null 2>&1
check "lưu opt-label-color" "$(stored opt-label-color)" "#ffff00"
$AB reload >/dev/null 2>&1
$AB wait --load networkidle >/dev/null 2>&1
check "tải lại: màu nhãn" "$(ev 'document.getElementById("opt-label-color").value')" "#ffff00"

echo "[12] console / lỗi trang"
E=$($AB errors 2>/dev/null | tr -d '\n' | cut -c1-300)
C=$($AB console 2>/dev/null | tr -d '\n' | cut -c1-300)
[ -z "$E" ] && ok "không có lỗi trang (agent-browser errors)" || bad "lỗi trang" "$E"
echo "$C" | grep -qi 'error\|uncaught' && bad "console không lỗi" "$C" || ok "console không lỗi"
$AB close >/dev/null 2>&1
echo "=== E2E UI B2: $PASS/$((PASS+FAIL)) PASS ==="
[ "$FAIL" = "0" ]
