#!/usr/bin/env python3
# Tato by YosefAhab, Copyright (c) 2027 YosefAhab
# SPDX-License-Identifier: CC-BY-NC-ND-4.0
"""Draws Tato, the default pet, and the app icon made from his face.

Tato is a puppet of separate parts. A Pose says how the parts stand, and each
animation is a function from a frame number to a Pose. To add an animation, add
such a function and its number of frames to ANIMATIONS, then describe it in
assets/pets/tato/pet.toml.

Usage:
    draw_tato.py <assets-dir>
"""

import math
import sys
from dataclasses import dataclass, replace
from PIL import Image, ImageChops, ImageDraw

SIZE = 96  # one frame is SIZE x SIZE
GROUND, CX = 96, 48  # where he stands
SS = 8  # shapes are drawn this much larger, then reduced to hard pixels
FRAMES = 8  # in most animations

INK, WHITE, SHADE, NOTE = (
    (24, 24, 30, 255),
    (255, 255, 255, 255),
    (196, 196, 204, 255),
    (124, 77, 255, 255),
)
GUM, GUM_SHADE = (255, 143, 190, 255), (226, 104, 160, 255)
POTATO, POTATO_SHADE = (214, 168, 104, 255), (172, 126, 70, 255)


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
    hand_l: tuple = None  # where a hand is, in place of the angles of its arm
    hand_r: tuple = None
    phones: int = 0  # headphones up, off the ears
    spin: float = 1  # width of the headphones while they turn
    dark: float = 0  # 1 is a black shape with white eyes
    behind: tuple = ()  # things drawn behind him, as functions of the image
    front: tuple = ()  # things drawn in front of him


def part(img, draw_shape, shade=None, slide=lambda mask: mask, fill=WHITE, shade_fill=SHADE):
    """Draws one part with a one-pixel outline. `slide` moves its pixels first."""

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
    img.paste(fill, mask=m)
    if shade:
        img.paste(shade_fill, mask=ImageChops.multiply(m, mask(shade)))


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
    "dizzy": [(-1, -1), (2, -1), (0, 0), (1, 0), (0, 1), (1, 1), (-1, 2), (2, 2)],
}


def darken(img, amount):
    """Turns everything that is not transparent towards black."""
    ink = Image.new("RGBA", img.size, INK)
    ink.putalpha(img.getchannel("A"))
    img.paste(Image.blend(img, ink, amount))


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

    top, ears = -16 - p.band - p.phones, -2 - p.phones
    band = [(-17.5, ears), (-16.8, top - 0.5), (17, top + 0.5), (18, ears)]
    part(img, stroke([R(x * p.spin, y) for x, y in band], 1.9), slide=slide)
    for x in (-14.5, 15.0):
        part(img, oval(R(x * p.spin, ears + 0.5), 3, 4), slide=slide)
    part(
        img,
        poly([R(-12, -10.5), R(13, -10.5), R(13.6, 7), R(11.5, 10), R(-11.5, 9.5), R(-13.2, 8)]),
        shade=poly([R(11.6, -12), R(20, -12), R(20, 14), R(2, 14), R(4, 8.6), R(10, 7)]),
        slide=slide,
    )

    if p.dark:
        darken(img, p.dark)
    for x in (-7, 6):
        ex, ey = centre[0] + x + p.look[0], centre[1] - 3 + p.look[1]
        ex += row(ey)
        ey += column(ex)
        for i, j in EYES[p.eyes]:
            img.putpixel((ex + i, ey + j), WHITE if p.dark > 0.5 else INK)


GLYPHS = {
    "note": ["..##", "..#.", "..#.", "###.", "###."],
    "z": ["####", "..#.", ".#..", "####"],
    "!": ["##", "##", "##", "..", "##"],
    "bird_up": ["##...##", ".##.##.", "...#..."],
    "bird_down": ["...#...", ".#####.", "#.....#"],
}


def draw_glyph(img, kind, x, y):
    rows = enumerate(GLYPHS[kind])
    on = {(CX + x + i, y + j) for j, r in rows for i, c in enumerate(r) if c == "#"}
    around = {(a + u, b + v) for a, b in on for u, v in ((1, 0), (-1, 0), (0, 1), (0, -1))}
    for p in around - on:
        img.putpixel(p, WHITE)
    for p in on:
        img.putpixel(p, INK if kind in ("z", "!") else NOTE)


