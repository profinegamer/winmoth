#!/usr/bin/env python3
"""Generate winmoth.png — an amber moth over four window panes."""
from PIL import Image, ImageDraw

S = 512
img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
d = ImageDraw.Draw(img)

# Dark rounded-square backdrop (matches MothCut).
d.rounded_rectangle([16, 16, S - 16, S - 16], radius=96, fill=(24, 22, 30, 255))

# Four window panes behind the moth, muted violet.
pane = (79, 72, 110, 255)
for x0, y0 in [(96, 96), (272, 96), (96, 272), (272, 272)]:
    d.rounded_rectangle([x0, y0, x0 + 144, y0 + 144], radius=18, fill=pane)

# Moth wings (amber ellipses, upper bigger than lower).
amber = (232, 176, 75, 255)
amber_dark = (196, 138, 44, 255)
d.ellipse([86, 130, 250, 300], fill=amber)          # upper left
d.ellipse([262, 130, 426, 300], fill=amber)         # upper right
d.ellipse([120, 280, 248, 400], fill=amber_dark)    # lower left
d.ellipse([264, 280, 392, 400], fill=amber_dark)    # lower right

# Wing spots.
spot = (24, 22, 30, 255)
for cx, cy in [(168, 205), (344, 205)]:
    d.ellipse([cx - 22, cy - 22, cx + 22, cy + 22], fill=spot)

# Body + head + antennae.
d.rounded_rectangle([238, 150, 274, 410], radius=18, fill=(40, 34, 24, 255))
d.ellipse([228, 108, 284, 164], fill=(40, 34, 24, 255))
d.line([(244, 116), (196, 58)], fill=amber, width=10)
d.line([(268, 116), (316, 58)], fill=amber, width=10)
for cx, cy in [(196, 58), (316, 58)]:
    d.ellipse([cx - 13, cy - 13, cx + 13, cy + 13], fill=amber)

img.save("winmoth.png")
print("wrote winmoth.png")
