#!/usr/bin/env bash
# Exact source golden, authored input parity, and full native Vulkan capture.
set -euo pipefail
audit=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
root=$(cd -- "$audit/../.." && pwd -P)
flutter="$root/.tmp/flutter"
[[ $(git -C "$flutter" rev-parse HEAD) == ab2912035e160d9cad6306df307576da6128ebdb ]]
export CI=true FLUTTER_SUPPRESS_ANALYTICS=true DART_SUPPRESS_ANALYTICS=1
unset SWARMING_TASK_ID
mkdir -p "$root/.tmp"
capture=$(mktemp -d "$root/.tmp/page-route-barrier-XXXXXXXX")
if [[ ! -v INCULAR_REFERENCE_PROBE_PROJECT ]]; then
  INCULAR_REFERENCE_PROBE_PROJECT="$capture/reference"
  mkdir -p "$INCULAR_REFERENCE_PROBE_PROJECT"
  cp "$audit/reference-probes/pubspec.yaml" "$INCULAR_REFERENCE_PROBE_PROJECT/pubspec.yaml"
  (cd "$INCULAR_REFERENCE_PROBE_PROJECT" && "$flutter/bin/flutter" pub get --offline)
fi
export INCULAR_REFERENCE_PROBE_PROJECT
reference=$(cd -- "$INCULAR_REFERENCE_PROBE_PROJECT" && pwd -P)
mkdir -p "$reference/test"
for file in page_route_builder_test.dart button_tester.dart; do
  source="$flutter/packages/flutter/test/widgets/$file"
  cp -- "$source" "$reference/test/$file"
  cmp -- "$source" "$reference/test/$file"
done
# Also validates the resolved Flutter and Flutter Test package paths.
bash "$audit/run-reference-linux.sh" probe page_route_barrier_input_test.dart
(
  cd "$reference"
  nice -n 12 "$flutter/bin/flutter" test --no-pub --update-goldens --concurrency=1 \
    --reporter expanded --name '^Barriers show when using PageRouteBuilder$' test/page_route_builder_test.dart
)
cp -- "$reference/test/page_route_builder.barrier.png" "$capture/flutter.png"
export INCULAR_FLUTTER_TEST_FONT_PATH="$capture/FlutterTest.ttf"
python3 "$audit/extract-flutter-test-font.py" "$flutter" "$INCULAR_FLUTTER_TEST_FONT_PATH"
export INCULAR_PAGE_ROUTE_BARRIER_OUTPUT="$capture/incular.rgba"
export WGPU_BACKEND=vulkan INCULAR_WGPU_REQUIRE_GPU=1
cd "$root"
nice -n 12 cargo test --locked --offline -j1 -p incular --no-default-features --features vulkan \
  --test flutter350_page_route_barrier_pixels -- --test-threads=1
python3 - "$capture" <<'PY'
from collections import Counter
from pathlib import Path
import sys

from PIL import Image

capture = Path(sys.argv[1])
flutter = Image.open(capture / "flutter.png").convert("RGBA")
width, height = flutter.size
assert (width, height) == (2400, 1800), flutter.size
a = flutter.tobytes()
b = (capture / "incular.rgba").read_bytes()
assert len(a) == len(b)
Image.frombytes("RGBA", flutter.size, b).save(capture / "incular.png")
delta = Counter()
for i in range(0, len(a), 4):
    if a[i:i+4] != b[i:i+4]:
        y, x = divmod(i // 4, width)
        delta["panel" if y >= 1350 else "debug ribbon" if y < 300 and x > 2100 else "page"] += 1
assert delta["panel"] == 0, "the new 150-logical-pixel panel must remain unattenuated"
print(f"Exact RGBA: {width * height - delta.total()} of {width * height}; differences: {dict(delta)}")
print(f"Flutter and wgpu captures: {capture}")
PY
