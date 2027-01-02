#!/usr/bin/env python3
# Tato by YosefAhab, Copyright (c) 2027 YosefAhab
# SPDX-License-Identifier: CC-BY-NC-ND-4.0
"""Draws Tato, the default pet, and the app icon made from his face.

Tato is a puppet of separate parts. A Pose says how the parts stand, and each
animation is a function from a frame number to a Pose. To add an animation, add
such a function to ANIMATIONS, then add its row to assets/pets/tato/pet.toml.

Usage:
    draw_tato.py <assets-dir>
"""

import math
import sys
from dataclasses import dataclass, replace
from PIL import Image, ImageChops, ImageDraw, ImageFilter

W, H = 64, 88  # one frame
GROUND, CX = 84, 32  # where he stands
SS = 8  # shapes are drawn this much larger, then reduced to hard pixels
COLUMNS = 8
HEAD_BOTTOM = 42

INK, WHITE, SHADE, NOTE = (
    (24, 24, 30, 255),
    (255, 255, 255, 255),
    (196, 196, 204, 255),
    (124, 77, 255, 255),
)


@dataclass(frozen=True)
class Pose:
    lift: float = 0  # whole body up
    squash: float = 0  # body down, feet stay
    lean: float = 0  # torso shift at the shoulders
    tilt: float = 0  # head angle, degrees
    head: tuple = (0, 0)
    band: float = 0  # headband bounce
    arm_l: float = 22  # degrees from straight down, outwards
    arm_r: float = 24
    bend_l: float = 0  # extra angle of the forearm
    bend_r: float = 0
    foot_l: tuple = (-3.2, 0)
    foot_r: tuple = (4.2, 0)
    bag: float = 0  # bag swing, degrees
    look: tuple = (0, 0)
    eyes: str = "open"
    extra: tuple = ()  # (kind, x, y)


def part(img, draw_shape, fill=WHITE, shade=None):
    """Draws one body part with a one-pixel outline."""

    def mask(fn):
        m = Image.new("L", (W * SS, H * SS))
        fn(ImageDraw.Draw(m))
        return m.resize((W, H), Image.BOX).point(lambda v: 255 if v >= 128 else 0)

    m = mask(draw_shape)
    grown = m
    for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
        moved = Image.new("L", (W, H))
        moved.paste(m, (dx, dy))
        grown = ImageChops.lighter(grown, moved)
    img.paste(INK, mask=grown)
    img.paste(fill, mask=m)
    if shade:
        img.paste(SHADE, mask=ImageChops.multiply(m, mask(shade)))


def s(p):
    return (p[0] * SS, p[1] * SS)


def poly(pts):
    return lambda d: d.polygon([s(p) for p in pts], fill=255)


def stroke(pts, w):
    def fn(d):
        d.line([s(p) for p in pts], fill=255, width=round(w * SS), joint="curve")
        r = w / 2
        for x, y in pts:
            d.ellipse([*s((x - r, y - r)), *s((x + r, y + r))], fill=255)

    return fn


def turn(p, c, deg):
    a = math.radians(deg)
    x, y = p[0] - c[0], p[1] - c[1]
    return (c[0] + x * math.cos(a) - y * math.sin(a), c[1] + x * math.sin(a) + y * math.cos(a))


