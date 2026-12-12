#!/usr/bin/env bash
set -euo pipefail
audit=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
root=$(cd -- "$audit/../.." && pwd -P)
ref="$root/.tmp/flutter"
[[ $(git -C "$ref" rev-parse HEAD) == ab2912035e160d9cad6306df307576da6128ebdb ]]
style=${1:-width}
case "$style" in
    width|height) ;;
    *) echo "usage: $0 [width|height]" >&2; exit 2 ;;
esac
unset SWARMING_TASK_ID
export DART_SUPPRESS_ANALYTICS=1 FLUTTER_SUPPRESS_ANALYTICS=true CI=true
scratch=$(mktemp -d "$root/.tmp/linux-local-original-selection-XXXXXXXX")
source_tests="$ref/packages/flutter/test/widgets"
mkdir -p "$scratch/test/widgets"
cp -- "$audit/reference-probes/pubspec.yaml" "$scratch/pubspec.yaml"
cp -- "$source_tests/"{clipboard_utils,editable_text_tester,editable_text_utils,live_text_utils,semantics_tester}.dart "$scratch/test/widgets/"
git -C "$ref" show HEAD:packages/flutter/test/widgets/editable_text_test.dart > "$scratch/test/widgets/editable_text_test.dart"
cmp -- "$source_tests/editable_text_test.dart" "$scratch/test/widgets/editable_text_test.dart"
python3 "$audit/extract-flutter-test-font.py" "$ref" "$scratch/FlutterTest-embedded.ttf"
(
    cd "$scratch"
    "$ref/bin/flutter" pub get --offline >pub.log 2>&1
    nice -n 12 "$ref/bin/flutter" test --no-pub --update-goldens --concurrency=1 --reporter expanded --plain-name "default text selection $style style (variant: TargetPlatform.linux)" test/widgets/editable_text_test.dart
)
cd "$root"
export INCULAR_ORIGINAL_SELECTION_CAPTURE_DIR="$scratch" INCULAR_FLUTTER_TEST_FONT_PATH="$scratch/FlutterTest-embedded.ttf"
export INCULAR_WGPU_REQUIRE_GPU=1 WGPU_BACKEND=vulkan INCULAR_ORIGINAL_SELECTION_STYLE="$style"
nice -n 12 cargo rustc --locked --offline -j1 -p incular --no-default-features --features incular-wgpu/vulkan --test flutter350_original_selection_pixels --message-format=json -- --cfg 'feature="vulkan"' > "$scratch/native-build.jsonl"
binary=$(python3 - "$scratch/native-build.jsonl" <<'PY'
import json, sys
for line in open(sys.argv[1]):
    message = json.loads(line)
    if message.get("target", {}).get("name") == "flutter350_original_selection_pixels" and message.get("executable"):
        print(message["executable"])
PY
)
test -n "$binary"
"$binary" --test-threads=1
python3 "$audit/compare-original-selection-pixels.py" "$scratch" "$style"
printf 'Reference and native captures: %s\n' "$scratch"
