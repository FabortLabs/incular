#!/usr/bin/env python3
"""Read raw straight RGBA captures from the rotated bevel component probes."""

import argparse
from pathlib import Path


EXTENT = 192


def read_capture(path: Path) -> bytes:
    frame = path.read_bytes()
    if len(frame) != EXTENT * EXTENT * 4:
        raise ValueError(f"Expected {EXTENT} × {EXTENT} RGBA pixels in {path}")
    return frame


def measure(reference: bytes, actual: bytes) -> tuple[int, int, int, int]:
    changed = peak = channels = alpha = 0
    for index in range(0, len(reference), 4):
        pixel = [
            abs(reference[index + channel] - actual[index + channel])
            for channel in range(4)
        ]
        delta = max(pixel)
        changed += delta != 0
        peak = max(peak, delta)
        channels += sum(pixel)
        alpha += pixel[3]
    return changed, peak, channels, alpha


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    print("mode,component,route,changed_pixels,peak_channel,total_channels,total_alpha")
    for mode in ("none", "hard", "aa", "saved"):
        for component in ("surface", "child", "stack"):
            reference = read_capture(args.directory / f"flutter.{mode}.{component}.rgba")
            routes = ("retained",) if component == "surface" else ("retained", "canvas")
            for route in routes:
                actual = read_capture(
                    args.directory / f"wgpu.{mode}.{component}.{route}.rgba"
                )
                print(mode, component, route, *measure(reference, actual), sep=",")


if __name__ == "__main__":
    main()
