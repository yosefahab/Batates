#!/usr/bin/env python3
# Tato by YosefAhab, Copyright (c) 2027 YosefAhab
# SPDX-License-Identifier: CC-BY-NC-ND-4.0
"""Draws Tato, the default pet, and the app icon made from his face.

Tato is a puppet of separate parts. A Pose says how the parts stand, and each
animation is a function from a frame number to a Pose. To add an animation, add
such a function to ANIMATIONS, then describe it in assets/pets/tato/pet.toml.

Usage:
    draw_tato.py <assets-dir>
"""

import math
import sys
from dataclasses import dataclass
from PIL import Image, ImageChops, ImageDraw

SIZE = 96  # one frame is SIZE x SIZE
GROUND, CX = 96, 48  # where he stands
SS = 8  # shapes are drawn this much larger, then reduced to hard pixels
FRAMES = 8

INK, WHITE, SHADE, NOTE = (
    (24, 24, 30, 255),
    (255, 255, 255, 255),
    (196, 196, 204, 255),
    (124, 77, 255, 255),
)


@dataclass(frozen=True)
class Pose:
    lift: int = 0  # whole body up
    squash: int = 0  # body down, feet stay
    lean: int = 0  # torso shift at the shoulders
    tilt: float = 0  # head angle, degrees
    head: tuple = (0, 0)
    band: int = 0  # headband up, away from the head
    arm_l: float = 22  # degrees from straight down, outwards
    arm_r: float = 24
    bend_l: float = 0  # extra angle of the forearm
    bend_r: float = 0
    foot_l: tuple = (-3.2, 0)
    foot_r: tuple = (4.2, 0)
    bag: float = 0  # bag swing, degrees
    look: tuple = (0, 0)
    eyes: str = "open"
    extra: tuple = ()  # (kind, x, y), x from the middle of the canvas
    side: bool = False  # turned to the right: his left limbs on screen are nearer


def part(img, draw_shape, shade=None, slide=lambda mask: mask):
    """Draws one body part with a one-pixel outline. `slide` moves its pixels first."""

    def mask(fn):
        m = Image.new("L", (SIZE * SS, SIZE * SS))
        fn(ImageDraw.Draw(m))
        return slide(m.resize((SIZE, SIZE), Image.BOX).point(lambda v: 255 if v >= 128 else 0))

    m = mask(draw_shape)
    grown = m
    for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
        moved = Image.new("L", (SIZE, SIZE))
        moved.paste(m, (dx, dy))
        grown = ImageChops.lighter(grown, moved)
    img.paste(INK, mask=grown)
    img.paste(WHITE, mask=m)
    if shade:
        img.paste(SHADE, mask=ImageChops.multiply(m, mask(shade)))


def s(p):
    return (p[0] * SS, p[1] * SS)


def poly(pts):
    return lambda d: d.polygon([s(p) for p in pts], fill=255)


def oval(c, rx, ry):
    return lambda d: d.ellipse([*s((c[0] - rx, c[1] - ry)), *s((c[0] + rx, c[1] + ry))], fill=255)


def stroke(pts, w):
    def fn(d):
        d.line([s(p) for p in pts], fill=255, width=round(w * SS), joint="curve")
        for p in pts:
            oval(p, w / 2, w / 2)(d)

    return fn


def turn(p, c, deg):
    a = math.radians(deg)
    x, y = p[0] - c[0], p[1] - c[1]
    return (c[0] + x * math.cos(a) - y * math.sin(a), c[1] + x * math.sin(a) + y * math.cos(a))


EYES = {
    "open": [(0, 0), (1, 0), (0, 1), (1, 1)],
    "wide": [(i, j) for i in (0, 1) for j in (-1, 0, 1)],
    "shut": [(-1, 1), (0, 1), (1, 1), (2, 1)],
    "happy": [(-1, 1), (0, 0), (1, 0), (2, 1)],
}


def draw_head(img, centre, pivot, p):
    """Draws the head and headphones around `centre`, tilted around `pivot`.

    The tilt slides whole rows and columns of each upright shape, and the outline
    is drawn around the result. Edges stay straight and outlines stay closed.
    """
    R = lambda x, y: (centre[0] + x, centre[1] + y)
    slope = math.tan(math.radians(p.tilt))
    row = lambda y: round((pivot[1] - y) * slope)
    column = lambda x: round((x - pivot[0]) * slope)

    def slide(mask):
        rows, columns = Image.new("L", mask.size), Image.new("L", mask.size)
        for y in range(SIZE):
            rows.paste(mask.crop((0, y, SIZE, y + 1)), (row(y), y))
        for x in range(SIZE):
            columns.paste(rows.crop((x, 0, x + 1, SIZE)), (x, column(x)))
        return columns

    top = -16 - p.band
    band = [R(-17.5, -2), R(-16.8, top - 0.5), R(17, top + 0.5), R(18, -2)]
    part(img, stroke(band, 1.9), slide=slide)
    for x in (-14.5, 15.0):
        part(img, oval(R(x, -1.5), 3, 4), slide=slide)
    part(
        img,
        poly([R(-12, -10.5), R(13, -10.5), R(13.6, 7), R(11.5, 10), R(-11.5, 9.5), R(-13.2, 8)]),
        shade=poly([R(11.6, -12), R(20, -12), R(20, 14), R(2, 14), R(4, 8.6), R(10, 7)]),
        slide=slide,
    )

    for x in (-7, 6):
        ex, ey = centre[0] + x + p.look[0], centre[1] - 3 + p.look[1]
        ex += row(ey)
        ey += column(ex)
        for i, j in EYES[p.eyes]:
            img.putpixel((ex + i, ey + j), INK)


