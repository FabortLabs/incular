#!/usr/bin/env python3
"""Compare locally replayed original Flutter PNGs with real wgpu captures."""
import sys
from pathlib import Path

from PIL import Image

root = Path(sys.argv[1])
suffixes = ["", "_offset"]
for probe in ["_source", "_bitmap", "_bitmap_scale", "_bitmap_offset"]:
    if (root / "test" / f"image_filter_matrix{probe}.png").is_file():
        suffixes.append(probe)
for suffix in suffixes:
    expected = Image.open(root / "test" / f"image_filter_matrix{suffix}.png").convert("RGBA")
    actual = Image.frombytes(
        "RGBA", expected.size, (root / f"incular_matrix{suffix}.rgba").read_bytes()
    )
    actual.save(root / f"incular_matrix{suffix}.png")
    exact = alpha_difference = visible_difference = 0
    expected_pixels, actual_pixels = expected.tobytes(), actual.tobytes()
    for i in range(0, len(expected_pixels), 4):
        a, b = expected_pixels[i : i + 4], actual_pixels[i : i + 4]
        exact += a == b
        coverage_delta = abs(a[3] - b[3])
        alpha_difference += coverage_delta > 1
        # Compare premultiplied colors so transparent RGB is ignored.
        maximum = max(
            coverage_delta * 255,
            *(abs(a[i] * a[3] - b[i] * b[3]) for i in range(3)),
        )
        visible_difference += maximum > 255

    if suffix == "_bitmap" and exact != expected.width * expected.height:
        raise SystemExit("The shared bitmap control does not use identical source pixels.")
    if suffix == "_bitmap_scale" and (visible_difference or expected.getbbox() != actual.getbbox()):
        raise SystemExit("Half-scale sampling changed bounds or differs by more than one 8-bit level.")

    print(
        f"{suffix or 'scale'}: reference bounds {expected.getbbox()}, "
        f"native bounds {actual.getbbox()}, {exact}/{expected.width * expected.height} exact, "
        f"{visible_difference} visible samples differ by >1, {alpha_difference} alpha samples differ by >1"
    )
