#!/usr/bin/env bash
set -euo pipefail

audit=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
root=$(cd -- "$audit/../.." && pwd -P)
flutter="$root/.tmp/flutter"
[[ $(git -C "$flutter" rev-parse HEAD) == ab2912035e160d9cad6306df307576da6128ebdb ]]
unset SWARMING_TASK_ID
export DART_SUPPRESS_ANALYTICS=1 FLUTTER_SUPPRESS_ANALYTICS=true CI=true
capture=${INCULAR_TEXT_CAPTURE_DIR:-$(mktemp -d "$root/.tmp/linux-local-text-goldens-XXXXXXXX")}
mkdir -p "$capture/test"
python3 "$audit/extract-flutter-test-font.py" "$flutter" "$capture/FlutterTest-embedded.ttf"
cp -- "$audit/reference-probes/pubspec.yaml" "$capture/pubspec.yaml"
for file in text_golden_test.dart checkbox_tester.dart editable_text_tester.dart; do
  git -C "$flutter" show "HEAD:packages/flutter/test/widgets/$file" > "$capture/test/$file"
  cmp -- "$flutter/packages/flutter/test/widgets/$file" "$capture/test/$file"
done
if [[ ${INCULAR_TEXT_REUSE_REFERENCE:-0} != 1 ]]; then
  (
    cd "$capture"
    "$flutter/bin/flutter" pub get --offline >pub.log 2>&1
    nice -n 12 "$flutter/bin/flutter" test --no-pub --update-goldens --concurrency=1 \
      --reporter expanded --name '^(Centered text|Text Background|Text Foreground|Text Fade|Text TextHeightBehavior|Decoration thickness|Default Strut text|Strut text (1|2|rich|font fallback|rich forceStrutHeight))$' test/text_golden_test.dart
  )
fi
cd "$root"
export INCULAR_TEXT_CAPTURE_DIR="$capture" INCULAR_WGPU_REQUIRE_GPU=1
export WGPU_BACKEND=gl EGL_PLATFORM=surfaceless LIBGL_ALWAYS_SOFTWARE=1 LP_NUM_THREADS=1
export XDG_RUNTIME_DIR="$capture/xdg-runtime"
install -d -m 700 "$XDG_RUNTIME_DIR"
nice -n 12 cargo test --locked --offline -j1 -p incular --no-default-features --features gl \
  --test flutter350_original_text_pixels -- --test-threads=1
python3 - "$capture" <<'PY'
from pathlib import Path
import sys

from PIL import Image

root = Path(sys.argv[1])
for scene in ('Centered', 'Centered.wrap', 'Background', 'StrutDefault', 'Strut.1',
              'Strut.2', 'Strut.3', 'Strut.4', 'StrutForce.1', 'Fade', 'TextHeightBehavior.1',
              'Decoration.1', 'DecorationThickness.1',
              'Foreground.gradient', 'Foreground.stroke', 'Foreground.stroke_and_gradient'):
    expected = Image.open(root / 'test' / f'text_golden.{scene}.png').convert('RGBA')
    expected_size = {
        'Strut.3': (200, 150),
        'Fade': (800, 600),
        'TextHeightBehavior.1': (200, 600),
        'Decoration.1': (300, 100),
        'DecorationThickness.1': (300, 100),
    }.get(scene, (200, 100))
    if scene.startswith('Foreground'):
        expected_size = (70, 14)
    assert expected.size == expected_size, (scene, expected.size)
    actual = (root / f'incular.{scene}.rgba').read_bytes()
    expected_bytes = expected.tobytes()
    assert len(actual) == len(expected_bytes)
    Image.frombytes('RGBA', expected.size, actual).save(root / f'incular.{scene}.png')
    diffs = []
    for p in range(0, len(actual), 4):
        diffs.append(max(abs(x - y) for x, y in zip(expected_bytes[p:p+4], actual[p:p+4])))
    if scene == 'Foreground.gradient':
        assert max(diffs) <= 1, 'gradient fill must stay within one channel byte'
    print(f'{scene}: {diffs.count(0)}/{len(diffs)} exact; '
          f'{sum(d > 1 for d in diffs)} over one byte; '
          f'peak error {max(diffs)}; total error {sum(diffs)}')
print(f'Reference PNGs and wgpu captures: {root}')
PY
