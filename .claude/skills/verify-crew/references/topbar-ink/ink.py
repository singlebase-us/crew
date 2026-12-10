"""顶栏一行的字形墨迹中线（PLAN §4.26「顶栏一行的对齐」，crew-rs#440）。

用法：python3 -I ink.py <截图.png> <rects.json>（rects.json 是 rects.js 的输出，截图紧跟着用 web shot 截，同一视口、同一 DPR）。
在每项的范围里找「和背景差得多的像素」所在的行（RGB 三通道差之和 > 60，背景取范围里最常见的颜色），墨迹上下边取第一行与
最后一行，中线是两者的中点（CSS px，离段顶）。参照是按钮图标（各 `… svg`）墨迹中线的平均；每项与它的差超过容差
（DPR 1 是 0.5px，其余 1px）就列出来并退出 1。全大写标题的墨迹就是大写字高，小写字标的就是 x-height。
"""
import json
import sys
from collections import Counter

from PIL import Image

image = Image.open(sys.argv[1]).convert("RGB")
px = image.load()
meta = json.load(open(sys.argv[2]))
dpr = meta["dpr"]
tolerance = 0.5 if dpr == 1 else 1.0
rows = {}
for item in meta["out"]:
    x0, x1 = int(item["x0"] * dpr) + 1, int(item["x1"] * dpr) - 1
    y0, y1 = int(item["y0"] * dpr) + 1, int(item["y1"] * dpr) - 1
    background = Counter(px[x, y] for x in range(x0, x1) for y in range(y0, y1)).most_common(1)[0][0]
    ink = [y for y in range(y0, y1) if any(sum(abs(a - b) for a, b in zip(px[x, y], background)) > 60 for x in range(x0, x1))]
    if not ink:
        print(f"{item['part']}: no ink found")
        sys.exit(1)
    top = ink[0] / dpr - item["segTop"]
    bottom = (ink[-1] + 1) / dpr - item["segTop"]
    rows[item["part"]] = (top, bottom, (top + bottom) / 2)
icons = [mid for part, (_, _, mid) in rows.items() if part.endswith(" svg")]
reference = sum(icons) / len(icons)
bad = []
print(f"DPR {dpr}, lang {meta['lang']}, button icon ink midline {reference:.3f}, tolerance {tolerance}")
for part, (top, bottom, mid) in rows.items():
    off = mid - reference
    print(f"  {part:28} ink {top:6.3f}-{bottom:6.3f} mid {mid:6.3f} off {off:+.3f}")
    if abs(off) > tolerance:
        bad.append(part)
if bad:
    print("off the midline: " + ", ".join(bad))
    sys.exit(1)
