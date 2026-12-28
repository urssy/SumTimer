"""Crops the posed screenshots to the widget and lays them side by side."""
import glob
import os
import sys

import gi

gi.require_version("GdkPixbuf", "2.0")
from gi.repository import GdkPixbuf

folder, scale = sys.argv[1], 1
order = ["empty", "one", "two", "three", "eight", "lots", "row", "list", "light", "clear", "stopwatch", "mini", "hover", "muted",
         "panel", "panel-full", "panel-stopwatch", "settings", "settings-light", "fonts", "alarm-one", "alarm-three", "alarm-light"]
names = sys.argv[3:] or order
out = sys.argv[2] if len(sys.argv) > 2 else "sheet.png"
crops = []
for name in names:
    rect = os.path.join(folder, f"look-{name}.rect")
    if not os.path.exists(rect):
        continue
    x, y, w, h = map(int, open(rect).read().split())
    image = GdkPixbuf.Pixbuf.new_from_file(os.path.join(folder, f"look-{name}.png"))
    # A window's frame can reach a pixel past the screen.
    crop = image.new_subpixbuf(x, y, min(w, image.get_width() - x), min(h, image.get_height() - y))
    crops.append(crop.scale_simple(w * scale, h * scale, GdkPixbuf.InterpType.BILINEAR))
rows, row, width = [], [], 0
for c in crops:
    if width + c.get_width() > 1900 and row:
        rows.append(row)
        row, width = [], 0
    row.append(c)
    width += c.get_width()
rows.append(row)
total = GdkPixbuf.Pixbuf.new(
    GdkPixbuf.Colorspace.RGB, True, 8,
    max(sum(c.get_width() for c in r) for r in rows), sum(max(c.get_height() for c in r) for r in rows))
total.fill(0x505860FF)
y = 0
for r in rows:
    x = 0
    for c in r:
        c.composite(total, x, y, c.get_width(), c.get_height(), x, y, 1, 1, GdkPixbuf.InterpType.NEAREST, 255)
        x += c.get_width()
    y += max(c.get_height() for c in r)
total.savev(os.path.join(folder, out), "png", [], [])
