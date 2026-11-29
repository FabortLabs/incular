#!/usr/bin/env python3
"""Measure complete local Flutter/wgpu filter captures, including alpha."""
import argparse
from pathlib import Path

from PIL import Image

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("directory", type=Path)
parser.add_argument("--require-exact", nargs="*", default=())
args = parser.parse_args()

failed = []
for name in ("blur", "blur_offset", "dilate", "erode"):
    expected = Image.open(args.directory / "test" / f"image_filter_{name}.png").convert("RGBA")
    data = (args.directory / f"incular_{name}.rgba").read_bytes()
    assert len(data) == expected.width * expected.height * 4, f"{name} capture size"
    actual = Image.frombytes("RGBA", expected.size, data)
    actual.save(args.directory / f"incular_{name}.png")
    exact = alpha = visible = 0
    max_alpha = 0
    ref = expected.tobytes()
    for i in range(0, len(ref), 4):
        a, b = ref[i : i + 4], data[i : i + 4]
        exact += a == b
        da = abs(a[3] - b[3])
        alpha += da > 1
        max_alpha = max(max_alpha, da)
        visible += max(da * 255, *(abs(a[c] * a[3] - b[c] * b[3]) for c in range(3))) > 255
    total = expected.width * expected.height
    print(
        f"{name}: {exact}/{total} exact, {visible} visible samples differ by >1, "
        f"{alpha} alpha samples differ by >1 (max alpha difference {max_alpha}); "
        f"bounds {expected.getbbox()} (Flutter), {actual.getbbox()} (Incular)"
    )
    if name in args.require_exact and exact != total:
        failed.append(name)

if failed:
    raise SystemExit(f"Not pixel-identical: {', '.join(failed)}")
