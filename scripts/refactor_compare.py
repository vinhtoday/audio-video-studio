#!/usr/bin/env python3
"""So sánh pixel ảnh TRƯỚC/SAU tái cấu trúc: tỉ lệ điểm ảnh khác nhau
phải ≤ 0.5% cho từng cặp ảnh."""
import sys
from pathlib import Path
from PIL import Image, ImageChops

before = Path("/home/z/my-project/shots_before")
after = Path("/home/z/my-project/shots_after")
LIMIT = 0.005

names = sorted(p.name for p in before.glob("*.png"))
if not names:
    print("không có ảnh trước")
    sys.exit(1)

worst = 0.0
fails = []
for name in names:
    a, b = before / name, after / name
    if not b.exists():
        fails.append((name, "thiếu ảnh sau"))
        continue
    ia, ib = Image.open(a).convert("RGB"), Image.open(b).convert("RGB")
    if ia.size != ib.size:
        fails.append((name, f"khác kích thước {ia.size} vs {ib.size}"))
        continue
    diff = ImageChops.difference(ia, ib).convert("L")
    h = diff.histogram()
    total = sum(h)
    diffpx = total - h[0]  # số pixel khác 0
    ratio = diffpx / total
    worst = max(worst, ratio)
    mark = "OK " if ratio <= LIMIT else "FAIL"
    print(f"[{mark}] {name:28} khác {diffpx}/{total} = {ratio * 100:.3f}%")
    if ratio > LIMIT:
        fails.append((name, f"{ratio * 100:.3f}%"))

print(f"\nXấu nhất: {worst * 100:.3f}% (giới hạn 0.5%)")
if fails:
    print("FAIL:", fails)
    sys.exit(1)
print("TẤT CẢ KHỚP ≤ 0.5%")
