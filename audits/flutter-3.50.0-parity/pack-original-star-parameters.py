"""Pack coverage and outline evidence from pinned Flutter's original PNGs.

Run the unchanged star_border_test.dart in a fresh Flutter package with
--update-goldens and only its three parameter registrations. Pass the original
Dart file, the directory containing the resulting PNGs, and the output path.
This encodes raster evidence, without classifying a case as passing.
"""
from pathlib import Path
import argparse
import re
import struct
import zlib

import numpy as np
from PIL import Image


def mask_for(frame):
    rgba = np.asarray(frame.convert("RGBA"))
    red, green, blue, alpha = np.moveaxis(rgba, 2, 0)
    black = (red == 0) & (green == 0) & (blue == 0)
    kinds = np.zeros(alpha.shape, dtype=np.uint8)
    kinds[black & (alpha == 0)] = 1
    kinds[black & (alpha == 255)] = 2
    kinds[(red == 255) & (green == 0) & (blue == 0) & (alpha == 255)] = 3
    coverage = red.astype(np.uint16) * alpha
    result = (coverage >= 40 * 255).astype(np.uint8) * 8
    result |= (coverage >= 96 * 255).astype(np.uint8) * 16

    height, width = kinds.shape
    padded = np.pad(kinds, 2, mode="edge")
    uniform_one = kinds != 0
    uniform_two = kinds == 1
    for y in range(5):
        for x in range(5):
            if (x, y) == (2, 2):
                continue
            agrees = padded[y : y + height, x : x + width] == kinds
            if 1 <= x <= 3 and 1 <= y <= 3:
                uniform_one &= agrees
            uniform_two &= agrees
    near_fringe = uniform_one & (kinds == 1) & ~uniform_two
    result[uniform_one] |= kinds[uniform_one]
    result[near_fringe] = 4
    return result.tobytes()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("original", type=Path)
    parser.add_argument("goldens", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()

    source = args.original.read_text(encoding="utf-8")
    start = source.index("testWidgets('StarBorder basic geometry'")
    end = source.index("\n  testWidgets(", source.index("  });", source.index(
        "testWidgets('StarBorder.polygon parameters'", start,
    )))
    names = re.findall(r"testBorder\(\s*tester,\s*'([^']+)'", source[start:end])
    if len(names) != 40 or len(set(names)) != len(names):
        raise SystemExit(f"Expected 40 distinct original star/polygon frames: {names}")
    frames = {}
    for file in args.goldens.rglob("painting.star_border.*.png"):
        name = file.stem.removeprefix("painting.star_border.")
        if name in frames:
            raise SystemExit(f"Duplicate original frame: {name}")
        frames[name] = file
    if frames.keys() != set(names):
        raise SystemExit(f"Unexpected original frames: {frames.keys() ^ set(names)}")

    output = bytearray()
    for name in names:
        with Image.open(frames[name]) as frame:
            width, height = frame.size
            if (width, height) != (2400, 1800):
                raise SystemExit(f"{name}: expected full 3x viewport, got {frame.size}")
            mask = zlib.compress(mask_for(frame), level=9)
            output.extend(struct.pack("<III", width, height, len(mask)))
            output.extend(mask)
    args.output.write_bytes(output)
    print(f"Encoded {len(names)} original {width}x{height} frames ({len(output)} bytes).")


if __name__ == "__main__":
    main()
