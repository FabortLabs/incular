#!/usr/bin/env python3
"""Compare locally replayed original Flutter PNGs with real wgpu captures."""
import sys
from math import cos, pi, sin
from pathlib import Path

from PIL import Image

root = Path(sys.argv[1])
angle = pi / 18
cosine, sine = cos(angle), sin(angle)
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
    edge_difference = 0
    expected_pixels, actual_pixels = expected.tobytes(), actual.tobytes()
    for i in range(0, len(expected_pixels), 4):
        a, b = expected_pixels[i : i + 4], actual_pixels[i : i + 4]
        exact += a == b
        if suffix == "_bitmap_offset" and a != b:
            # This authored bitmap is rotated by 10 degrees at (50, 50).
            # Separate the geometric rim from interior color reconstruction.
            x = i // 4 % expected.width + 0.5 - 50
            y = i // 4 // expected.width + 0.5 - 50
            u, v = cosine * x + sine * y, -sine * x + cosine * y
            edge_difference += min(u, v, expected.width - u, expected.height - v) <= 1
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
    if suffix == "" and expected.getbbox() != actual.getbbox():
        raise SystemExit("The original half-scale scene changed its occupied bounds.")
    if suffix == "_bitmap_scale" and exact != expected.width * expected.height:
        raise SystemExit("Aligned half-scale sampling of the shared input is not byte-identical.")
    if suffix == "_bitmap_offset" and (
        edge_difference or visible_difference or expected.getbbox() != actual.getbbox()
    ):
        raise SystemExit("Shared rotation changed coverage bounds, its exact rim, or interior by >1.")

    print(
        f"{suffix or 'scale'}: reference bounds {expected.getbbox()}, "
        f"native bounds {actual.getbbox()}, {exact}/{expected.width * expected.height} exact, "
        f"{visible_difference} visible samples differ by >1, {alpha_difference} alpha samples differ by >1"
    )
