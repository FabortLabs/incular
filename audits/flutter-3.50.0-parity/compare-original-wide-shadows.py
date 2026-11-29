#!/usr/bin/env python3
"""Compare complete Flutter and Vulkan wide-radius BoxShadow RGBA images."""
import collections
import sys
from pathlib import Path
from PIL import Image

directory = Path(sys.argv[1])
for name in ("normal", "outer", "solid", "inner"):
    reference = Image.open(directory / "test" / f"boxShadow.boxStyle.{name}.wide_radius.0.0.png").convert("RGBA")
    assert reference.size == (128, 128)
    raw = (directory / f"incular_{name}.rgba").read_bytes()
    assert len(raw) == 128 * 128 * 4
    Image.frombytes("RGBA", reference.size, raw).save(directory / f"incular_{name}.png")
    expected = reference.tobytes()
    differences = collections.Counter()
    extrema = (0, None)
    for offset in range(0, len(raw), 4):
        a, b = raw[offset:offset + 4], expected[offset:offset + 4]
        delta = max(abs(x - y) for x, y in zip(a, b))
        differences[delta] += 1
        if delta > extrema[0]:
            texel = offset // 4
            extrema = (delta, (texel % reference.width, texel // reference.width, list(b), list(a)))
    strict = differences[0]
    over_one = 128 * 128 - differences[0] - differences[1]
    print(f"{name}: {strict}/16384 exact, {over_one} off by >1 channel level; max delta {extrema}")
