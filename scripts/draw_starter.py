#!/usr/bin/env python3
# SPDX-License-Identifier: CC0-1.0
"""Draws the starter pet, a plain blob that is made to be drawn over.

Usage:
    draw_starter.py <starter-dir>
"""

import sys
from PIL import Image, ImageDraw

SIZE = 96  # one frame is SIZE x SIZE
CX = SIZE // 2
INK, BODY, LIGHT, CHEEK = "#2b2d42", "#ffc857", "#ffe3a3", "#f78f6a"

# One step cycle of one foot: (distance from the middle, height). On the ground
# it moves back 4 pixels per frame, which is speed / fps in pet.toml.
STEP = [(6, 0), (2, 0), (-2, 0), (-6, 0), (-3, 3), (3, 3)]


def blob(wide, tall, lift=0, feet=((-9, 0), (9, 0)), look=0, eyes="open"):
    """Draws one frame. `lift` raises the body, and each foot is (x, height)."""
    img = Image.new("RGBA", (SIZE, SIZE))
    d = ImageDraw.Draw(img)
    for x, up in feet:
        d.ellipse([CX + x - 6, 88 - up, CX + x + 5, 95 - up], fill=CHEEK, outline=INK)

    left, right = CX - wide // 2, CX + wide // 2 - 1
    bottom = 90 - lift
    top = bottom - tall
    d.rounded_rectangle([left, top, right, bottom], radius=20, fill=BODY, outline=INK, width=2)
    d.ellipse([left + 7, top + 6, left + 14, top + 10], fill=LIGHT)

    y = top + 17
    for x in (CX - 9 + look, CX + 7 + look):
        if eyes == "shut":
            d.line([x - 1, y + 3, x + 2, y + 3], fill=INK)
        else:
            d.rectangle([x, y, x + 1, y + 4], fill=INK)
    for x in (CX - 15 + look, CX + 11 + look):
        d.rectangle([x, y + 7, x + 3, y + 8], fill=CHEEK)
    if eyes == "wide":
        d.ellipse([CX - 2 + look, y + 7, CX + 1 + look, y + 11], fill=INK)
    else:
        d.line([CX - 2 + look, y + 7, CX - 1 + look, y + 8], fill=INK)
        d.line([CX + look, y + 8, CX + 1 + look, y + 7], fill=INK)
    return img


ANIMATIONS = {
    "idle": [blob(48, 42), blob(50, 40), blob(50, 40, eyes="shut"), blob(48, 42)],
    "walk": [
        blob(48, (40, 42, 42)[i % 3], look=5, feet=[STEP[(i + 3) % 6], STEP[i]])
        for i in range(len(STEP))
    ],
    "drag": [
        blob(44, 46, lift=4, feet=feet, eyes="wide")
        for feet in (((-10, 5), (8, 2)), ((-8, 2), (10, 5)))
    ],
}


def main():
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    for name, frames in ANIMATIONS.items():
        strip = Image.new("RGBA", (len(frames) * SIZE, SIZE))
        for i, frame in enumerate(frames):
            strip.paste(frame, (i * SIZE, 0))
        strip.save(f"{sys.argv[1]}/{name}.png")


if __name__ == "__main__":
    main()
