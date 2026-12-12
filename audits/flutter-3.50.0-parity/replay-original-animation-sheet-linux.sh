#!/usr/bin/env bash
# Generate the two pinned animation sheets and compare actual WGPU capture bytes.
set -euo pipefail
audit=$(cd -- "$(dirname -- "$0")" && pwd -P)
root=$(cd -- "$audit/../.." && pwd -P)
ref="$root/.tmp/flutter"
[[ $(git -C "$ref" rev-parse HEAD) == ab2912035e160d9cad6306df307576da6128ebdb ]]
scratch=$(mktemp -d "$root/.tmp/animation-sheet-original-XXXXXXXX")
mkdir -p "$scratch/test" "$scratch/config"
cp -- "$audit/reference-probes/pubspec.yaml" "$scratch/pubspec.yaml"
fixture=packages/flutter/test/animation/animation_sheet_test.dart
git -C "$ref" show "HEAD:$fixture" > "$scratch/test/animation_sheet_test.dart"
cmp "$ref/$fixture" "$scratch/test/animation_sheet_test.dart"
(
  cd "$scratch"
  unset SWARMING_TASK_ID
  export XDG_CONFIG_HOME="$scratch/config" CI=true FLUTTER_SUPPRESS_ANALYTICS=true
  "$ref/bin/flutter" pub get --offline >pub.log 2>&1 || { cat pub.log; exit 1; }
  nice -n 12 "$ref/bin/flutter" test --no-pub --update-goldens --concurrency=1     --reporter expanded --name '^(recording disposes images|correctly records frames using collate|use allLayers to record out-of-subtree contents)$'     test/animation_sheet_test.dart
)
cd "$root"
export INCULAR_ANIMATION_SHEET_REFERENCE_DIR="$scratch" INCULAR_WGPU_REQUIRE_GPU=1 WGPU_BACKEND=vulkan
nice -n 12 cargo test --locked --offline -j1 -p incular-parity-harness   --test animation_sheet_reference -- --test-threads=1
