#!/usr/bin/env python3
"""Build a batates pet from a folder of per-frame PNGs.

Writes sheet.png with one row per animation, and a starter pet.toml to edit by
hand. An existing pet.toml is kept, because it holds the author's own work.

Usage:
    make_sprite.py <input-dir> --out <pet-dir> [--frame-size 50] [--fps 12]
                   [--start idle] [--drag drag] [--walk walk]

Input filenames must be <animation>_<frame>.png, e.g. walk_03.png.
"""

import argparse
import os
import re
import sys

from PIL import Image

FRAME_PATTERN = re.compile(r"([a-z0-9_]+)_(\d+)\.png")


def load_frames(folder):
    """Returns {animation: [Image, ...]}, sorted by name and frame number."""
    found = {}
    for filename in sorted(os.listdir(folder)):
        match = FRAME_PATTERN.fullmatch(filename)
        if not match:
            print(f"warning: ignoring {filename}", file=sys.stderr)
            continue
        path = os.path.join(folder, filename)
        found.setdefault(match.group(1), []).append((int(match.group(2)), path))

    return {
        name: [Image.open(path) for _, path in sorted(frames)]
        for name, frames in sorted(found.items())
    }


def build_sheet(frames, frame_size, out_path):
    columns = max(len(images) for images in frames.values())
    sheet = Image.new("RGBA", (frame_size * columns, frame_size * len(frames)))
    for row, images in enumerate(frames.values()):
        for column, image in enumerate(images):
            sheet.paste(image.resize((frame_size, frame_size)), (column * frame_size, row * frame_size))
    sheet.save(out_path)


def build_manifest(frames, frame_size, fps, start, drag, walk):
    """A working pet: `start` leads to every other animation, and they lead back."""
    lines = [f"frame_size = [{frame_size}, {frame_size}]", f"fps = {fps}"]
    others = [name for name in frames if name not in (start, drag)]

    for row, (name, images) in enumerate(frames.items()):
        lines += ["", f"[animations.{name}]", f"row = {row}", f"frames = {len(images)}"]
        if name == drag:
            continue
        if name == start:
            following = others or [start]
        else:
            lines.append("speed = 100" if name == walk else "once = true")
            following = [start]
        lines.append(f"next = {{ {', '.join(f'{n} = 1' for n in following)} }}")

    lines += ["", "[on]", f'start = "{start}"', f'drag = "{drag}"']
    if walk in others:
        lines.append(f'summon = "{walk}"')
    return "\n".join(lines) + "\n"


def main():
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument("input", help="folder of <animation>_<frame>.png files")
    parser.add_argument("--out", required=True, help="pet folder to write")
    parser.add_argument("--frame-size", type=int, default=50)
    parser.add_argument("--fps", type=int, default=12)
    parser.add_argument("--start", default="idle", help="animation a new pet plays")
    parser.add_argument("--drag", default="drag", help="animation of a dragged pet")
    parser.add_argument("--walk", default="walk", help="animation that moves the pet")
    args = parser.parse_args()

    if not os.path.isdir(args.input):
        raise SystemExit(f"error: {args.input} is not a directory")

    frames = load_frames(args.input)
    for name in (args.start, args.drag):
        if name not in frames:
            raise SystemExit(f"error: {args.input} has no {name}_<frame>.png files")
    if args.start == args.drag:
        raise SystemExit("error: --start and --drag must be different animations")

    os.makedirs(args.out, exist_ok=True)
    build_sheet(frames, args.frame_size, os.path.join(args.out, "sheet.png"))
    print(f"wrote {args.out}/sheet.png")
    for row, (name, images) in enumerate(frames.items()):
        print(f"  row {row}: {name}, {len(images)} frames")

    manifest_path = os.path.join(args.out, "pet.toml")
    if os.path.exists(manifest_path):
        print(f"kept {manifest_path}; check that its rows and frames match the list above")
        return
    with open(manifest_path, "w") as handle:
        handle.write(
            build_manifest(frames, args.frame_size, args.fps, args.start, args.drag, args.walk)
        )
    print(f"wrote {manifest_path}")


if __name__ == "__main__":
    main()