def draw(p):
    """Draws one frame, from the back part to the front part."""
    img = Image.new("RGBA", (W, H))
    up = -p.lift
    hip = (CX, GROUND - 15 + up + p.squash)
    top = (CX + p.lean, hip[1] - 20)
    neck = (top[0] + p.head[0] * 0.5, top[1] - 6 + p.head[1] * 0.5)
    hc = (CX + p.lean + p.head[0], top[1] - 18 + p.head[1])
    R = lambda x, y: turn((hc[0] + x, hc[1] + y), (neck[0], neck[1]), p.tilt)

    b = p.band
    part(img, stroke([R(-17.5, -2), R(-16.8, -16.5 - b), R(17, -15.5 - b), R(18, -2)], 1.9))
    for x in (-14.5, 15.0):
        c = R(x, -1.5)
        part(
            img,
            lambda d, c=c: d.ellipse(
                [*s((c[0] - 3, c[1] - 4)), *s((c[0] + 3, c[1] + 4))], fill=255
            ),
        )
    for hx, foot in ((-1.8, p.foot_l), (2.2, p.foot_r)):
        f = (CX + foot[0], GROUND - 1.5 + up - foot[1])
        h = (hip[0] + hx, hip[1])
        need = math.dist(f, h)
        knee = ((f[0] + h[0]) / 2 + max(0, 13.5 - need) * 0.6, (f[1] + h[1]) / 2)
        part(img, stroke([h, knee, f], 2.4))

    def arm(side, ang, bend):
        sh = (top[0] + side * 4.2, top[1] + 2.2)
        a = math.radians(ang)
        e = (sh[0] + side * math.sin(a) * 6.5, sh[1] + math.cos(a) * 6.5)
        a = math.radians(ang + bend)
        h = (e[0] + side * math.sin(a) * 7, e[1] + math.cos(a) * 7)
        part(img, stroke([sh, e, h], 2.2))

    arm(-1, p.arm_l, p.bend_l)
    arm(1, p.arm_r, p.bend_r)
    part(img, stroke([(neck[0], neck[1] - 4), (top[0], top[1] + 1)], 2.2))
    body = [
        (top[0] - 3, top[1]),
        (top[0] + 3, top[1]),
        (top[0] + 5, top[1] + 3),
        (hip[0] + 4.8, hip[1] + 1),
        (hip[0] - 4.8, hip[1] + 1),
        (top[0] - 5, top[1] + 3),
    ]
    part(
        img,
        poly(body),
        shade=poly(
            [
                (top[0] + 3, top[1]),
                (top[0] + 9, top[1]),
                (hip[0] + 9, hip[1] + 2),
                (hip[0] + 3, hip[1] + 2),
            ]
        ),
    )
    bc = (hip[0] - 5.5, hip[1] + 2)
    pin = (hip[0] - 3.5, hip[1] - 4)
    part(img, stroke([(top[0] + 3.6, top[1] + 0.6), pin], 1.9))
    B = lambda x, y: turn((bc[0] + x, bc[1] + y), pin, 12 + p.bag)
    part(
        img,
        poly([B(-4.6, -4.6), B(4.6, -4.6), B(4.6, 4.8), B(-4.6, 4.8)]),
        shade=poly([B(-9, 3), B(9, 3), B(9, 9), B(-9, 9)]),
    )
    head = [R(-12, -10.5), R(13, -10.5), R(13.6, 7), R(11.5, 10), R(-11.5, 9.5), R(-13.2, 8)]
    part(
        img,
        poly(head),
        shade=poly([R(11.6, -12), R(20, -12), R(20, 14), R(2, 14), R(4, 8.6), R(10, 7)]),
    )

    px = img.load()
    for x in (-6.2, 6.8):
        ex, ey = R(x + p.look[0], -2.5 + p.look[1])
        ex, ey = round(ex - 1), round(ey - 1)
        cells = {
            "open": [(0, 0), (1, 0), (0, 1), (1, 1)],
            "wide": [(i, j) for i in (0, 1) for j in (-1, 0, 1)],
            "shut": [(-1, 1), (0, 1), (1, 1), (2, 1)],
            "happy": [(-1, 1), (0, 0), (1, 0), (2, 1)],
        }[p.eyes]
        for i, j in cells:
            px[ex + i, ey + j] = INK
    glyph = {
        "note": ["..##", "..#.", "..#.", "###.", "###."],
        "z": ["####", "..#.", ".#..", "####"],
        "!": ["##", "##", "##", "..", "##"],
    }
    for kind, x, y in p.extra:
        on = {
            (x + i, y + j) for j, r in enumerate(glyph[kind]) for i, c in enumerate(r) if c == "#"
        }
        for i, j in {
            (a + u, b + v) for a, b in on for u, v in ((1, 0), (-1, 0), (0, 1), (0, -1))
        } - on:
            px[i, j] = WHITE
        for i, j in on:
            px[i, j] = NOTE if kind == "note" else INK
    return img


def wave(i, n, k=1, ph=0):
    return math.sin(2 * math.pi * (i * k / n + ph))


def idle(i, n):
    b = 0.5 + 0.5 * wave(i, n)
    return Pose(
        squash=round(b),
        arm_l=22 + 3 * b,
        arm_r=24 + 3 * b,
        eyes="shut" if i == n - 2 else "open",
        bag=2 * b,
    )


