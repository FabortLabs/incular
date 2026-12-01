#!/usr/bin/env bash
set -euo pipefail
audit=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
root=$(cd -- "$audit/../.." && pwd -P)
ref="$root/.tmp/flutter"
[[ $(git -C "$ref" rev-parse HEAD) == ab2912035e160d9cad6306df307576da6128ebdb ]]
unset SWARMING_TASK_ID
export DART_SUPPRESS_ANALYTICS=1 FLUTTER_SUPPRESS_ANALYTICS=true CI=true
capture=${INCULAR_CLIP_CAPTURE_DIR:-$(mktemp -d "$root/.tmp/linux-local-clip-goldens-XXXXXXXX")}
mkdir -p "$capture/test"
cp -- "$audit/reference-probes/pubspec.yaml" "$capture/pubspec.yaml"
for file in clip_test.dart test_border.dart; do
    git -C "$ref" show "HEAD:packages/flutter/test/widgets/$file" > "$capture/test/$file"
    cmp -- "$ref/packages/flutter/test/widgets/$file" "$capture/test/$file"
done
if [[ ${INCULAR_CLIP_REUSE_REFERENCE:-0} != 1 ]]; then
    (
        cd "$capture"
        "$ref/bin/flutter" pub get --offline >pub.log 2>&1
        nice -n 12 "$ref/bin/flutter" test --no-pub --update-goldens --concurrency=1 \
            --reporter expanded --name '^Clip(Rect|RRect|Oval|Path) painting$|^ClipRect save, overlay, and antialiasing$' \
            test/clip_test.dart
    )
fi
cd "$root"
export INCULAR_CLIP_CAPTURE_DIR="$capture" INCULAR_WGPU_REQUIRE_GPU=1
export WGPU_BACKEND=gl EGL_PLATFORM=surfaceless LIBGL_ALWAYS_SOFTWARE=1 LP_NUM_THREADS=1
export XDG_RUNTIME_DIR="$capture/xdg-runtime"
mkdir -p "$XDG_RUNTIME_DIR"
chmod 700 "$XDG_RUNTIME_DIR"
nice -n 12 cargo test --locked --offline -j1 -p incular --no-default-features --features gl \
    --test flutter350_clip_original_pixels -- --test-threads=1
python3 "$audit/compare-original-clip-pixels.py" "$capture" "$@"
printf 'Reference PNGs and wgpu captures: %s\n' "$capture"
