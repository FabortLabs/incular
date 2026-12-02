#!/usr/bin/env python3
"""Compare two coverage models against actual pinned Flutter image readbacks.

Use the reference-probe rotated_image_coverage_sweep_test.dart to produce
the alpha crops. This is a numerical experiment, not renderer code.
"""
import argparse
from math import cos, floor, radians, sin
from pathlib import Path

CASES = [(100, angle) for angle in (0, 1, 5, 17, 33, 45, 65, 89, 90, -1, -33)]
CASES += [(side, angle) for side in (2, 7, 19) for angle in (17, 45, 89)]
LEFT, TOP, WIDTH = 320, 220, 160


def edges(points):
    return zip(points[-1:] + points[:-1], points)


def clip(points, axis, bound, sign):
    result = []
    for a, b in edges(points):
        da, db = (a[axis] - bound) * sign, (b[axis] - bound) * sign
        if (da < 0) != (db < 0):
            t = da / (da - db)
            result.append(tuple(u + t * (v - u) for u, v in zip(a, b)))
        if db >= 0:
            result.append(b)
    return result


def pixel_area(points, x, y):
    for axis, bound, sign in ((0, x, 1), (0, x + 1, -1), (1, y, 1), (1, y + 1, -1)):
        points = clip(points, axis, bound, sign)
        if not points:
            return 0
    return abs(sum((a[0] - x) * (b[1] - y) - (a[1] - y) * (b[0] - x)
                   for a, b in edges(points))) / 2


def snapped_strips(points, y):
    corners = [(floor(x * 256) / 256, floor(v * 4 + 0.5) / 4) for x, v in points]
    slopes = []
    for a, b in edges(corners):
        (x0, y0), (x1, y1) = sorted((a, b), key=lambda p: p[1])
        if y0 != y1:
            dx = floor((x1 - x0) * 64) / 64
            slope = int(dx / (y1 - y0) * 65536) / 65536
            slopes.append((x0, y0, y1, slope))
    cuts = sorted({y, y + 1} | {v for _, a, b, _ in slopes for v in (a, b) if y < v < y + 1})
    for start, end in zip(cuts, cuts[1:]):
        positions = []
        for x0, y0, y1, slope in slopes:
            if y0 <= start < end <= y1:
                positions.append(tuple(floor((x0 + (v - y0) * slope) * 16 + 0.5) / 16
                                       for v in (start, end)))
        if len(positions) == 2:
            left, right = sorted(positions, key=sum)
            yield [(left[0], start), (right[0], start), (right[1], end), (left[1], end)]


def statistics(differences):
    return sum(delta != 0 for delta in differences), sum(differences), max(differences)


def compare(reference, side, degrees):
    if len(reference) != WIDTH * WIDTH:
        raise ValueError(f"invalid alpha crop for side {side}, angle {degrees}")
    angle = radians(degrees)
    half = side / 2
    corners = [
        (400 + cos(angle) * x - sin(angle) * y, 300 + sin(angle) * x + cos(angle) * y)
        for x, y in ((-half, -half), (half, -half), (half, half), (-half, half))
    ]
    analytic, snapped = [], []
    for y in range(TOP, TOP + WIDTH):
        strips = list(snapped_strips(corners, y))
        for x in range(LEFT, LEFT + WIDTH):
            alpha = reference[(y - TOP) * WIDTH + x - LEFT]
            area = min(255, floor(pixel_area(corners, x, y) * 255 + 0.5))
            scan = min(255, floor(sum(pixel_area(strip, x, y) for strip in strips) * 256 + 0.5))
            analytic.append(abs(area - alpha))
            snapped.append(abs(scan - alpha))
    return statistics(analytic), statistics(snapped)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("captures", type=Path)
    args = parser.parse_args()
    print("Each result: (differing alpha bytes, sum of absolute error, maximum error)")
    for side, degrees in CASES:
        raw = (args.captures / f"{side}-{degrees}.alpha8").read_bytes()
        ordinary, scanline = compare(raw, side, degrees)
        print(f"{side:3}px at {degrees:3} degrees: geometric={ordinary}; snapped={scanline}")


if __name__ == "__main__":
    main()