GLYPHS = {
    "note": ["..##", "..#.", "..#.", "###.", "###."],
    "z": ["####", "..#.", ".#..", "####"],
    "!": ["##", "##", "##", "..", "##"],
}


def draw_glyph(img, kind, x, y):
    rows = enumerate(GLYPHS[kind])
    on = {(CX + x + i, y + j) for j, r in rows for i, c in enumerate(r) if c == "#"}
    around = {(a + u, b + v) for a, b in on for u, v in ((1, 0), (-1, 0), (0, 1), (0, -1))}
    for p in around - on:
        img.putpixel(p, WHITE)
    for p in on:
        img.putpixel(p, NOTE if kind == "note" else INK)


def draw(p):
    """Draws one frame, from the back part to the front part."""
    img = Image.new("RGBA", (SIZE, SIZE))
    hip = (CX, GROUND - 15 - p.lift + p.squash)
    top = (CX + p.lean, hip[1] - 20)
    neck = (top[0], top[1] - 6)
    head = (top[0] + p.head[0], top[1] - 18 + p.head[1])

    def leg(hip_x, foot):
        f = (CX + foot[0], GROUND - 1.5 - p.lift - foot[1])
        h = (hip[0] + hip_x, hip[1])
        bend = max(0, 13.5 - math.dist(f, h)) * 0.6
        part(img, stroke([h, ((f[0] + h[0]) / 2 + bend, (f[1] + h[1]) / 2), f], 2.4))

    def arm(side, ang, bend, shoulder=4.2):
        sh = (top[0] + side * shoulder, top[1] + 2.2)
        a = math.radians(ang)
        e = (sh[0] + side * math.sin(a) * 6.5, sh[1] + math.cos(a) * 6.5)
        a = math.radians(ang + bend)
        h = (e[0] + side * math.sin(a) * 7, e[1] + math.cos(a) * 7)
        part(img, stroke([sh, e, h], 2.2))

    legs = [(-1.8, p.foot_l), (2.2, p.foot_r)]
    for hip_x, foot in reversed(legs) if p.side else legs:
        leg(hip_x, foot)
    if not p.side:
        arm(-1, p.arm_l, p.bend_l)
    arm(1, p.arm_r, p.bend_r)
    part(img, stroke([(neck[0], neck[1] - 4), (top[0], top[1] + 1)], 2.2))
    part(
        img,
        poly(
            [
                (top[0] - 3, top[1]),
                (top[0] + 3, top[1]),
                (top[0] + 5, top[1] + 3),
                (hip[0] + 4.8, hip[1] + 1),
                (hip[0] - 4.8, hip[1] + 1),
                (top[0] - 5, top[1] + 3),
            ]
        ),
        shade=poly(
            [
                (top[0] + 3, top[1]),
                (top[0] + 9, top[1]),
                (hip[0] + 9, hip[1] + 2),
                (hip[0] + 3, hip[1] + 2),
            ]
        ),
    )
    pin = (hip[0] - 3.5, hip[1] - 4)
    part(img, stroke([(top[0] + 3.6, top[1] + 0.6), pin], 1.9))
    B = lambda x, y: turn((hip[0] - 5.5 + x, hip[1] + 2 + y), pin, 12 + p.bag)
    part(
        img,
        poly([B(-4.6, -4.6), B(4.6, -4.6), B(4.6, 4.8), B(-4.6, 4.8)]),
        shade=poly([B(-9, 3), B(9, 3), B(9, 9), B(-9, 9)]),
    )
    if p.side:
        arm(-1, p.arm_l, p.bend_l, shoulder=3)
    draw_head(img, head, neck, p)
    for glyph in p.extra:
        draw_glyph(img, *glyph)
    return img


def wave(i, k=1, ph=0):
    return math.sin(2 * math.pi * (i * k / FRAMES + ph))


def idle(i):
    b = 0.5 + 0.5 * wave(i)
    return Pose(
        squash=round(b),
        arm_l=22 + 3 * b,
        arm_r=24 + 3 * b,
        eyes="shut" if i == FRAMES - 2 else "open",
        bag=2 * b,
    )


