#!/usr/bin/env bash
set -euo pipefail
audit=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
root=$(cd -- "$audit/../.." && pwd -P)
ref="$root/.tmp/flutter"
[[ $(git -C "$ref" rev-parse HEAD) == ab2912035e160d9cad6306df307576da6128ebdb ]]
unset SWARMING_TASK_ID
export DART_SUPPRESS_ANALYTICS=1 FLUTTER_SUPPRESS_ANALYTICS=true CI=true
scratch=$(mktemp -d "$root/.tmp/linux-local-image-filter-subtree-XXXXXXXX")
mkdir "$scratch/test"
cp -- "$audit/reference-probes/pubspec.yaml" "$scratch/pubspec.yaml"
git -C "$ref" show HEAD:packages/flutter/test/widgets/image_filter_test.dart > "$scratch/test/image_filter_test.dart"
cmp -- "$ref/packages/flutter/test/widgets/image_filter_test.dart" "$scratch/test/image_filter_test.dart"
(
  cd "$scratch"
  "$ref/bin/flutter" pub get --offline >pub.log 2>&1
  nice -n 12 "$ref/bin/flutter" test --no-pub --update-goldens --concurrency=1 --reporter expanded --name '^Image filter - (blur( with offset)?|dilate|erode)$' test/image_filter_test.dart
)
cd "$root"
export INCULAR_FILTER_CAPTURE_DIR="$scratch" INCULAR_WGPU_REQUIRE_GPU=1 WGPU_BACKEND=vulkan
nice -n 12 cargo rustc --locked --offline -j1 -p incular --no-default-features --features incular-wgpu/vulkan --test flutter350_image_filter_original_pixels --message-format=json -- --cfg 'feature="vulkan"' > "$scratch/native-build.jsonl"
binary=$(python3 - "$scratch/native-build.jsonl" <<'PY'
import json, sys
for line in open(sys.argv[1]):
    message = json.loads(line)
    if message.get("target", {}).get("name") == "flutter350_image_filter_original_pixels" and message.get("executable"):
        print(message["executable"])
PY
)
test -n "$binary"
"$binary" --test-threads=1
python3 "$audit/compare-original-subtree-filter-pixels.py" "$scratch" --require-exact blur blur_offset dilate erode
printf 'Reference PNGs and native captures: %s\n' "$scratch"
