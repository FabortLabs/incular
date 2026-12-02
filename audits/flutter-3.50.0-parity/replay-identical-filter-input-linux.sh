#!/usr/bin/env bash
# Run only the pinned and native filter isolation probes.
set -euo pipefail
audit=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
root=$(cd -- "$audit/../.." && pwd -P)
if [[ ! -v INCULAR_FILTER_ISOLATION_DIR ]]; then
  mkdir -p "$root/.tmp"
  INCULAR_FILTER_ISOLATION_DIR=$(mktemp -d "$root/.tmp/identical-filter-input-XXXXXXXX")
fi
mkdir -p "$INCULAR_FILTER_ISOLATION_DIR"
INCULAR_FILTER_ISOLATION_DIR=$(cd -- "$INCULAR_FILTER_ISOLATION_DIR" && pwd -P)
export INCULAR_FILTER_ISOLATION_DIR WGPU_BACKEND=vulkan
probe=image_filter_identical_input_test.dart
if [[ -v INCULAR_FILTER_REFERENCE_PROJECT ]]; then
  # Reuse an already-resolved Flutter test project, but only if its two
  # framework packages come from this exact pinned checkout.
  flutter="$root/.tmp/flutter"
  [[ $(git -C "$flutter" rev-parse HEAD) == ab2912035e160d9cad6306df307576da6128ebdb ]]
  reference=$(cd -- "$INCULAR_FILTER_REFERENCE_PROJECT" && pwd -P)
  python3 - "$reference/.dart_tool/package_config.json" "$flutter" <<'CONFIG'
import json
from pathlib import Path
import sys
from urllib.parse import unquote, urljoin, urlsplit

config = Path(sys.argv[1]).resolve()
root = Path(sys.argv[2]).resolve()
packages = {p["name"]: p for p in json.loads(config.read_bytes())["packages"]}
for name in ("flutter", "flutter_test"):
    uri = urlsplit(urljoin(config.as_uri(), packages[name]["rootUri"]))
    resolved = Path(unquote(uri.path)).resolve()
    assert uri.scheme == "file" and resolved == root / "packages" / name, (name, resolved)
CONFIG
  mkdir -p "$reference/test"
  cp "$audit/reference-probes/test/$probe" "$reference/test/$probe"
  (
    cd "$reference"
    CI=true FLUTTER_SUPPRESS_ANALYTICS=true DART_SUPPRESS_ANALYTICS=1 \
      nice -n 12 "$flutter/bin/flutter" test --no-pub --concurrency=1 --reporter expanded "test/$probe"
  )
else
  bash "$audit/run-reference-linux.sh" probe "$probe"
fi
cd "$root"
nice -n 12 cargo test --locked --offline -j1 -p incular --no-default-features --features vulkan \
  --test flutter350_image_filter_original_pixels capture_filters_with_identical_source_alpha \
  -- --exact --test-threads=1
python3 - "$INCULAR_FILTER_ISOLATION_DIR" <<'PY'
from pathlib import Path
import sys

directory = Path(sys.argv[1])
width, height = 64, 48
names = ("source", "blur_1", "blur_3", "blur_10", "blur_offset", "dilate", "erode")
print("scene         exact alpha   exact RGBA   max alpha delta   support mismatch")
for name in names:
    flutter, incular = (
        (directory / f"{engine}_{name}.rgba").read_bytes()
        for engine in ("flutter", "incular")
    )
    assert len(flutter) == len(incular) == width * height * 4, name
    a, b = flutter[3::4], incular[3::4]
    exact_alpha = sum(x == y for x, y in zip(a, b))
    exact_rgba = sum(
        flutter[index:index + 4] == incular[index:index + 4]
        for index in range(0, len(flutter), 4)
    )
    max_delta = max(abs(x - y) for x, y in zip(a, b))
    support = sum((x != 0) != (y != 0) for x, y in zip(a, b))
    print(f"{name:12}  {exact_alpha:11}  {exact_rgba:11}  {max_delta:16}  {support:17}")
print(f"Flutter and WGPU RGBA: {directory}")
PY
