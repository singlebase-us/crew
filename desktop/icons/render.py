#!/usr/bin/env python3
"""Render the crew app icons from crew-logo.svg.

Why not `tauri icon` (Commander, 2026-12-09): `tauri icon` downsamples one 1024 px PNG, which
blurs the 1-unit grid at 16 / 24 / 32 px, and the repo has no Tauri CLI (it would be a new
dependency). Here every size is drawn on its own (4x supersampled, then reduced), so block edges
land on whole pixels.

Regenerate after editing crew-logo.svg:
  1. python3 -B desktop/icons/render.py   (any cwd; rewrites every PNG, icon.ico, icon.icns and
     crew-logo.svg.sha256 here)
  2. mirror block changes in web/src/widgets/crewLogo.ts; crewLogo.test.ts (make web-test) fails
     until the two agree, and while crew-logo.svg.sha256 is stale (step 1 not run)
  3. commit the SVG and the regenerated files together.

crew-logo.svg holds only <rect> elements (x, y, width, height, rx, fill); the first one is the
16 x 16 plate. Needs Pillow (>= 10).
"""
import hashlib
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

from PIL import Image, ImageDraw

HERE = Path(__file__).resolve().parent
SS = 4  # supersampling factor


def rects():
    root = ET.parse(HERE / "crew-logo.svg").getroot()
    out = []
    for el in root.iter("{http://www.w3.org/2000/svg}rect"):
        g = {k: float(el.get(k, "0")) for k in ("x", "y", "width", "height", "rx")}
        fill = el.get("fill", "#000000").lstrip("#")
        out.append((g, tuple(int(fill[i:i + 2], 16) for i in (0, 2, 4)) + (255,)))
    if not out or out[0][0]["width"] != 16:
        sys.exit("render.py: the first <rect> of crew-logo.svg must be the 16 x 16 plate")
    return out


def draw(px, inset=0.0):
    """The logo at px x px, transparent outside the plate; `inset` is the margin as a share of px."""
    size = px * SS
    im = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    unit = size * (1 - 2 * inset) / 16
    off = size * inset
    for g, fill in rects():
        box = [off + g["x"] * unit, off + g["y"] * unit,
               off + (g["x"] + g["width"]) * unit - 1, off + (g["y"] + g["height"]) * unit - 1]
        d.rounded_rectangle(box, radius=g["rx"] * unit, fill=fill)
    # Box average, not Lanczos: Lanczos rings at the block edges (overshoot inside, halo outside),
    # which smears the grid again; a box filter keeps on-grid edges exactly on whole pixels.
    return im.reduce(SS)


def main():
    for name, px in (("32x32.png", 32), ("64x64.png", 64), ("128x128.png", 128),
                     ("128x128@2x.png", 256), ("icon.png", 512)):
        draw(px).save(HERE / name)
    ico = [draw(px) for px in (256, 64, 48, 32, 24, 16)]
    ico[0].save(HERE / "icon.ico", sizes=[i.size for i in ico], append_images=ico[1:])
    # macOS: Apple's grid puts the 824 px rounded square in the middle of the 1024 px canvas.
    # Pillow writes only ic07-ic14 (128-1024 px and the @2x of 16/32), so no 1x 16 px image is passed.
    mac = [draw(px, inset=100 / 1024) for px in (1024, 512, 256, 128, 64, 32)]
    mac[0].save(HERE / "icon.icns", append_images=mac[1:])
    # Stamp of the source these files came from; crewLogo.test.ts fails when the SVG has changed since.
    digest = hashlib.sha256((HERE / "crew-logo.svg").read_bytes()).hexdigest()
    (HERE / "crew-logo.svg.sha256").write_text(f"{digest}  crew-logo.svg\n")


if __name__ == "__main__":
    main()
