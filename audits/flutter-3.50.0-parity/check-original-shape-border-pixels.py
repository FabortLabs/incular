"""Compare the checked-in frame archives to locally regenerated original goldens."""
import argparse
import struct
import zlib
from pathlib import Path

from PIL import Image


CONTINUOUS_NAMES = (
    "even",
    "varying",
    "topLeft",
    "topRight",
    "bottomLeft",
    "bottomRight",
    "large",
)
CONTINUOUS_COLORS = (
    (41, 121, 255),
    (200, 230, 201),
    (165, 214, 167),
    (129, 199, 132),
    (102, 187, 106),
    (76, 175, 80),
    (255, 23, 68),
)
SUPERELLIPSE_NAMES = (
    "all_zero",
    "all_circular",
    "all_elliptical",
    "clamping_uniform",
    "clamping_non_uniform",
    "regression_1",
    "long",
)


def records(path, has_size):
    data = path.read_bytes()
    head_format = struct.Struct("<III" if has_size else "<I")
    cursor = 0
    while cursor < len(data):
        header = head_format.unpack_from(data, cursor)
        cursor += head_format.size
        size = header[:2] if has_size else (800, 600)
        packed_size = header[-1]
        end = cursor + packed_size
        if not packed_size or end > len(data):
            raise AssertionError(f"invalid frame length in {path.name}")
        yield size, zlib.decompress(data[cursor:end])
        cursor = end


def rgba(path, expected_size):
    with Image.open(path) as png:
        if png.size != expected_size:
            raise AssertionError(f"{path.name}: {png.size} != {expected_size}")
        return png.convert("RGBA").tobytes()


def continuous(goldens, fixtures):
    stream = records(fixtures / "continuous-border-alpha.zlib", False)
    for suffix, color, (size, alpha) in zip(CONTINUOUS_NAMES, CONTINUOUS_COLORS, stream, strict=True):
        path = goldens / f"continuous_rectangle_border.golden_test_{suffix}_radii.png"
        pixels = rgba(path, size)
        assert len(alpha) == size[0] * size[1], path
        if pixels[3::4] != alpha:
            count = sum(a != b for a, b in zip(pixels[3::4], alpha, strict=True))
            raise AssertionError(f"{path.name}: {count} unequal alpha samples")
        opaque_rgb = bytes(color)
        if not all(
            pixels[i : i + 3] == opaque_rgb
            for i in range(0, len(pixels), 4)
            if pixels[i + 3] == 255
        ):
            raise AssertionError(f"{path.name}: differs at an opaque RGB sample")
        print(f"{path.name}: {len(alpha):,} exact alpha samples; all opaque RGB samples exact")


def superellipse(goldens, fixtures, update):
    # The originals use the full FlutterView at DPR 3; the older authored
    # archive is a different 1x capture at the nearest retained boundary.
    path = fixtures / "superellipse-border-original-dpr3-rgba.zlib"
    if update:
        with path.open("wb") as archive:
            for suffix in SUPERELLIPSE_NAMES:
                png = goldens / f"painting.rounded_superellipse_border.{suffix}.png"
                pixels = rgba(png, (2400, 1800))
                packed = zlib.compress(pixels, 9)
                archive.write(struct.pack("<III", 2400, 1800, len(packed)))
                archive.write(packed)

    stream = records(path, True)
    for suffix, (size, archived) in zip(SUPERELLIPSE_NAMES, stream, strict=True):
        png = goldens / f"painting.rounded_superellipse_border.{suffix}.png"
        assert size == (2400, 1800), png
        pixels = rgba(png, size)
        if pixels != archived:
            raise AssertionError(
                f"{png.name}: "
                f"{sum(a != b for a, b in zip(pixels, archived, strict=True))} differing RGBA bytes"
            )
        print(f"{png.name}: {len(pixels) // 4:,} exact RGBA samples at DPR 3")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("goldens", type=Path)
    parser.add_argument("fixtures", type=Path)
    parser.add_argument("--update-superellipse", action="store_true")
    args = parser.parse_args()
    continuous(args.goldens, args.fixtures)
    superellipse(args.goldens, args.fixtures, args.update_superellipse)


if __name__ == "__main__":
    main()
