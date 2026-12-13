#!/usr/bin/env bash
# Run only the two original goldens in one ShaderMask registration.
set -euo pipefail
audit=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
root=$(cd -- "$audit/../.." && pwd -P)
flutter="$root/.tmp/flutter"
[[ $(git -C "$flutter" rev-parse HEAD) == ab2912035e160d9cad6306df307576da6128ebdb ]]
export CI=true FLUTTER_SUPPRESS_ANALYTICS=true DART_SUPPRESS_ANALYTICS=1
unset SWARMING_TASK_ID
mkdir -p "$root/.tmp"
capture=$(mktemp -d "$root/.tmp/shader-mask-offset-XXXXXXXX")
if [[ -v INCULAR_REFERENCE_PROBE_PROJECT ]]; then
  reference=$(cd -- "$INCULAR_REFERENCE_PROBE_PROJECT" && pwd -P)
  python3 - "$reference/.dart_tool/package_config.json" "$flutter" <<'CONFIG'
import json
from pathlib import Path
import sys
from urllib.parse import unquote, urljoin, urlsplit

config, root = (Path(argument).resolve() for argument in sys.argv[1:])
packages = {p["name"]: p for p in json.loads(config.read_bytes())["packages"]}
for name in ("flutter", "flutter_test"):
    uri = urlsplit(urljoin(config.as_uri(), packages[name]["rootUri"]))
    if uri.scheme != "file" or Path(unquote(uri.path)).resolve() != root / "packages" / name:
        raise SystemExit(f"{name} does not come from the pinned SDK")
CONFIG
else
  reference="$capture/reference"
  mkdir "$reference"
  cp "$audit/reference-probes/pubspec.yaml" "$reference/pubspec.yaml"
  (cd "$reference" && "$flutter/bin/flutter" pub get --offline)
fi
mkdir -p "$reference/test"
original="$flutter/packages/flutter/test/widgets/shader_mask_test.dart"
cp -- "$original" "$reference/test/shader_mask_test.dart"
cmp -- "$original" "$reference/test/shader_mask_test.dart"
(
  cd "$reference"
  nice -n 12 "$flutter/bin/flutter" test --no-pub --update-goldens --concurrency=1 \
    --reporter expanded --name '^Bounds rect includes offset visual inspection$' test/shader_mask_test.dart
)
for location in bottom_right top_left; do
  cp "$reference/test/shader_mask.bounds.matches_$location.png" "$capture/flutter_$location.png"
done
export INCULAR_SHADER_MASK_CAPTURE_DIR="$capture" WGPU_BACKEND=vulkan INCULAR_WGPU_REQUIRE_GPU=1
cd "$root"
nice -n 12 cargo test --locked --offline -j1 -p incular --no-default-features --features vulkan \
  --test flutter350_shader_mask_original_pixels -- --test-threads=1
python3 - "$capture" <<'PY'
from collections import Counter
from pathlib import Path
import sys

from PIL import Image

capture = Path(sys.argv[1])
reference_crops = []
for name, box in (("bottom_right", (700, 500, 800, 600)), ("top_left", (0, 0, 100, 100))):
    flutter = Image.open(capture / f"flutter_{name}.png").convert("RGBA")
    assert flutter.size == (800, 600)
    native = Image.frombytes("RGBA", flutter.size, (capture / f"incular_{name}.rgba").read_bytes())
    assert flutter.getbbox() == native.getbbox() == box
    reference_crops.append(flutter.crop(box).tobytes())
    native.save(capture / f"incular_{name}.png")
    a, b = flutter.tobytes(), native.tobytes()
    assert a[3::4] == b[3::4], "the shaders must have the same alpha at every point"
    delta = Counter(
        max(abs(x - y) for x, y in zip(a[i:i + 4], b[i:i + 4]))
        for i in range(0, len(a), 4)
    )
    assert delta[0] == 480_000, (name, delta)
    print(f"{name}: all {delta[0]} RGBA pixels match")
assert reference_crops[0] == reference_crops[1], "Flutter crop must translate without change"
print(f"Flutter and wgpu captures: {capture}")
PY
