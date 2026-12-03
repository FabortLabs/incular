#!/usr/bin/env python3
"""Compare locally replayed original Flutter PNGs with real wgpu captures."""
import sys
from pathlib import Path

from PIL import Image

root = Path(sys.argv[1])
suffixes = ["", "_offset"]
if (root / "test" / "image_filter_matrix_source.png").is_file():
    suffixes.append("_source")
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

    print(
        f"{suffix or 'scale'}: reference bounds {expected.getbbox()}, "
        f"native bounds {actual.getbbox()}, {exact}/{expected.width * expected.height} exact, "
        f"{visible_difference} visible samples differ by >1, {alpha_difference} alpha samples differ by >1"
    )
