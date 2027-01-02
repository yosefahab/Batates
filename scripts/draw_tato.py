#!/usr/bin/env python3
# Tato by YosefAhab, Copyright (c) 2027 YosefAhab
# SPDX-License-Identifier: CC-BY-NC-ND-4.0
"""Draws Tato, the default pet, and the app icon made from his face.

Tato is a puppet of separate parts. A Pose says how the parts stand, Joints say
where they are, and each animation is a function from a frame number to one of them. To add an animation, add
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
RED = (222, 62, 56, 255)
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


@dataclass(frozen=True)
class Joints:
    """Where each part is on the canvas, for when he does not stand upright."""

    hip: tuple
    shoulder: tuple
    head: tuple
    turned: float  # head angle, degrees
    legs: tuple  # (knee, foot) of the far and the near leg
    arms: tuple  # (elbow, hand) of the far and the near arm
    bag: tuple
    bag_turned: float = 0
    eyes: str = "open"  # or "wide" or "shut"
    look: int = 2
    band: int = 0
    rock: tuple = None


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


def together(*shapes):
    """Several shapes with one outline around them."""

    def fn(d):
        for shape in shapes:
            shape(d)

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
    H = lambda x, y: R(0.5 + x * p.spin, y)
    band = stroke([H(-17, ears), H(-17, top), H(17, top), H(17, ears)], 1.9)
    cups = [oval(H(x, ears + 0.5), 3.5, 4) for x in (-15, 15)]
    part(img, together(band, *cups), slide=slide)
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


def draw_upright(img, p):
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


def draw_turned_head(img, p):
    """Draws the head and headphones at any angle."""
    P = lambda x, y: turn((p.head[0] + x, p.head[1] + y), p.head, p.turned)
    top = -16 - p.band
    band = stroke([P(-16.5, -2), P(-16.5, top), P(17.5, top), P(17.5, -2)], 1.9)
    around = [k * math.pi / 8 for k in range(16)]
    cup = lambda x: poly([P(x + 3.5 * math.cos(a), -1.5 + 4 * math.sin(a)) for a in around])
    part(img, together(band, cup(-14.5), cup(15.5)))
    part(
        img,
        poly([P(-12, -10.5), P(13, -10.5), P(13.6, 7), P(11.5, 10), P(-11.5, 9.5), P(-13.2, 8)]),
        shade=poly([P(11.6, -12), P(20, -12), P(20, 14), P(2, 14), P(4, 8.6), P(10, 7)]),
    )
    d = ImageDraw.Draw(img)
    for x in (-6.5 + p.look, 6.5 + p.look):
        if p.eyes == "shut":
            d.line([round(v) for end in (P(x - 2, -2), P(x + 2, -2)) for v in end], fill=INK)
        else:
            ex, ey = (round(v - 0.5) for v in P(x, -2.5))
            d.rectangle([ex, ey - (p.eyes == "wide"), ex + 1, ey + 1], fill=INK)


def draw_joints(img, p):
    if p.rock:
        x, y = p.rock
        part(img, poly([(x - 3, y + 2), (x - 1.5, y - 2), (x + 2, y - 1.5), (x + 3, y + 2)]), fill=SHADE)
    length = math.dist(p.hip, p.shoulder)
    # From his back to his front, across the body.
    ax, ay = (p.hip[1] - p.shoulder[1]) / length, (p.shoulder[0] - p.hip[0]) / length
    across = lambda c, d: (c[0] + ax * d, c[1] + ay * d)
    for knee, foot in p.legs:
        part(img, stroke([p.hip, knee, foot], 2.4))
    far, near = p.arms
    part(img, stroke([p.shoulder, *far], 2.2))
    chin = turn((p.head[0], p.head[1] + 10), p.head, p.turned)
    part(img, stroke([p.shoulder, chin], 2.2))
    body = [(p.hip, -4.8), (p.shoulder, -4), (p.shoulder, 4), (p.hip, 4.8)]
    front = [(p.hip, 2), (p.shoulder, 2), (p.shoulder, 9), (p.hip, 9)]
    part(img, poly([across(*c) for c in body]), shade=poly([across(*c) for c in front]))
    part(img, stroke([across(p.shoulder, 3), across(p.hip, -3.5)], 1.9))
    B = lambda x, y: turn((p.bag[0] + x, p.bag[1] + y), p.bag, p.bag_turned)
    part(
        img,
        poly([B(-4.6, -4.6), B(4.6, -4.6), B(4.6, 4.8), B(-4.6, 4.8)]),
        shade=poly([B(-9, 2.5), B(9, 2.5), B(9, 9), B(-9, 9)]),
    )
    part(img, stroke([p.shoulder, *near], 2.2))
    draw_turned_head(img, p)


def draw(p):
    """Draws one frame, from the back part to the front part."""
    img = Image.new("RGBA", (SIZE, SIZE))
    if isinstance(p, Joints):
        draw_joints(img, p)
        return img
    if callable(p):
        p(img)
        return img
    for thing in p.behind:
        thing(img)
    draw_upright(img, p)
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
    """He hits the edge, falls on his butt, and sees birds."""
    if i >= FRAMES:
        return dizzy(i % FRAMES)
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


def crash(i):
    """He lands on his butt, gets up and rubs it."""
    if i < 4:
        return replace(bonk(i + 4), eyes="shut")
    if i < 8:
        return replace(DAZED, eyes="shut", head=(0, 2 + i % 2), tilt=3)
    if i == 8:
        return Pose(side=True, squash=8, lean=6, head=(3, 2), tilt=8, eyes="shut", foot_l=(-2, 0), foot_r=(7, 0), hand_l=(-3, -8), hand_r=(14, -8), bag=-50)
    if i == 9:
        return Pose(squash=4, eyes="shut", arm_l=30, arm_r=30)
    if i >= 34:
        return Pose(squash=35 - i)
    k = i - 10
    up = (0, -2, 0, 2)[k % 4]

    def arms(img):
        for side in (-1, 1):
            shoulder, elbow = (CX + 4 * side, GROUND - 32), (CX + 14 * side, GROUND - 24 + up)
            part(img, stroke([shoulder, elbow, (CX + 2 * side, GROUND - 15 + up)], 2.2))

    return Pose(
        eyes="shut" if k < 16 else "open",
        look=(0, 0) if k < 16 else (-3, 0) if k < 20 else (3, 0),
        hand_l=(-2, -26),  # behind his body, in place of the arms that rub
        hand_r=(2, -26),
        behind=(arms,),
    )


def slam(i):
    """He lands on his butt, sees birds, and rubs his head."""
    if i < 4:
        return bonk(i + 4)
    if i < 20:
        return dizzy((i - 4) % FRAMES)
    if i >= 36:
        return replace(DAZED, eyes="open", head=(0, 1))
    k = i - 20
    dx = (0, 2, 3, 2, 0, -2, -3, -2)[k % 8]
    hurts = k < 11

    def arm(img):
        hand = (CX + 8 + dx, GROUND - 47 + abs(dx) // 3)
        part(img, stroke([(CX + 1, GROUND - 20), (CX + 20, GROUND - 33), hand], 2.2))

    return replace(
        DAZED,
        eyes="shut" if hurts else "open",
        look=(0, 0) if hurts else (1, 1),
        head=(-2, 3),
        tilt=5 + dx * 0.6,
        hand_r=(6, -15),  # behind the arm that rubs
        front=(arm,),
    )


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
        lean=-8,  # away from the wall, so there is room for his head
        head=(0, 1),
        tilt=-6,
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


CHEWS = 14


def blow(i):
    """He chews, then blows a bubble."""
    if i < CHEWS:
        shut = i % 2
        return Pose(
            side=True,
            head=(0, shut),
            look=(2, 0),
            arm_l=18,
            arm_r=18,
            front=(gum_ball(7, 49 + shut, 1.6 + 0.2 * shut),),
        )
    k = i - CHEWS
    r = (2, 3, 5, 4, 7, 9, 11, 13)[k]
    return Pose(
        side=True,
        tilt=-0.9 * k,
        look=(2, 0),
        eyes="shut" if k == 3 else "open",
        arm_l=18 + 2 * k,
        arm_r=18 + 2 * k,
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

    return Pose(
        side=True,
        lift=4,
        tilt=-3,
        eyes="wide",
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


# --- In the user's hand, and out of it ---


def tumble(i):
    """He flies through the air in a ball and turns once per loop."""
    centre, turned = (CX, 61), 360 * i / FRAMES
    P = lambda x, y: turn((centre[0] + x, centre[1] + y), centre, turned)
    return Joints(
        hip=P(-7, 15),
        shoulder=P(-5, 1),
        head=P(1, -11),
        turned=turned,
        legs=((P(10, 9), P(6, 23)), (P(8, 10), P(3, 24))),
        arms=((P(6, 8), P(11, 15)), (P(2, 10), P(9, 17))),
        bag=P(-16, 10 + 2 * (i % 2)),
        bag_turned=turned + 30,
        eyes="wide",
        look=0,
    )


def shaken(i):
    """He hangs there and sees everything turn."""
    a, b = wave(i), wave(i, ph=0.25)
    return Pose(
        lift=6,
        arm_l=14 + 8 * a,
        arm_r=14 - 8 * a,
        head=(round(2 * a), round(1 + b)),
        tilt=9 * a,
        eyes="dizzy",
        foot_l=(-3 + 2 * b, -3),
        foot_r=(3.5 + 2 * b, -3),
        bag=14 * b,
    )


def stagger(i):
    """He cannot walk straight, shakes his head, and is fine again."""
    if i < 24:
        a, b, left = wave(i), wave(i, ph=0.25), 1 - i / 32
        return Pose(
            lean=round(6 * a * left),
            squash=round(1 + abs(a)),
            head=(round(3 * b * left), 1),
            tilt=10 * a * left,
            eyes="dizzy",
            arm_l=50 + 30 * a * left,
            arm_r=50 - 30 * a * left,
            foot_l=(-5 + 4 * a * left, 3 * max(0, b)),
            foot_r=(6 + 4 * a * left, 3 * max(0, -b)),
            bag=18 * b * left,
        )
    if i < 30:
        side = (-1, 1)[i % 2]
        return Pose(tilt=7 * side, head=(2 * side, 0), eyes="shut", band=1, bag=6 * side)
    return Pose(squash=31 - i)


def pancake(height):
    """He is as flat as this many pixels."""

    def thing(img):
        top, wide = GROUND - 1 - height, 30 - height // 2
        for side in (-1, 1):
            part(img, stroke([(CX + side * 12, GROUND - 2.5), (CX + side * (wide + 9), GROUND - 2.5)], 2.2))
        part(img, stroke([(CX - wide, top + 3), (CX - wide + 3, top - 2), (CX + wide - 3, top - 2), (CX + wide, top + 3)], 1.9))
        slab = [(-wide + 2, top), (wide - 2, top), (wide, GROUND - 2), (-wide, GROUND - 2)]
        part(
            img,
            poly([(CX + x, y) for x, y in slab]),
            shade=poly([(CX + wide - 5, 0), (SIZE, 0), (SIZE, SIZE), (CX + wide - 8, SIZE)]),
        )
        for side in (-1, 1):
            part(img, oval((CX + side * wide, GROUND - 1 - height / 2), 3, height / 2))
        for x in (-12, 9):
            for dx, dy in EYES["dizzy"]:
                img.putpixel((CX + x + dx, GROUND - 2 - height // 2 + dy), INK)

    return thing


def brows(down):
    def thing(img):
        d = ImageDraw.Draw(img)
        d.line([CX - 10, 35 + down, CX - 5, 38 + down], fill=INK)
        d.line([CX + 10, 35 + down, CX + 5, 38 + down], fill=INK)

    return thing


def squash(i):
    """Something lands on him, and he pops back up."""
    if i < 10:
        return pancake((7, 9, 8, 8, 8, 8, 8, 8, 9, 7)[i])
    return (
        Pose(squash=12, foot_l=(-7, 0), foot_r=(8, 0), eyes="shut", arm_l=70, arm_r=70),
        Pose(lift=7, band=5, arm_l=130, arm_r=130, eyes="wide"),
        Pose(lift=3, band=3, arm_l=90, arm_r=90, eyes="wide"),
        Pose(squash=3, eyes="wide"),
    )[i - 10]


def angry(i):
    """He stamps and shakes his fist."""
    if i >= 20:
        return Pose(squash=21 - i)
    stamp = i % 4 < 2
    return Pose(
        squash=int(not stamp),
        arm_l=40,
        bend_l=-75,
        arm_r=125,
        bend_r=40 if i % 2 else 5,
        foot_l=(-4, 4 if stamp else 0),
        bag=5 if stamp else -3,
        extra=(("!", 24, 14 + i % 2),),
        front=(brows(int(not stamp)),),
    )


def in_bag(i):
    """He looks for something in his bag."""
    return Pose(hand_r=(-4, -17), look=(-2, 2), squash=1, bag=4 * (i % 2))


def sign(i):
    """He holds up a stop sign. It has no text, because he is flipped when he faces left."""
    if i < 5 or 36 <= i < 39:
        return in_bag(i)
    if i >= 39:
        return Pose()
    up = (0, 5, 9)[min(i - 5, 2)] + (i > 10 and i % 8 < 2)

    def board(img):
        x, y = CX + 27, GROUND - 40 - up
        part(img, stroke([(x, y + 8), (x, y + 17)], 1.6), fill=POTATO)
        part(img, oval((x, y), 9, 9), fill=RED)
        ImageDraw.Draw(img).rectangle([x - 6, y - 2, x + 5, y + 1], fill=WHITE)

    def flat_brows(img):
        d = ImageDraw.Draw(img)
        for x in (CX - 9, CX + 4):
            d.line([x, 38, x + 5, 38], fill=INK)

    return Pose(arm_l=18, hand_r=(26, -26 - up), front=(board, flat_brows))


def potato(i):
    """He throws a potato at the screen. It sticks there and slides down."""

    def towards_you(x, y, size):
        under = lambda d: d.rectangle([*s((0, y + size * 0.25)), *s((SIZE, SIZE))], fill=255)
        return lambda img: part(
            img, oval((CX + x, y), size, size * 0.78), shade=under, fill=POTATO, shade_fill=POTATO_SHADE
        )

    def splat_at(x, y):
        corner = lambda k, size: (x + size * math.cos(k * math.pi / 12), y + 0.85 * size * math.sin(k * math.pi / 12))
        edge = [corner(k, (19, 13, 17, 12)[k % 4]) for k in range(24)]
        under = lambda d: d.rectangle([*s((0, y + 5)), *s((SIZE, 2 * SIZE))], fill=255)

        def thing(img):
            part(img, poly(edge), shade=under, fill=POTATO, shade_fill=POTATO_SHADE)
            d = ImageDraw.Draw(img)
            d.point([(x + dx, y + dy) for dx, dy in ((-6, -5), (5, -3), (-2, 3))], fill=POTATO_SHADE)

        return thing

    if i < 5:
        return in_bag(i)
    if i < 9:
        k = i - 5
        x, y = ((8, -30), (20, -46), (24, -52), (25, -53))[k]
        return Pose(hand_r=(x, y), tilt=3 * k, lean=-k, arm_l=40, front=(held_potato(x + 2, y - 2, 0),))
    if i < 12:
        ball = ((14, 44, 6), (10, 42, 11), (5, 40, 17))[i - 9]
        return Pose(lean=2, tilt=-4, hand_r=(12, -30), arm_l=50, eyes="wide", front=(towards_you(*ball),))
    if i < 36:
        apart = 3 if i % 4 < 2 else 8  # he dusts off his hands
        slid = (splat_at(CX + 4, 40 + 3 * max(0, i - 16)),)
        return Pose(hand_l=(-apart, -24), hand_r=(apart, -24), eyes="happy", front=slid)
    return Pose(eyes="happy" if i < 38 else "open")


# --- With another pet ---


def high_five(i):
    """His hand reaches further than his headphones, so the hands touch first."""
    return Pose(
        look=(2, 0),
        arm_r=(24, 60, 95, 0, 0, 0, 70, 24)[i],
        hand_r=(24, -39) if 2 < i < 6 else None,
        squash=(0, 1, 1, 0, 0, 0, 0, 0)[i],
        band=(0, 0, 0, 2, 1, 0, 0, 0)[i],
        eyes="happy" if 2 < i < 7 else "open",
    )


# --- On his own ---


def held_potato(x, y, bites):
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
    food = (held_potato(hand[0] + 3, hand[1] - 2, bites),) if 3 <= i and bites < 3 and hand else ()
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


FLAT = Joints(
    hip=(30, 89),
    shoulder=(48, 86),
    head=(66, 75),
    turned=97,
    legs=(((23, 89), (15, 90)), ((23, 91), (15, 93))),
    arms=(((62, 90), (88, 90)), ((58, 92), (84, 93))),
    bag=(34, 79),
    bag_turned=-8,
    eyes="shut",
)
LOOK_BACK = replace(
    FLAT,
    shoulder=(48, 79),
    head=(54, 59),
    turned=4,
    arms=(((57, 87), (65, 93)), ((52, 89), (59, 93.5))),
    bag=(33, 78),
    bag_turned=-14,
    eyes="open",
    look=-3,
)
# (number of frames, where his parts are)
TRIP = (
    # A foot catches on a rock, and he flies.
    (1, Joints((44, 80), (48, 61), (51, 42), 6, (((38, 86), (31, 90)), ((52, 86), (59, 92.5))), (((42, 66), (37, 71)), ((55, 66), (61, 63))), (37, 80), rock=(65, 92))),
    (1, Joints((45, 78), (55, 61), (63, 44), 22, (((38, 82), (29, 81)), ((52, 85), (56, 92.5))), (((61, 65), (68, 63)), ((62, 68), (69, 68))), (35, 73), 30, "wide", band=2, rock=(75, 88))),
    (1, Joints((42, 70), (57, 62), (69, 50), 45, (((34, 70), (25, 67)), ((38, 78), (33, 84))), (((65, 67), (72, 70)), ((63, 70), (70, 75))), (38, 59), 50, "wide", band=3, rock=(85, 80))),
    (1, Joints((39, 60), (56, 65), (69, 65), 72, (((32, 56), (25, 50)), ((31, 60), (23, 57))), (((63, 74), (70, 80)), ((60, 76), (66, 83))), (44, 51), 75, "wide", band=3, rock=(92, 84))),
    # He lands on his face, and his legs go over his head.
    (1, Joints((46, 50), (53, 65), (64, 74), 105, (((45, 42), (49, 35)), ((42, 43), (41, 35))), (((62, 82), (84, 92)), ((47, 76), (42, 86))), (40, 62), 110, "shut")),
    (2, Joints((54, 41), (54, 61), (64, 71), 118, (((61, 36), (69, 34)), ((59, 34), (66, 29))), (((62, 82), (84, 92)), ((47, 74), (43, 85))), (44, 57), 130, "shut")),
    (1, Joints((52, 46), (53, 63), (64, 73), 110, (((58, 40), (65, 36)), ((56, 38), (61, 31))), (((62, 82), (84, 92)), ((47, 75), (43, 86))), (42, 58), 125, "shut", band=2)),
    # His body comes down first, his legs a moment later.
    (1, Joints((35, 70), (49, 78), (65, 75), 100, (((30, 63), (33, 55)), ((28, 64), (28, 56))), (((62, 88), (87, 91)), ((56, 89), (80, 93))), (39, 64), 30, "shut")),
    (1, replace(FLAT, hip=(30, 88), legs=(((24, 82), (23, 74)), ((23, 83), (20, 75))), band=2)),
    (1, replace(FLAT, legs=(((23, 86), (17, 81)), ((22, 87), (15, 84))))),
    (8, FLAT),
    # He checks who saw it.
    (1, replace(LOOK_BACK, shoulder=(48, 82), head=(62, 70), turned=45, look=2)),
    (6, LOOK_BACK),
    (4, replace(LOOK_BACK, head=(55, 59), look=3)),
    (4, LOOK_BACK),
    # He gets up.
    (2, Joints((35, 75), (50, 77), (64, 70), 28, (((30, 84), (22, 92.5)), ((43, 83), (38, 92.5))), (((54, 85), (59, 93.5)), ((51, 86), (53, 93.5))), (37, 66), -5)),
    (1, Joints((40, 79), (51, 63), (58, 45), 14, (((32, 84), (23, 90)), ((50, 84), (47, 92.5))), (((45, 69), (40, 75)), ((57, 70), (63, 75))), (33, 74), 25, band=2)),
)
TRIP = tuple(joints for frames, joints in TRIP for _ in range(frames))


def trip(i):
    return TRIP[i]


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
    bonk: 5 * FRAMES,
    crash: 36,
    slam: 38,
    tumble: FRAMES,
    shaken: FRAMES,
    stagger: 32,
    squash: 14,
    angry: 22,
    sign: 40,
    potato: 40,
    climb: FRAMES,
    blow: CHEWS + FRAMES,
    bubble: FRAMES,
    splat: FRAMES // 2,  # he hangs in the air for it, so it is short
    copter: FRAMES,
    stall: FRAMES,
    high_five: FRAMES,
    snack: 24,
    sneeze: 22,
    trip: len(TRIP),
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
