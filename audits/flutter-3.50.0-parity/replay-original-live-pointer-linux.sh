#!/usr/bin/env bash
# Regenerate the unchanged active Flutter live-binding recording and check WGPU.
set -euo pipefail
audit=$(cd -- "$(dirname -- "$0")" && pwd -P)
root=$(cd -- "$audit/../.." && pwd -P)
ref="$root/.tmp/flutter"
[[ $(git -C "$ref" rev-parse HEAD) == ab2912035e160d9cad6306df307576da6128ebdb ]]
scratch=$(mktemp -d "$root/.tmp/live-pointer-original-XXXXXXXX")
mkdir -p "$scratch/test" "$scratch/config"
cp -- "$audit/reference-probes/pubspec.yaml" "$scratch/pubspec.yaml"
fixture=packages/flutter/test/animation/live_binding_test.dart
git -C "$ref" show "HEAD:$fixture" > "$scratch/test/live_binding_test.dart"
cmp "$ref/$fixture" "$scratch/test/live_binding_test.dart"
(
  cd "$scratch"
  unset SWARMING_TASK_ID
  export XDG_CONFIG_HOME="$scratch/config" CI=true FLUTTER_SUPPRESS_ANALYTICS=true
  "$ref/bin/flutter" pub get --offline >pub.log 2>&1 || { cat pub.log; exit 1; }
  nice -n 12 "$ref/bin/flutter" test --no-pub --update-goldens --concurrency=1 \
    --reporter expanded --name '^Should show event indicator for pointer events with setSurfaceSize$' \
    test/live_binding_test.dart
)
cd "$root"
export INCULAR_LIVE_POINTER_REFERENCE_PNG="$scratch/test/LiveBinding.press.animation.2.png"
export INCULAR_WGPU_REQUIRE_GPU=1 WGPU_BACKEND=vulkan
nice -n 12 cargo test --locked --offline -j1 -p incular-parity-harness \
  --test live_pointer_reference -- --test-threads=1 --nocapture