def walk(i, n):
    a = wave(i, n)
    c = math.cos(2 * math.pi * i / n)
    return Pose(
        squash=round(abs(a) * 1.4),
        lean=1,
        head=(1, 0),
        look=(2, 0),
        arm_l=16 - 14 * a,
        arm_r=16 - 14 * a,
        bend_l=8,
        bend_r=8,
        foot_l=(6.5 * a, max(0, 4 * c)),
        foot_r=(-6.5 * a, max(0, -4 * c)),
        bag=9 * wave(i, n, 1, -0.12),
        tilt=1.5 * a,
    )


def vibe(i, n):
    a = wave(i, n)
    d = abs(wave(i, n))
    return Pose(
        tilt=9 * a,
        squash=round(1.5 * d),
        band=d,
        eyes="happy",
        arm_l=18 + 12 * d,
        arm_r=18 + 12 * d,
        bend_l=35,
        bend_r=35,
        foot_r=(4.2, 2.5 * (a > 0.3)),
        bag=6 * a,
        extra=(("note", 2 if i < n / 2 else 57, 22 - (i % (n // 2)) * 3),),
    )


def drag(i, n):
    a = wave(i, n)
    return Pose(
        lift=6,
        arm_l=150 + 10 * a,
        arm_r=150 - 10 * a,
        tilt=4 * a,
        eyes="wide",
        foot_l=(-3 + 3 * a, -2),
        foot_r=(3.5 + 3 * a, -2),
        bag=16 * wave(i, n, 1, -0.15),
        extra=(("!", 58, 8 + (i % 2)),),
    )


def hello(i, n):
    a = wave(i, n, 2)
    return Pose(
        tilt=-5,
        arm_r=100,
        bend_r=32 + 26 * a,
        eyes="happy" if 1 < i < n - 1 else "open",
        squash=round(0.5 + 0.5 * a),
    )


def hop(i, n):
    k = [
        dict(squash=0),
        dict(squash=4),
        dict(lift=2),
        dict(lift=6),
        dict(lift=7),
        dict(lift=4),
        dict(squash=3),
        dict(squash=1),
    ][i]
    air = k.get("lift", 0)
    tuck = 4 if air > 3 else 0
    return Pose(
        **k,
        arm_l=22 + 14 * air,
        arm_r=24 + 14 * air,
        foot_l=(-3.2, tuck),
        foot_r=(4.2, tuck),
        band=1.5 if i in (4, 5) else 0,
        eyes="happy" if air else "open",
        bag=-3 * air,
    )


def nap(i, n):
    b = 0.5 + 0.5 * wave(i, n)
    return Pose(
        squash=11 + round(b),
        foot_l=(7.5, 0),
        foot_r=(11, 0),
        tilt=9 + 2 * b,
        head=(1, 2),
        eyes="shut",
        arm_l=14,
        arm_r=14,
        bend_r=-10,
        bag=-8,
        extra=(("z", 54, 26 - i * 2),) if i < n - 1 else (),
    )


# In sheet order: the position is the row in pet.toml.
ANIMATIONS = [idle, walk, vibe, hello, hop, nap, drag]


def main():
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    assets = sys.argv[1]

    sheet = Image.new("RGBA", (COLUMNS * W, len(ANIMATIONS) * H))
    for row, animation in enumerate(ANIMATIONS):
        for column in range(COLUMNS):
            sheet.paste(draw(animation(column, COLUMNS)), (column * W, row * H))
    sheet.save(f"{assets}/pets/tato/sheet.png")

    face = draw(Pose()).crop((0, 0, W, HEAD_BOTTOM))
    face = face.crop(face.getbbox())
    zoom = 256 // max(face.size)
    face = face.resize((face.width * zoom, face.height * zoom), Image.NEAREST)
    icon = Image.new("RGBA", (256, 256))
    icon.paste(face, ((256 - face.width) // 2, (256 - face.height) // 2))
    icon.save(f"{assets}/icon.png")
    icon.save(f"{assets}/icon.ico", sizes=[(n, n) for n in (16, 32, 48, 64, 128, 256)])


if __name__ == "__main__":
    main()
