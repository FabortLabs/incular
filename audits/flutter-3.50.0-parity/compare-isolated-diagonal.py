"""Compare the paired raw RGBA captures in the region between the two line caps."""

import argparse
from pathlib import Path

WIDTH, HEIGHT = 128, 104


def capture(directory, phase, variant):
    pixels = (directory / f"{variant[0]}{phase}_{variant[1]}.rgba").read_bytes()
    assert len(pixels) == WIDTH * HEIGHT * 4, (phase, variant)
    return pixels


def compare(left, right):
    pairs = [
        (left[i:i + 4], right[i:i + 4])
        for i in range(0, len(left), 4)
        if 24 <= (i // 4) % WIDTH < 104 and (left[i + 3] or right[i + 3])
    ]
    assert pairs
    total = len(pairs)
    different = sum(a != b for a, b in pairs)
    support = sum(bool(a[3]) != bool(b[3]) for a, b in pairs)
    alpha = max(abs(a[3] - b[3]) for a, b in pairs)
    return total, different, support, alpha


parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("directory", type=Path)
directory = parser.parse_args().directory

for phase in ("0.0", "0.25", "0.5", "0.75"):
    for left, right, exact in (
        (("", "stroke"), ("", "reversed"), True),
        (("", "stroke"), ("", "line"), True),
        (("", "stroke"), ("", "outline"), True),
        (("incular_", "stroke"), ("incular_", "reversed"), True),
        (("incular_", "stroke"), ("incular_", "outline"), False),
        (("", "stroke"), ("incular_", "stroke"), False),
        (("", "outline"), ("incular_", "outline"), False),
    ):
        total, different, support, alpha = compare(
            capture(directory, phase, left), capture(directory, phase, right)
        )
        print(f"{phase} {''.join(left)} vs {''.join(right)}: {different}/{total} differ, "
              f"{support} support changes, largest alpha delta {alpha}")
        if exact:
            assert not different, (phase, left, right, different)
