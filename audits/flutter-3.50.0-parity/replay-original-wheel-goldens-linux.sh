#!/usr/bin/env bash
# Capture the real pinned Flutter and WGPU mounted widget output.
set -euo pipefail
audit=$(cd -- "$(dirname -- "$0")" && pwd -P)
root=$(cd -- "$audit/../.." && pwd -P)
ref="$root/.tmp/flutter"
[[ $(git -C "$ref" rev-parse HEAD) == ab2912035e160d9cad6306df307576da6128ebdb ]]
scratch=$(mktemp -d "$root/.tmp/wheel-original-pixels-XXXXXXXX")
mkdir -p "$scratch/test/widgets" "$scratch/test/rendering" "$scratch/config"
cp -- "$audit/reference-probes/pubspec.yaml" "$scratch/pubspec.yaml"
for file in widgets/list_wheel_scroll_view_test.dart rendering/rendering_tester.dart; do
  git -C "$ref" show "HEAD:packages/flutter/test/$file" > "$scratch/test/$file"
  cmp "$ref/packages/flutter/test/$file" "$scratch/test/$file"
done
(
  cd "$scratch"
  unset SWARMING_TASK_ID
  export XDG_CONFIG_HOME="$scratch/config" CI=true FLUTTER_SUPPRESS_ANALYTICS=true
  "$ref/bin/flutter" pub get --offline >pub.log 2>&1 || { cat pub.log; exit 1; }
  nice -n 12 "$ref/bin/flutter" test --no-pub --update-goldens --concurrency=1     --reporter expanded --name '^viewport transformation (Center child is magnified|Curve the wheel to the left)$'     test/widgets/list_wheel_scroll_view_test.dart
)
cd "$root"
export INCULAR_WHEEL_CAPTURE_DIR="$scratch" INCULAR_WGPU_REQUIRE_GPU=1 WGPU_BACKEND=vulkan
nice -n 12 cargo test --locked --offline -j1 -p incular-parity-harness   --test projective_wheel_original_images -- --nocapture --test-threads=1
printf 'Captured Flutter and WGPU PNGs: %s\n' "$scratch"
python3 - "$scratch" <<'PYTHON'
import sys
from pathlib import Path
from PIL import Image

root = Path(sys.argv[1])
matches = True
for native, golden in (
    ("magnified", "center_child.magnified"),
    ("curved", "curved_wheel.left"),
):
    expected = Image.open(root / "test/widgets" / f"list_wheel_scroll_view.{golden}.png").convert("RGBA")
    actual = Image.open(root / f"native-{native}.png").convert("RGBA")
    assert expected.size == actual.size == (800, 600)
    ref, result = expected.tobytes(), actual.tobytes()
    visible_union = over_one = different = missing_opaque = extra_opaque = 0
    for index in range(0, len(ref), 4):
        a, b = ref[index:index + 4], result[index:index + 4]
        if a[3] == 0 and b[3] == 0:
            continue
        visible_union += 1
        delta = max(abs(a[3] - b[3]) * 255,
                    *(abs(a[c] * a[3] - b[c] * b[3]) for c in range(3)))
        different += delta > 0
        over_one += delta > 255
        missing_opaque += a[3] >= 250 and b[3] == 0
        extra_opaque += b[3] >= 250 and a[3] == 0
    print(f"{native}: bounds {expected.getchannel('A').getbbox()} vs {actual.getchannel('A').getbbox()}, "
          f"{different} of {visible_union} drawn pixels differ, {over_one} by more than one unit; "
          f"{missing_opaque} missing / {extra_opaque} extra opaque pixels")
    matches &= different == 0
sys.exit(0 if matches else 1)
PYTHON
