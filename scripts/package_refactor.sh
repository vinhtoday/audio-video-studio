#!/usr/bin/env bash
# Đóng gói bàn giao: tái cấu trúc UI (css/js module + bảng tài nguyên tĩnh).
set -euo pipefail

REPO=/home/z/my-project/radio-video-merger
BASE=cafb8f8            # F4 baseline
OUT=/home/z/my-project/download/radio-video-merger-refactor-ui
LOGS=/home/z/my-project

cd "$REPO"
if [ -n "$(git status --porcelain)" ]; then
  echo "Cây nguồn còn thay đổi chưa commit — dừng." >&2
  exit 1
fi
HEAD=$(git rev-parse --short=7 HEAD)
COUNT=$(git rev-list --count "$BASE..$HEAD")
if [ "$COUNT" -ne 1 ]; then
  echo "Kỳ vọng đúng 1 commit sau $BASE, thấy $COUNT — dừng." >&2
  exit 1
fi

rm -rf "$OUT"
mkdir -p "$OUT/patches" "$OUT/so-anh" "$OUT/hoi-qui"

git -c core.quotepath=false format-patch --reverse --zero-commit --no-numbered \
  --signature="radio-video-merger" -o "$OUT/patches" "$BASE..$HEAD"
git diff "$BASE..$HEAD" > "$OUT/tat-ca-thay-doi.patch"
git diff --stat "$BASE..$HEAD" > "$OUT/changes.stat.txt"
git log --oneline "$BASE..$HEAD" > "$OUT/commits.txt"
git archive --format=tar.gz -o "$OUT/radio-video-merger-src.tar.gz" "$HEAD"

cp "$LOGS"/ref_reg2_e2e_f2_control.log "$OUT/hoi-qui/" 2>/dev/null || true
cp "$LOGS"/ref_reg2_e2e_f2_api_doc.log "$OUT/hoi-qui/" 2>/dev/null || true
cp "$LOGS"/ref_reg_body.log "$OUT/hoi-qui/" 2>/dev/null || true
cp "$LOGS"/ref_reg2_p1.log "$OUT/hoi-qui/" 2>/dev/null || true
cp "$LOGS"/ref_reg2_p2.log "$OUT/hoi-qui/" 2>/dev/null || true
cp "$LOGS"/ref_reg2_a1.log "$OUT/hoi-qui/" 2>/dev/null || true
cp "$LOGS"/ref_reg_c2.log "$OUT/hoi-qui/" 2>/dev/null || true
cp "$LOGS"/ref_reg_f3asr.log "$OUT/hoi-qui/" 2>/dev/null || true
cp "$LOGS"/ref_reg_f3ui.log "$OUT/hoi-qui/" 2>/dev/null || true
cp "$LOGS"/ref_reg_f4.log "$OUT/hoi-qui/" 2>/dev/null || true
cp "$LOGS"/ref_reg2_a3.log "$OUT/hoi-qui/" 2>/dev/null || true

# Ảnh so sánh trước/sau (bản rút gọn: 8 ảnh nền + bản đầy đủ trong tar)
mkdir -p "$OUT/so-anh/truoc" "$OUT/so-anh/sau"
for f in home-desktop-dark.png home-desktop-light.png home-mobile-dark.png home-mobile-light.png \
         home-desktop-dark-full.png home-desktop-light-full.png with-clip.png tab-sub.png tab-post.png; do
  cp "$LOGS/shots_before/$f" "$OUT/so-anh/truoc/" 2>/dev/null || true
  cp "$LOGS/shots_after/$f" "$OUT/so-anh/sau/" 2>/dev/null || true
done

# Log cổng build/test/clippy
cd "$REPO"
PATH="$HOME/.cargo/bin:$PATH"
cargo build --release --locked > "$OUT/hoi-qui/build-release.log" 2>&1
cargo test --release --locked > "$OUT/hoi-qui/test-release.log" 2>&1
cargo clippy --release --all-targets --locked -- -D warnings > "$OUT/hoi-qui/clippy.log" 2>&1
tail -2 "$OUT/hoi-qui/test-release.log" | head -1 >> /dev/null

# So ảnh lần cuối (log đầy đủ)
python3 scripts/refactor_compare.py > "$OUT/so-anh/ket-qua-so-anh.txt" 2>&1 || true
cp "$OUT/so-anh/ket-qua-so-anh.txt" /tmp/soanh.txt || true

# Kiểm tra gói
git apply --check -R "$OUT/tat-ca-thay-doi.patch" && echo "patch áp đảo: OK"
echo "Gói xong: $OUT"
