#!/usr/bin/env bash
set -euo pipefail
audit=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
root=$(cd -- "$audit/../.." && pwd -P)
ref="$root/.tmp/flutter"
[[ $(git -C "$ref" rev-parse HEAD) == ab2912035e160d9cad6306df307576da6128ebdb ]]
unset SWARMING_TASK_ID
export DART_SUPPRESS_ANALYTICS=1 FLUTTER_SUPPRESS_ANALYTICS=true CI=true
scratch=$(mktemp -d "$root/.tmp/linux-local-image-filter-matrix-XXXXXXXX")
mkdir "$scratch/test"
cp -- "$audit/reference-probes/pubspec.yaml" "$scratch/pubspec.yaml"
git -C "$ref" show HEAD:packages/flutter/test/widgets/image_filter_test.dart > "$scratch/test/image_filter_test.dart"
cmp -- "$ref/packages/flutter/test/widgets/image_filter_test.dart" "$scratch/test/image_filter_test.dart"
(
  cd "$scratch"
  "$ref/bin/flutter" pub get --offline >pub.log 2>&1
  nice -n 12 "$ref/bin/flutter" test --no-pub --update-goldens --concurrency=1 --reporter expanded --name '^Image filter - matrix( with offset)?$' test/image_filter_test.dart
  if [[ -n ${INCULAR_MATRIX_CAPTURE_SOURCE:-} ]]; then
    # Add a separate probe to a copy; the original two registrations above
    # still execute unchanged.
    python3 - <<'PYCODE'
from pathlib import Path

source = Path("test/image_filter_test.dart").read_text()
marker = "  testWidgets('Image filter - matrix',"
assert source.count(marker) == 1
probe = """  testWidgets('Unfiltered source for the matrix image fixtures', (WidgetTester tester) async {
    final key = GlobalKey();
    await tester.pumpWidget(RepaintBoundary(key: key, child: matrixTestHome));
    await expectLater(find.byKey(key), matchesGoldenFile('image_filter_matrix_source.png'));
  });


"""
Path("test/matrix_source_probe_test.dart").write_text(source.replace(marker, probe + marker))
PYCODE
    nice -n 12 "$ref/bin/flutter" test --no-pub --update-goldens --concurrency=1 --reporter expanded --name '^Unfiltered source for the matrix image fixtures$' test/matrix_source_probe_test.dart
    cp -- "$audit/matrix-shared-bitmap-probe.dart" test/matrix_shared_bitmap_test.dart
    nice -n 12 "$ref/bin/flutter" test --no-pub --update-goldens --concurrency=1 --reporter expanded test/matrix_shared_bitmap_test.dart
    python3 -c 'from PIL import Image; import sys; sys.stdout.buffer.write(Image.open("test/image_filter_matrix_source.png").convert("RGBA").tobytes())' > shared_matrix_bitmap.rgba
  fi
)
cd "$root"
export INCULAR_MATRIX_CAPTURE_DIR="$scratch" INCULAR_WGPU_REQUIRE_GPU=1 WGPU_BACKEND=vulkan
export INCULAR_MATRIX_REFERENCE_FONT="$scratch/FlutterTest.ttf"
python3 "$audit/extract-flutter-test-font.py" "$ref" "$INCULAR_MATRIX_REFERENCE_FONT"
nice -n 12 cargo rustc --locked --offline -j1 -p incular --no-default-features --features incular-wgpu/vulkan --test flutter350_matrix_filter_original_pixels --message-format=json -- --cfg 'feature="vulkan"' > "$scratch/native-build.jsonl"
binary=$(python3 - "$scratch/native-build.jsonl" <<'PY'
import json, sys
for line in open(sys.argv[1]):
    message = json.loads(line)
    if message.get("target", {}).get("name") == "flutter350_matrix_filter_original_pixels" and message.get("executable"):
        print(message["executable"])
PY
)
test -n "$binary"
"$binary" --test-threads=1
python3 "$audit/compare-original-matrix-filter-pixels.py" "$scratch"
printf 'Reference PNGs and native captures: %s\n' "$scratch"
