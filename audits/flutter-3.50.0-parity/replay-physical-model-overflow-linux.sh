#!/usr/bin/env bash
# Replay the one pinned PhysicalModel overflow golden and the native scene.
set -euo pipefail
audit=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
root=$(cd -- "$audit/../.." && pwd -P)
flutter="$root/.tmp/flutter"
[[ $(git -C "$flutter" rev-parse HEAD) == ab2912035e160d9cad6306df307576da6128ebdb ]]
export CI=true FLUTTER_SUPPRESS_ANALYTICS=true DART_SUPPRESS_ANALYTICS=1
unset SWARMING_TASK_ID
mkdir -p "$root/.tmp"
capture=$(mktemp -d "$root/.tmp/physical-model-overflow-XXXXXXXX")
if [[ ! -v INCULAR_REFERENCE_PROBE_PROJECT ]]; then
  INCULAR_REFERENCE_PROBE_PROJECT="$capture/reference"
  mkdir -p "$INCULAR_REFERENCE_PROBE_PROJECT"
  cp "$audit/reference-probes/pubspec.yaml" "$INCULAR_REFERENCE_PROBE_PROJECT/pubspec.yaml"
  (cd "$INCULAR_REFERENCE_PROBE_PROJECT" && "$flutter/bin/flutter" pub get --offline)
fi
export INCULAR_REFERENCE_PROBE_PROJECT
# The probe runner also verifies the pre-resolved SDK package roots.
bash "$audit/run-reference-linux.sh" probe physical_model_overflow_geometry_test.dart
reference=$(cd -- "$INCULAR_REFERENCE_PROBE_PROJECT" && pwd -P)
source="$flutter/packages/flutter/test/widgets/physical_model_test.dart"
cp -- "$source" "$reference/test/physical_model_test.dart"
cmp -- "$source" "$reference/test/physical_model_test.dart"
(
  cd "$reference"
  nice -n 12 "$flutter/bin/flutter" test --no-pub --update-goldens --concurrency=1 \
    --reporter expanded --name '^PhysicalModel - clips when overflows and elevation is 0$' \
    test/physical_model_test.dart
)
cp -- "$reference/test/physical_model_overflow.png" "$capture/flutter.png"
export INCULAR_FLUTTER_TEST_FONT_PATH="$capture/FlutterTest.ttf"
python3 "$audit/extract-flutter-test-font.py" "$flutter" "$INCULAR_FLUTTER_TEST_FONT_PATH"
export INCULAR_PHYSICAL_OVERFLOW_DIR="$capture" WGPU_BACKEND=vulkan INCULAR_WGPU_REQUIRE_GPU=1
cd "$root"
nice -n 12 cargo test --locked --offline -j1 -p incular --no-default-features --features vulkan \
  --test flutter350_physical_overflow_pixels -- --test-threads=1
python3 - "$capture" <<'PY'
from collections import Counter
from pathlib import Path
import sys

from PIL import Image

capture = Path(sys.argv[1])
flutter = Image.open(capture / "flutter.png").convert("RGBA")
assert flutter.size == (2400, 1800), flutter.size
native = Image.frombytes("RGBA", flutter.size, (capture / "incular.rgba").read_bytes())
native.save(capture / "incular.png")
delta = Counter()
a, b = flutter.tobytes(), native.tobytes()
for i in range(0, len(a), 4):
    if a[i:i+4] != b[i:i+4]:
        x = (i // 4) % flutter.width
        delta["indicator" if 2040 <= x < 2250 else "outside indicator"] += 1
assert flutter.getbbox() == native.getbbox() == (150, 150, 2400, 1650)
for name, pixels in (("Flutter", a), ("wgpu", b)):
    red = sum(pixels[i:i+4] == b"\x90\x00\x00\xff" for i in range(0, len(pixels), 4))
    print(f"{name} overflow label: {red} opaque red pixels")
print(f"Different RGBAs: {delta.total()} of {flutter.width * flutter.height}; {dict(delta)}")
print(f"Flutter and wgpu PNGs: {capture}")
PY
