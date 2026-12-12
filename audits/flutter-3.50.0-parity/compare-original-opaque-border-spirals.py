#!/usr/bin/env python3
"""Compare both complete 3× opaque-border fixture rasters and their alpha controls."""
import argparse
from pathlib import Path

from PIL import Image

SIZE = (2400, 1800)
SCENES = (
    ("rounded", "painting.box_decoration.border"),
    ("circle", "painting.shape_decoration.outlined_border"),
)
VARIANTS = (("opaque", "should_be_white"), ("near", "show_lines_due_to_opacity"))


def read_image(path):
    with Image.open(path) as image:
        if image.size != SIZE:
            raise ValueError(f"{path}: expected {SIZE}, got {image.size}")
        return image.convert("RGBA").tobytes()


def darkened_overlap(opaque, near):
    return sum(
        red == 255 and alpha == 255 and near_red <= 215 and near_alpha == 255
        for red, alpha, near_red, near_alpha
        in zip(opaque[0::4], opaque[3::4], near[0::4], near[3::4])
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("flutter_goldens", type=Path)
    parser.add_argument("native_rgba", type=Path)
    args = parser.parse_args()
    total = SIZE[0] * SIZE[1]
    for kind, prefix in SCENES:
        expected, actual = [], []
        for variant, suffix in VARIANTS:
            a = read_image(args.flutter_goldens / f"{prefix}.{suffix}.png")
            b = (args.native_rgba / f"{kind}-{variant}.rgba").read_bytes()
            if len(b) != len(a):
                raise ValueError(f"{kind} {variant}: expected {len(a)} RGBA bytes, got {len(b)}")
            matches = sum(
                x == y for x, y in zip(memoryview(a).cast("I"), memoryview(b).cast("I"))
            )
            print(f"{kind:7} {variant:6}: {matches:,}/{total:,} exact RGBA pixels")
            expected.append(a)
            actual.append(b)
        print(
            f"{kind:7} darkened overlap pixels: "
            f"Flutter={darkened_overlap(*expected):,}, wgpu={darkened_overlap(*actual):,}"
        )


if __name__ == "__main__":
    main()
