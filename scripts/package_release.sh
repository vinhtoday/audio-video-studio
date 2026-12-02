#!/usr/bin/env bash
# Đóng gói 1 bản phát hành (dùng bởi .github/workflows/release.yml và chạy tay
# trên Linux để kiểm tra gói trước khi tag).
#
#   scripts/package_release.sh <file thực thi> <version> <nền tảng> <zip|tar.gz> <thư mục ra>
#
# Gói `radio-video-studio-<version>-<nền tảng>.(zip|tar.gz)` gồm 1 thư mục
# cùng tên chứa: file thực thi, `presets_config.json` (mẫu), `README.md`,
# `LICENSE` và `RELEASE-<version>.md` nếu có. Binary tải qua Artifacts mất bit
# thực thi nên script tự đặt lại quyền 755.
set -euo pipefail

if [ "$#" -ne 5 ]; then
  echo "Dùng: $0 <file thực thi> <version> <nền tảng> <zip|tar.gz> <thư mục ra>" >&2
  exit 2
fi

EXE=$1
VERSION=$2
PLATFORM=$3
FORMAT=$4
OUT=$5
ROOT=$(cd "$(dirname "$0")/.." && pwd)

[ -f "$EXE" ] || { echo "Không tìm thấy file thực thi: $EXE" >&2; exit 1; }
case "$FORMAT" in zip|tar.gz) ;; *) echo "Định dạng phải là zip hoặc tar.gz, nhận: $FORMAT" >&2; exit 2 ;; esac

PKG="radio-video-studio-${VERSION}-${PLATFORM}"
STAGE=$(mktemp -d)
trap 'rm -rf "$STAGE"' EXIT
mkdir -p "$STAGE/$PKG" "$OUT"

# Đường dẫn ra tuyệt đối để `cd` bên dưới không làm sai vị trí gói.
OUT_ABS=$(cd "$OUT" && pwd)
install -m 755 "$EXE" "$STAGE/$PKG/"
cp "$ROOT/presets_config.json" "$ROOT/README.md" "$ROOT/LICENSE" "$STAGE/$PKG/"
# Ghi chú bản phát hành đi kèm nếu có (cùng file dùng làm nội dung GitHub Release).
if [ -f "$ROOT/RELEASE-$VERSION.md" ]; then
  cp "$ROOT/RELEASE-$VERSION.md" "$STAGE/$PKG/"
else
  echo "Lưu ý: không có RELEASE-$VERSION.md — gói không kèm ghi chú bản." >&2
fi

case "$FORMAT" in
  zip)
    (cd "$STAGE" && zip -q -r -9 "$OUT_ABS/$PKG.zip" "$PKG")
    echo "$OUT/$PKG.zip"
    ;;
  tar.gz)
    # Không dùng --owner/--group (GNU tar): bsdtar trên macOS không có — script
    # phải chạy được trên cả Linux lẫn macOS (job CI và máy người dùng).
    tar -C "$STAGE" -czf "$OUT_ABS/$PKG.tar.gz" "$PKG"
    echo "$OUT/$PKG.tar.gz"
    ;;
esac