def draw(p):
    """Draws one frame, from the back part to the front part."""
    img = Image.new("RGBA", (SIZE, SIZE))
    for thing in p.behind:
        thing(img)
    hip = (CX, GROUND - 15 - p.lift + p.squash)
    top = (CX + p.lean, hip[1] - 20)
    neck = (top[0], top[1] - 6)
    head = (top[0] + p.head[0], top[1] - 18 + p.head[1])

    def leg(hip_x, foot):
        f = (CX + foot[0], GROUND - 1.5 - p.lift - foot[1])
        h = (hip[0] + hip_x, hip[1])
        bend = max(0, 13.5 - math.dist(f, h)) * 0.6
        part(img, stroke([h, ((f[0] + h[0]) / 2 + bend, (f[1] + h[1]) / 2), f], 2.4))

    def arm(side, ang, bend, hand, shoulder=4.2):
        sh = (top[0] + side * shoulder, top[1] + 2.2)
        if hand:
            h = (CX + hand[0], GROUND + hand[1])
            sag = max(0, 15 - math.dist(sh, h)) * 0.5
            e = ((sh[0] + h[0]) / 2, (sh[1] + h[1]) / 2 + sag)
            part(img, stroke([sh, e, h], 2.2))
            return
        a = math.radians(ang)
        e = (sh[0] + side * math.sin(a) * 6.5, sh[1] + math.cos(a) * 6.5)
        a = math.radians(ang + bend)
        h = (e[0] + side * math.sin(a) * 7, e[1] + math.cos(a) * 7)
        part(img, stroke([sh, e, h], 2.2))

    legs = [(-1.8, p.foot_l), (2.2, p.foot_r)]
    for hip_x, foot in reversed(legs) if p.side else legs:
        leg(hip_x, foot)
    if not p.side:
        arm(-1, p.arm_l, p.bend_l, p.hand_l)
    arm(1, p.arm_r, p.bend_r, p.hand_r)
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
        arm(-1, p.arm_l, p.bend_l, p.hand_l, shoulder=3)
    draw_head(img, head, neck, p)
    for glyph in p.extra:
        draw_glyph(img, *glyph)
    for thing in p.front:
        thing(img)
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


# --- To the edge of the screen, and off the floor ---


# One step cycle of a run, like STEP. He touches the ground for three frames and
# flies in the fourth: speed = RUN_STRIDE * fps.
RUN_STRIDE = 6
RUN_STEP = [(8, 0), (2, 0), (-4, 0), (-9, 3), (-8, 8), (-2, 9), (5, 7), (10, 3)]
assert all(a - b == RUN_STRIDE for (a, _), (b, _) in zip(RUN_STEP[:2], RUN_STEP[1:3]))


def run(i):
    swing = math.cos(2 * math.pi * i / FRAMES)
    return Pose(
        side=True,
        lift=(0, 0, 1, 2)[i % 4],
        lean=5,
        head=(3, 1),
        tilt=5,
        look=(2, 0),
        band=(0, 1, 1, 0)[i % 4],
        arm_l=5 + 55 * swing,
        bend_l=-70,
        arm_r=5 + 55 * swing,
        bend_r=70,
        # A foot on the ground stays there while the body lifts.
        foot_l=(RUN_STEP[i][0], RUN_STEP[i][1] - (0, 0, 1, 0)[i % 4] * (i < 3)),
        foot_r=(RUN_STEP[(i + 4) % 8][0], RUN_STEP[(i + 4) % 8][1] - (0, 0, 1, 0)[i % 4] * (i > 3)),
        bag=-22 + 8 * swing,
    )


DAZED = Pose(
    side=True,
    squash=13,
    lean=-1,
    head=(0, 2),
    eyes="dizzy",
    arm_l=22,
    arm_r=22,
    foot_l=(12, 0),
    foot_r=(15, 0),
)


def bonk(i):
    flat = Pose(side=True, lean=5, head=(5, 0), eyes="shut", arm_l=-60, arm_r=70, foot_l=(-5, 0), foot_r=(6, 0))
    back = replace(flat, lift=3, lean=-2, head=(-3, 0), eyes="wide", arm_l=-90, arm_r=100, foot_l=(5, 0))
    sit = replace(DAZED, eyes="shut", foot_l=(12, 4), foot_r=(15, 5), arm_l=40, arm_r=60)
    return (
        replace(flat, bag=-25, band=2),
        replace(flat, bag=-30, band=4, head=(5, 1), tilt=-3),
        replace(back, tilt=-10, foot_r=(9, 2), band=4, bag=10),
        replace(back, lift=0, squash=4, lean=-5, tilt=-14, foot_l=(9, 3), foot_r=(13, 6), band=3, bag=20),
        replace(sit, lean=-3, head=(-2, 2), tilt=-8, bag=10),
        replace(sit, squash=12, head=(-1, 0), tilt=-4, foot_l=(12, 0), foot_r=(15, 1), band=3),
        replace(DAZED, tilt=3, band=1),
        replace(DAZED, tilt=5),
    )[i]


