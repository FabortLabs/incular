#!/usr/bin/env bash
# Compare the actual unfiltered source of the subtree filter originals.
set -euo pipefail
audit=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
root=$(cd -- "$audit/../.." && pwd -P)
mkdir -p "$root/.tmp"
INCULAR_PLACEHOLDER_RASTER_DIR=$(mktemp -d "$root/.tmp/placeholder-raster-XXXXXXXX")
export INCULAR_PLACEHOLDER_RASTER_DIR WGPU_BACKEND=vulkan INCULAR_WGPU_REQUIRE_GPU=1
bash "$audit/run-reference-linux.sh" probe placeholder_unfiltered_raster_test.dart
cd "$root"
nice -n 12 cargo test --locked --offline -j1 -p incular --no-default-features --features vulkan \
  --test flutter350_placeholder_stroke_pixels -- --test-threads=1
python3 - "$INCULAR_PLACEHOLDER_RASTER_DIR" <<'PY'
from collections import Counter, defaultdict
from pathlib import Path
import sys

directory = Path(sys.argv[1])
width, height = 800, 600
print("scene   region                 nonzero union   RGBA differs   alpha > 1   support differs   max alpha delta")
for name, stroke, offset in (("thin", 2, 0), ("thick", 4, 0), ("offset", 2, 50)):
    flutter, incular = (
        (directory / f"{engine}_{name}.rgba").read_bytes()
        for engine in ("flutter", "incular")
    )
    assert len(flutter) == len(incular) == width * height * 4, name
    regions = defaultdict(Counter)
    for i in range(0, len(flutter), 4):
        a, b = flutter[i + 3], incular[i + 3]
        if not (a or b):
            continue
        y, x = divmod(i // 4, width)
        x, y = x + .5 - offset, y + .5 - offset
        # These are geometric reporting bands, not an antialias oracle.
        on_border = min(abs(x), abs(width - x), abs(y), abs(height - y)) <= stroke / 2 + 2
        n_diagonals = sum(
            abs(d) <= stroke / 2 + 1 for d in (-.6 * x + .8 * y, .6 * x + .8 * y - 480)
        )
        if on_border and n_diagonals:
            key = "border crossing"
        elif on_border:
            key = "isolated border"
        else:
            key = ("outside bands", "isolated diagonal", "diagonal crossing")[n_diagonals]
        row = regions[key]
        delta = abs(a - b)
        row["nonzero"] += 1
        row["rgba"] += flutter[i:i + 4] != incular[i:i + 4]
        row["over_one"] += delta > 1
        row["support"] += bool(a) != bool(b)
        row["max"] = max(row["max"], delta)
    for key, row in sorted(regions.items()):
        print(f"{name:7} {key:20} {row['nonzero']:14} {row['rgba']:14} "
              f"{row['over_one']:11} {row['support']:17} {row['max']:17}")
    # The axis-aligned baseline is not a tolerance or a future expected failure.
    assert regions["isolated border"]["nonzero"] > 0, name
    assert regions["isolated border"]["rgba"] == 0, name
print(f"Flutter and WGPU RGBA: {directory}")
PY
