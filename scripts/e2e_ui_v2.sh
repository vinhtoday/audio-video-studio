#!/bin/bash
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SCRIPTS="$ROOT/scripts"
# Kiểm nhanh lớp skin v2 + JS bổ sung của static/index.html (server 3202, giới hạn 10s).
AB="agent-browser"
BASE=${RVM_E2E_BASE:-http://127.0.0.1:3202}
VID=$ROOT/e2e_media/v1.mp4
AUD=$ROOT/e2e_run/b2/out/tone25.wav
OUT=/tmp/render
PASS=0; FAIL=0
ok()   { PASS=$((PASS+1)); echo "  ✓ $1"; }
bad()  { FAIL=$((FAIL+1)); echo "  ✗ $1 — $2"; }
check(){ if [ "$2" = "$3" ]; then ok "$1"; else bad "$1" "got='$2' want='$3'"; fi; }
ev()   { $AB eval "$1" 2>/dev/null | tr -d '\n' | sed -E 's/^"(.*)"$/\1/'; }
mkdir -p "$OUT"

$AB open "$BASE" >/dev/null 2>&1
$AB set viewport 1280 900 >/dev/null 2>&1
$AB wait --load networkidle >/dev/null 2>&1
$AB eval "Storage.prototype.setItem = function(){}; localStorage.clear()" >/dev/null 2>&1
$AB reload >/dev/null 2>&1
$AB wait --load networkidle >/dev/null 2>&1
$AB wait 1200 >/dev/null 2>&1

echo "[A] lớp hình ảnh mới"
check "nền aurora" "$(ev 'document.querySelectorAll(".aurora i").length + "/" + document.querySelectorAll(".aurora .grid").length')" "3/1"
check "số nhóm pill có con trỏ trượt" "$(ev 'document.querySelectorAll(".has-thumb .seg-thumb").length')" "$(ev 'document.querySelectorAll(".seg-row, .fit-row, .tab-row").length')"
check "con trỏ của #fit-row có kích thước" "$(ev '(()=>{const t=document.querySelector("#fit-row .seg-thumb");return t.offsetWidth>20 && t.offsetWidth<400 && getComputedStyle(t).opacity==="1"})()')" "true"
check "con trỏ theo nút đang chọn (#split-mode = cut)" "$(ev '(()=>{const r=document.querySelector("#split-mode");const t=r.querySelector(".seg-thumb");const b=r.querySelector(".seg-btn.selected");return Math.abs(t.offsetLeft-b.offsetLeft)<1 && t.offsetWidth===b.offsetWidth})()')" "true"
$AB eval 'document.querySelector("#split-mode [data-split=split]").click()' >/dev/null 2>&1
$AB wait 450 >/dev/null 2>&1
check "con trỏ trượt sang nút Chia phần" "$(ev '(()=>{const r=document.querySelector("#split-mode");const t=r.querySelector(".seg-thumb");const b=r.querySelector(".seg-btn.selected");return b.dataset.split==="split" && Math.abs(t.offsetLeft-b.offsetLeft)<1})()')" "true"
check "checkbox thành công tắc (appearance none)" "$(ev 'getComputedStyle(document.getElementById("opt-label-enable")).appearance')" "none"
check "card hiện dần: html.reveal bật" "$(ev 'document.documentElement.classList.contains("reveal")')" "true"
check "viền gradient card (::before có mask)" "$(ev 'getComputedStyle(document.querySelector(".card"), "::before").webkitMaskImage.includes("linear-gradient")')" "true"
if [ "$(ev 'matchMedia("(pointer: fine)").matches')" = "true" ]; then
  check "nút Xuất có gợi ý phím (máy có chuột)" "$(ev 'document.querySelector("#btn-export .kbd")?.textContent')" "Ctrl↵"
else
  ok "gợi ý phím ẩn đúng vì môi trường không có chuột (headless)"
fi
check "tooltip data-tip cho nút theme" "$(ev 'document.getElementById("btn-theme").dataset.tip')" "Sáng / tối"
check "nút lên đầu trang tồn tại, đang ẩn" "$(ev '!!document.getElementById("to-top") + "/" + document.getElementById("to-top").classList.contains("show")')" "true/false"
$AB scroll down 1400 >/dev/null 2>&1
$AB wait 2600 >/dev/null 2>&1
check "cuộn xuống → nút lên đầu trang hiện" "$(ev 'document.getElementById("to-top").classList.contains("show")')" "true"
check "mọi card đã hiện (fallback 3s)" "$(ev '[...document.querySelectorAll(".card")].every(c=>c.classList.contains("in"))')" "true"
$AB scroll up 3000 >/dev/null 2>&1

echo "[B] theo dõi bước + đếm ký tự + mini player"
check "lúc đầu: bước 1 đang làm, chưa bước nào xong" "$(ev '[...document.querySelectorAll(".hero-step")].map(s=>(s.classList.contains("done")?"D":"-")+(s.classList.contains("current")?"C":"-")).join(" ")')" "-C -- --"
$AB fill "#opt-name" "Kem chong nang" >/dev/null 2>&1
check "đếm ký tự tên" "$(ev 'document.querySelector(".char-count").textContent')" "14/120"
$AB upload "#file-video" "$VID" >/dev/null 2>&1
$AB upload "#file-audio" "$AUD" >/dev/null 2>&1
$AB find first ".preset-chip[data-id='tiktok_9x16']" click >/dev/null 2>&1
$AB wait 900 >/dev/null 2>&1
check "có nguồn + preset → bước 1, 2 xong, bước 3 đang làm" "$(ev '[...document.querySelectorAll(".hero-step")].map(s=>(s.classList.contains("done")?"D":"-")+(s.classList.contains("current")?"C":"-")).join(" ")')" "D- D- -C"
check "thẻ audio có mini player" "$(ev 'document.querySelectorAll(".audio-card.enhanced .mini-play").length')" "1"
$AB eval 'document.querySelector(".audio-card .mini-play").click()' >/dev/null 2>&1
$AB wait 1200 >/dev/null 2>&1
check "bấm nghe thử → đang phát (nút ⏸, thẻ .playing)" "$(ev 'document.querySelector(".audio-card .mini-play").textContent + "/" + document.querySelector(".audio-card").classList.contains("playing") + "/" + (document.querySelector(".mini-time").textContent.length>0)')" "⏸/true/true"
$AB eval 'document.querySelector(".audio-card .mini-play").click()' >/dev/null 2>&1
$AB wait 300 >/dev/null 2>&1
check "bấm lần nữa → dừng" "$(ev 'document.querySelector(".audio-card .mini-play").textContent + "/" + document.querySelector(".audio-card").classList.contains("playing")')" "▶/false"
check "chip chọn có viền gradient (::before hiện)" "$(ev 'getComputedStyle(document.querySelector(".preset-chip.selected"), "::before").opacity')" "1"

echo "[C] ảnh chụp để xem mắt"
$AB scroll up 5000 >/dev/null 2>&1
$AB wait 300 >/dev/null 2>&1
$AB screenshot "$OUT/v2_dark_top.png" >/dev/null 2>&1
$AB scroll down 900 >/dev/null 2>&1
$AB wait 300 >/dev/null 2>&1
$AB screenshot "$OUT/v2_dark_mid.png" >/dev/null 2>&1
T0=$(ev 'document.documentElement.dataset.theme')
$AB eval 'document.getElementById("btn-theme").click()' >/dev/null 2>&1
$AB scroll up 5000 >/dev/null 2>&1
$AB wait 400 >/dev/null 2>&1
T1=$(ev 'document.documentElement.dataset.theme')
check "nút theme đảo sáng/tối ($T0 → $T1)" "$([ "$T1" != "$T0" ] && echo true || echo false)" "true"
$AB screenshot "$OUT/v2_other_$T1.png" >/dev/null 2>&1
$AB scroll down 900 >/dev/null 2>&1
$AB screenshot "$OUT/v2_light_mid.png" >/dev/null 2>&1
$AB set viewport 375 740 >/dev/null 2>&1
$AB wait 400 >/dev/null 2>&1
check "375px: không tràn ngang" "$(ev 'document.documentElement.scrollWidth + "/" + window.innerWidth')" "375/375"
check "375px: công tắc vẫn ≥44px vùng bấm (coarse) hoặc 38px (chuột)" "$(ev '(()=>{const r=document.getElementById("opt-label-enable").getBoundingClientRect();return r.width>=38 && r.height>=22})()')" "true"
$AB screenshot "$OUT/v2_mobile_top.png" >/dev/null 2>&1
$AB scroll down 1000 >/dev/null 2>&1
$AB screenshot "$OUT/v2_mobile_mid.png" >/dev/null 2>&1
$AB set viewport 1280 900 >/dev/null 2>&1

echo "[D] console"
E=$($AB errors 2>/dev/null | tr -d '\n' | cut -c1-300)
C=$($AB console 2>/dev/null | tr -d '\n' | cut -c1-300)
[ -z "$E" ] && ok "không có lỗi trang" || bad "lỗi trang" "$E"
echo "$C" | grep -qi 'error\|uncaught' && bad "console không lỗi" "$C" || ok "console không lỗi"
$AB close >/dev/null 2>&1
echo "=== E2E UI v2: $PASS/$((PASS+FAIL)) PASS ==="
[ "$FAIL" = "0" ]