# One step cycle of one foot: (distance from the middle, height). On the ground
# it moves back STRIDE pixels per frame. He moves forward by the same amount when
# speed = STRIDE * fps in pet.toml, so the foot stays in place on the screen.
STRIDE = 3
STEP = [(6, 0), (3, 0), (0, 0), (-3, 0), (-6, 0), (-5, 3), (0, 5), (5, 3)]
assert all(a - b == STRIDE for (a, _), (b, _) in zip(STEP[:4], STEP[1:5]))


def walk(i):
    foot = lambda k: STEP[k % FRAMES]
    down = lambda k: (1, 1, 0, 0)[k % 4]  # he sinks at contact and rises over the foot
    near, far = foot(i), foot(i + FRAMES // 2)
    swing = math.cos(2 * math.pi * i / FRAMES)  # 1 when the near foot is in front
    return Pose(
        side=True,
        squash=down(i),
        lean=1,
        look=(2, 0),
        head=(0, down(i - 1) - down(i)),
        band=down(i - 1) - down(i - 2),
        arm_l=2 + 30 * swing,
        bend_l=-12,
        arm_r=4 + 30 * swing,
        bend_r=14,
        foot_l=(near[0] - 0.5, near[1]),
        foot_r=(far[0] + 1.5, far[1]),
        bag=8 * math.cos(2 * math.pi * (i - 1) / FRAMES),
    )


def vibe(i):
    a = wave(i)
    d = abs(a)
    half = FRAMES // 2
    return Pose(
        tilt=8 * a,
        squash=round(1.5 * d),
        band=round(abs(wave(i - 1))),
        eyes="happy",
        arm_l=18 + 12 * d,
        arm_r=18 + 12 * d,
        bend_l=35,
        bend_r=35,
        foot_r=(4.2, 2.5 * (a > 0.3)),
        bag=6 * a,
        extra=(("note", -27 if i < half else 24, 32 - (i % half) * 3),),
    )


def hello(i):
    a = wave(i, 2)
    return Pose(
        tilt=-5,
        arm_r=100,
        bend_r=32 + 26 * a,
        eyes="happy" if 1 < i < FRAMES - 1 else "open",
        squash=round(0.5 + 0.5 * a),
    )


def hop(i):
    lift = (0, 0, 2, 6, 7, 4, 0, 0)[i]
    tuck = 4 if lift > 3 else 0
    return Pose(
        lift=lift,
        squash=(0, 4, 0, 0, 0, 0, 3, 1)[i],
        arm_l=22 + 14 * lift,
        arm_r=24 + 14 * lift,
        foot_l=(-3.2, tuck),
        foot_r=(4.2, tuck),
        band=(0, 0, 0, 0, 1, 2, 0, 0)[i],
        eyes="happy" if lift else "open",
        bag=-3 * lift,
    )


def nap(i):
    down = round(0.5 + 0.5 * wave(i))
    return Pose(
        squash=11 + down,
        foot_l=(7.5, 0),
        foot_r=(11, 0),
        tilt=10,
        head=(-1, 2),
        eyes="shut",
        arm_l=14,
        arm_r=14,
        bend_r=-10,
        bag=-8,
        extra=(("z", 24, 36 - i * 2),) if i < FRAMES - 1 else (),
    )


def drag(i):
    a = wave(i)
    return Pose(
        lift=6,
        arm_l=150 + 10 * a,
        arm_r=150 - 10 * a,
        tilt=4 * a,
        eyes="wide",
        foot_l=(-3 + 3 * a, -2),
        foot_r=(3.5 + 3 * a, -2),
        bag=16 * wave(i, ph=-0.15),
        extra=(("!", 23, 16 + (i % 2)),),
    )


ANIMATIONS = [idle, walk, vibe, hello, hop, nap, drag]


def main():
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    assets = sys.argv[1]

    for animation in ANIMATIONS:
        strip = Image.new("RGBA", (FRAMES * SIZE, SIZE))
        for i in range(FRAMES):
            strip.paste(draw(animation(i)), (i * SIZE, 0))
        strip.save(f"{assets}/pets/tato/{animation.__name__}.png")

    face = Image.new("RGBA", (SIZE, SIZE))
    draw_head(face, (CX, CX), (CX, CX), Pose())
    face = face.crop(face.getbbox())
    zoom = 256 // max(face.size)
    face = face.resize((face.width * zoom, face.height * zoom), Image.NEAREST)
    icon = Image.new("RGBA", (256, 256))
    icon.paste(face, ((256 - face.width) // 2, (256 - face.height) // 2))
    icon.save(f"{assets}/icon.png")
    icon.save(f"{assets}/icon.ico", sizes=[(n, n) for n in (16, 32, 48, 64, 128, 256)])


if __name__ == "__main__":
    main()