def dizzy(i):
    a = wave(i)
    birds = []
    for k in range(3):
        # A third of a turn per loop, which puts each bird where the next one was.
        turned = 2 * math.pi * (i / FRAMES + k) / 3
        kind = ("bird_up", "bird_down")[(i // 2) % 2]
        x, y = round(27 * math.cos(turned)) - 5, round(31 + 7 * math.sin(turned))
        birds.append((math.sin(turned) > 0, lambda img, bird=(kind, x, y): draw_glyph(img, *bird)))
    return replace(
        DAZED,
        head=(round(a), 2),
        tilt=6 * a,
        behind=tuple(draw_bird for near, draw_bird in birds if not near),
        front=tuple(draw_bird for near, draw_bird in birds if near),
    )


def approach(i):
    return walk(i)


# A hand or foot holds on for four frames and moves down by CLIMB_STEP in each,
# while he goes up by the same amount: rise = CLIMB_STEP * fps.
CLIMB_STEP = 3
WALL = 16  # from the middle of the canvas


def climb(i):
    def grip(k, high):
        k %= FRAMES
        if k <= 4:
            return (WALL, high + CLIMB_STEP * k)
        return (WALL - 3, high + CLIMB_STEP * (8 - k))

    near, far = grip(i, 0), grip(i + 4, 0)
    return Pose(
        side=True,
        lift=4,
        lean=-2,
        head=(-8, 1),
        tilt=-4,
        look=(2, -1),
        hand_l=(near[0], near[1] - 52),
        hand_r=(far[0], far[1] - 52),
        foot_l=(far[0] - 1, 13 - far[1]),
        foot_r=(near[0] - 1, 13 - near[1]),
        bag=8 + 3 * wave(i),
    )


def gum_ball(x, y, r, stretch=0):
    """A bubble, or a lump when it is small, from the middle of the canvas."""
    c, rx, ry = (CX + x, y), r + stretch, r - stretch

    def thing(img):
        def shade(d):
            oval(c, rx + 1, ry + 1)(d)
            lit = s((c[0] - rx * 1.25, c[1] - ry * 1.25)), s((c[0] + rx * 0.7, c[1] + ry * 0.7))
            d.ellipse([*lit[0], *lit[1]], fill=0)

        part(img, oval(c, rx, ry), shade=shade if r > 4 else None, fill=GUM, shade_fill=GUM_SHADE)
        if r > 4:
            gx, gy = round(c[0] - r * 0.5), round(c[1] - r * 0.5)
            for dx, dy in ((0, 0), (1, -1), (0, -1), (0, 1)):
                img.putpixel((gx + dx, gy + dy), WHITE)

    return thing


def chew(i):
    shut = i % 2
    return Pose(
        side=True,
        head=(0, shut),
        look=(2, 0),
        arm_l=18,
        arm_r=18,
        front=(gum_ball(7, 49 + shut, 1.6 + 0.2 * shut),),
    )


def blow(i):
    r = (2, 3, 5, 4, 7, 9, 11, 13)[i]
    return Pose(
        side=True,
        tilt=-0.9 * i,
        look=(2, 0),
        eyes="shut" if i == 3 else "open",
        arm_l=18 + 2 * i,
        arm_r=18 + 2 * i,
        front=(gum_ball(6 + r * 0.85, 48 - r * 0.75, r),),
    )


def bubble(i):
    a = wave(i)
    return Pose(
        side=True,
        lift=4,
        tilt=-8,
        look=(2, -1),
        eyes="wide",
        arm_l=45 + 14 * a,
        arm_r=45 - 14 * a,
        foot_l=(-4 + 4 * a, -2),
        foot_r=(2 + 4 * a, -2),
        bag=14 * wave(i, ph=-0.15),
        front=(gum_ball(17, 34, 13, 0.5 * wave(i, ph=0.1)),),
    )


def splat(i):
    def burst(img):
        d = ImageDraw.Draw(img)
        for k in range(10):
            x, y = math.cos(k * math.pi / 5), math.sin(k * math.pi / 5)
            d.line([CX + 17 + 9 * x, 36 + 9 * y, CX + 17 + 14 * x, 36 + 14 * y], fill=GUM_SHADE)

    def on_his_face(img):
        edge = [(44, 43), (47, 40), (52, 42), (56, 39), (59, 43), (62, 42), (61, 47), (63, 50)]
        edge += [(59, 51), (58, 54), (55, 51), (51, 52), (49, 50), (45, 50), (46, 46)]
        d = ImageDraw.Draw(img)
        d.polygon(edge, fill=GUM)
        d.point((50, 44), fill=WHITE)
        if i > 3:
            d.line([57, 53, 57, 50 + i], fill=GUM_SHADE)

    return Pose(
        side=True,
        lift=4,
        tilt=-3,
        eyes="shut" if i == 5 else "wide",
        look=(1, 0),
        arm_l=60,
        arm_r=60,
        foot_l=(-4, -2),
        foot_r=(3, -2),
        front=(on_his_face if i else burst,),
    )


def copter(i):
    a = wave(i)
    return Pose(
        lift=4,
        band=5,
        phones=12,
        spin=(1, 0.75, 0.25, 0.6)[i % 4],
        head=(0, round(0.5 + 0.5 * a)),
        arm_l=35 + 6 * a,
        arm_r=35 + 6 * a,
        foot_l=(-3 + 2 * a, -1),
        foot_r=(3 + 2 * a, -1),
        eyes="happy",
        bag=8 * a,
    )


def hover(i):
    return copter(i)


def stall(i):
    down = (0, 0, 2, 5, 9, 12, 12, 12)[i]
    return Pose(
        lift=4,
        band=5 - round(down * 5 / 12),
        phones=12 - down,
        spin=(0.25, 0.6, 1, 1, 1, 1, 1, 1)[i],
        look=(0, -1 if i < 5 else 1),
        eyes="happy" if i < 2 else "wide",
        arm_l=40,
        arm_r=40,
        foot_l=(-3, -1),
        foot_r=(4, -1),
    )


# --- With another pet ---


def high_five(i):
    up = (0, 0.5, 1, 1, 1, 1, 0.6, 0)[i]
    clap = i in (3, 4, 5)
    return Pose(
        lean=round(4 * up),
        head=(round(-9 * up), 0),
        tilt=-6 * up,
        look=(2, 0),
        arm_r=24 + (86 if clap else 120) * up,
        bend_r=8 if clap else 25 * up,
        squash=(0, 1, 1, 0, 0, 0, 0, 0)[i],
        band=(0, 0, 0, 2, 1, 0, 0, 0)[i],
        eyes="happy" if 2 < i < 7 else "open",
    )


# --- On his own ---


def potato(x, y, bites):
    """A potato at his hand, with up to three bites out of it."""
    c = (CX + x, GROUND + y)

    def thing(img):
        def body(d):
            oval(c, 5, 3.8)(d)
            for k in range(bites):
                d.ellipse([*s((c[0] - 8 + 3 * k, c[1] - 6)), *s((c[0] - 2 + 3 * k, c[1] + 2))], fill=0)

        def under(d):
            d.rectangle([*s((0, c[1] + 1)), *s((SIZE, SIZE))], fill=255)

        part(img, body, shade=under, fill=POTATO, shade_fill=POTATO_SHADE)

    return thing


def snack(i):
    """Out of the bag, three bites, and a happy face."""
    in_bag, at_mouth, low = (-5, -17), (11, -43), (12, -30)
    hand = [in_bag, in_bag, in_bag, (6, -26), low, low][i] if i < 6 else None
    look, eyes, bites, chewing = (0, 0), "open", 0, False
    if i < 3:
        look = (-2, 2)
    elif i < 6:
        look = (1, 1)
    elif i < 18:
        bite, step = divmod(i - 6, 4)
        hand = at_mouth if step < 2 else low
        bites = bite + (step > 0)
        eyes, chewing = ("open" if step < 2 else "happy"), step % 2 == 1
    else:
        eyes, chewing = "happy", i % 2 == 1
    food = (potato(hand[0] + 3, hand[1] - 2, bites),) if 3 <= i and bites < 3 and hand else ()
    return Pose(
        head=(0, 1 if chewing else 0),
        look=look,
        eyes=eyes,
        hand_r=hand if i < 18 else None,
        squash=1 if i < 3 else 0,
        front=food,
        bag=(4 * (i % 2)) if i < 3 else 0,
    )


def sneeze(i):
    """Twice he almost does. Then his headphones take off."""
    if i < 10:
        back = (0, 2, 5, 5, 2, 1, 4, 7, 8, 8)[i]
        return Pose(
            side=True,
            tilt=-1.6 * back,
            head=(-back // 2, 0),
            band=back // 4,
            eyes="shut" if back > 3 else "open",
            look=(2, 0),
            arm_l=22 + 3 * back,
            arm_r=24 + 3 * back,
        )
    if i < 18:
        k = i - 10
        up = (4, 11, 15, 16, 14, 9, 3, 0)[k]

        def spray(img):
            d = ImageDraw.Draw(img)
            for n, (x, y) in enumerate(((8, 0), (10, 4), (7, 7), (12, 1))):
                x0, y0 = CX + 20 + x * (k + 1) // 2, 58 + y + k
                if x0 < SIZE - 2:
                    d.line([x0, y0, x0 + 1, y0], fill=SHADE if n % 2 else INK)

        ahead = max(0, 6 - k)
        return Pose(
            side=True,
            lean=ahead,
            squash=min(4, ahead),
            head=(ahead, ahead // 2),
            tilt=2.5 * ahead,
            phones=up,
            eyes="shut" if k < 4 else "wide",
            look=(1, 0 if k < 4 else -1),
            arm_l=-30 if k < 3 else 30,
            arm_r=40,
            front=(spray,) if k < 4 else (),
        )
    return Pose(side=True, band=(3, 1, 0, 0)[i - 18], squash=(2, 1, 0, 0)[i - 18], look=(1, 0), eyes=("shut", "open")[i > 18])


def trip(i):
    """He stumbles, catches himself, and checks who saw it."""
    fall = (0, 3, 6, 8, 8, 6, 3, 1)
    if i < 8:
        k = fall[i]
        return Pose(
            side=True,
            lean=k,
            head=(k, k // 2),
            tilt=2 * k,
            squash=k // 2,
            eyes="wide",
            look=(2, 1),
            arm_l=-20 * (i % 2) - 9 * k,
            arm_r=30 * ((i + 1) % 2) + 12 * k,
            foot_l=((-3, -6, -9, -8, 2, 8, 6, 2)[i], (0, 2, 5, 6, 4, 0, 0, 0)[i]),
            foot_r=((4, 5, 5, 6, 6, 5, 5, 4)[i], 0),
            band=min(3, k // 2),
            bag=-4 * k,
        )
    if i < 20:
        side = (-3, 3)[((i - 8) // 3) % 2]
        return Pose(look=(side, 0), head=(side // 3, 0), squash=1, eyes="open")
    # He whistles as if nothing happened.
    k = i - 20
    return Pose(eyes="shut", tilt=-3, look=(0, -1), band=k % 2, extra=(("note", 22, 40 - 2 * k),))


def guitar(i):
    a, strum = wave(i), wave(i, 2)
    return Pose(
        lean=-2,
        squash=round(1 + abs(a)),
        head=(round(2 * strum), round(1.5 * abs(strum))),
        tilt=-6 + 8 * strum,
        band=round(1 + strum),
        eyes="happy",
        hand_l=(-17, -33 + round(2 * a)),
        hand_r=(7, -19 + round(4 * strum)),
        foot_l=(-7, 0),
        foot_r=(8, 3 * (i % 4 < 2)),
        bag=10 * a,
        extra=(("note", 24 if i < 4 else -27, 34 - 3 * (i % 4)),),
    )


def limbo(i):
    """Only his eyes stay light, as in the game that inspired him."""
    dark = (0.3, 0.6, 1, 1)[i] if i < 4 else (1, 0.6, 0.3, 0)[i - 20] if i >= 20 else 1
    return Pose(
        dark=dark,
        look=(0, 0) if i < 9 else (-2, 0) if i < 12 else (2, 0) if i < 15 else (0, 0),
        eyes="shut" if i == 17 else "open",
        arm_l=20,
        arm_r=20,
    )


ANIMATIONS = {
    idle: FRAMES,
    walk: FRAMES,
    vibe: FRAMES,
    hello: FRAMES,
    hop: FRAMES,
    nap: FRAMES,
    drag: FRAMES,
    run: FRAMES,
    bonk: FRAMES,
    dizzy: FRAMES,
    approach: FRAMES,
    climb: FRAMES,
    chew: FRAMES,
    blow: FRAMES,
    bubble: FRAMES,
    splat: FRAMES,
    copter: FRAMES,
    hover: FRAMES,
    stall: FRAMES,
    high_five: FRAMES,
    snack: 24,
    sneeze: 22,
    trip: 26,
    guitar: FRAMES,
    limbo: 24,
}


def main():
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    assets = sys.argv[1]

    for animation, frames in ANIMATIONS.items():
        strip = Image.new("RGBA", (frames * SIZE, SIZE))
        for i in range(frames):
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
