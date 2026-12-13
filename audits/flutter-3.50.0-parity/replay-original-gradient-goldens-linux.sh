#!/usr/bin/env bash
# Generate the original Flutter fixtures and verify actual native WGPU pixels.
set -euo pipefail
audit=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
root=$(cd -- "$audit/../.." && pwd -P)
ref="$root/.tmp/flutter"
[[ $(git -C "$ref" rev-parse HEAD) == ab2912035e160d9cad6306df307576da6128ebdb ]]
mkdir -p -- "$root/.tmp"
scratch=$(mktemp -d "$root/.tmp/gradient-original-pixels-XXXXXXXX")
mkdir "$scratch/test" "$scratch/config"
cp -- "$audit/reference-probes/pubspec.yaml" "$scratch/pubspec.yaml"
git -C "$ref" show HEAD:packages/flutter/test/painting/gradient_test.dart > "$scratch/test/gradient_test.dart"
cmp -- "$ref/packages/flutter/test/painting/gradient_test.dart" "$scratch/test/gradient_test.dart"
(
  cd -- "$scratch"
  unset SWARMING_TASK_ID
  export CI=true FLUTTER_SUPPRESS_ANALYTICS=true DART_SUPPRESS_ANALYTICS=1 XDG_CONFIG_HOME="$scratch/config"
  "$ref/bin/flutter" pub get --offline > pub.log 2>&1 || { cat pub.log; exit 1; }
  nice -n 12 "$ref/bin/flutter" test --no-pub --update-goldens --concurrency=1 --reporter expanded \
    --name '^Transforms Gradients - (45|90) degrees ' test/gradient_test.dart
)
cd -- "$root"
printf 'Flutter and native readback directory: %s\n' "$scratch"
export INCULAR_GRADIENT_CAPTURE_DIR="$scratch" INCULAR_WGPU_REQUIRE_GPU=1 LP_NUM_THREADS="${LP_NUM_THREADS:-1}"
nice -n 12 cargo test --locked --offline -j1 -p incular-parity-harness \
  --test gradient_original_images -- --test-threads=1 --nocapture
