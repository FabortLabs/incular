#!/usr/bin/env bash
set -euo pipefail
audit=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
cd "$audit/../.."
export DART_SUPPRESS_ANALYTICS=1 FLUTTER_SUPPRESS_ANALYTICS=true CI=true
unset SWARMING_TASK_ID
root="$PWD"
ref="$root/.tmp/flutter"
[[ $(git -C "$ref" rev-parse HEAD) == ab2912035e160d9cad6306df307576da6128ebdb ]]
mkdir -p "$root/.tmp/flutter350-full-audit"
scratch=$(mktemp -d "$root/.tmp/flutter350-full-audit/linux-local-wide-shadows-XXXXXXXX")
mkdir "$scratch/test"
cp audits/flutter-3.50.0-parity/reference-probes/pubspec.yaml "$scratch/pubspec.yaml"
git -C "$ref" show HEAD:packages/flutter/test/painting/box_painter_test.dart > "$scratch/test/box_painter_test.dart"
cmp "$ref/packages/flutter/test/painting/box_painter_test.dart" "$scratch/test/box_painter_test.dart"
(
    cd "$scratch"
    "$ref/bin/flutter" pub get --offline > pub.log 2>&1
    nice -n 12 "$ref/bin/flutter" test --no-pub --update-goldens --concurrency=1 --reporter expanded --name '^BoxShadow BoxStyle\.(normal|outer|solid|inner)\.wide_radius$' test/box_painter_test.dart > original.log 2>&1
)
export INCULAR_WIDE_SHADOW_CAPTURE_DIR="$scratch" INCULAR_WGPU_REQUIRE_GPU=1 WGPU_BACKEND=vulkan
nice -n 12 cargo rustc --locked --offline -j1 -p incular --no-default-features --features incular-wgpu/vulkan --test flutter350_box_shadow_pixels --message-format=json -- --cfg 'feature="vulkan"' > "$scratch/native-build.jsonl" 2> "$scratch/native-build.log"
bin=$(python3 - "$scratch/native-build.jsonl" <<'PY'
import json,sys
for line in open(sys.argv[1]):
    item=json.loads(line)
    if item.get("target",{}).get("name")=="flutter350_box_shadow_pixels" and item.get("executable"):
        print(item["executable"])
PY
)
test -n "$bin"
"$bin" --test-threads=1 > "$scratch/native.log" 2>&1
python3 "$audit/compare-original-wide-shadows.py" "$scratch"
printf '%s\n' "$scratch"
