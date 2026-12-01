#!/usr/bin/env python3
"""Compare complete RGBA captures of unmodified Flutter clip originals."""
import argparse
from pathlib import Path

from PIL import Image

SCENES = ("ClipRectOverlay", "ClipRect", "ClipRRect", "ClipOval", "ClipPath")

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("directory", type=Path)
parser.add_argument("--require-exact", nargs="*", choices=SCENES, default=())
args = parser.parse_args()

failed = []
for kind in SCENES:
    expected = Image.open(args.directory / "test" / f"clip.{kind}.png").convert("RGBA")
    data = (args.directory / f"incular.{kind}.rgba").read_bytes()
    total = expected.width * expected.height
    assert len(data) == total * 4, f"{kind} capture dimensions"
    actual = Image.frombytes("RGBA", expected.size, data)
    actual.save(args.directory / f"incular.{kind}.png")
    reference = expected.tobytes()
    exact = visible_delta = max_alpha = total_visible_error = 0
    extents = [expected.width, expected.height, -1, -1]
    for start in range(0, len(reference), 4):
        a = reference[start : start + 4]
        b = data[start : start + 4]
        if a == b:
            exact += 1
            continue
        alpha = abs(a[3] - b[3])
        max_alpha = max(max_alpha, alpha)
        error = max(alpha * 255, *(abs(a[c] * a[3] - b[c] * b[3]) for c in range(3)))
        # Express the strongest visible channel difference for each pixel
        # in whole byte levels before summing it over the scene.
        total_visible_error += error // 255
        if error > 255:
            visible_delta += 1
            y, x = divmod(start // 4, expected.width)
            extents[0] = min(extents[0], x)
            extents[1] = min(extents[1], y)
            extents[2] = max(extents[2], x)
            extents[3] = max(extents[3], y)
    print(
        f"{kind}: {exact}/{total} exact, {visible_delta} visible pixels differ by >1, "
        f"max alpha delta {max_alpha}, total visible error {total_visible_error}; "
        f"difference bounds {extents if visible_delta else None}"
    )
    if kind in args.require_exact and exact != total:
        failed.append(kind)

if failed:
    raise SystemExit(f"Not pixel-identical: {', '.join(failed)}")
