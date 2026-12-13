#!/usr/bin/env bash
set -euo pipefail
audit=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
root=$(cd -- "$audit/../.." && pwd -P)
ref="$root/.tmp/flutter"
[[ $(git -C "$ref" rev-parse HEAD) == ab2912035e160d9cad6306df307576da6128ebdb ]]
export DART_SUPPRESS_ANALYTICS=1 FLUTTER_SUPPRESS_ANALYTICS=true CI=true
scratch=$(mktemp -d "$root/.tmp/editor-raw-transcript-XXXXXXXX")
mkdir -p "$scratch/test/widgets"
cp "$audit/reference-probes/pubspec.yaml" "$scratch/pubspec.yaml"
source_tests="$ref/packages/flutter/test/widgets"
cp -- "$source_tests/"{clipboard_utils,editable_text_tester,editable_text_utils,live_text_utils,semantics_tester,editable_text_test}.dart "$scratch/test/widgets/"
cp "$audit/reference-probes/support/capture_editable_raw.dart" "$scratch/test/widgets/"
python3 - "$scratch/test/widgets/editable_text_test.dart" <<'PY'
from pathlib import Path
import sys
p = Path(sys.argv[1])
t = p.read_text()
marker = "import 'editable_text_tester.dart';"
assert t.count(marker) == 1
t = t.replace(marker, "import 'capture_editable_raw.dart';\n" + marker)
start = t.index('  Future<void> testTextEditing(')
end = t.index("    'keyboard text selection works (RawKeyEvent)'", start)
section = t[start:end]
start_body = '    final targetPlatformString = targetPlatform.toString();'
assert section.count(start_body) == 1
section = section.replace(start_body, '''    final capture = EditableRawCapture(controller, targetPlatform, debugKeyEventSimulatorTransitModeOverride);
    addTearDown(capture.close);
''' + start_body)
assert section.count('await sendKeys(') >= 30
section = section.replace('await sendKeys(', 'await capture.send(')
p.write_text(t[:start] + section + t[end:])
PY
(
    cd "$scratch"
    "$ref/bin/flutter" pub get --offline >pub.log 2>&1
    nice -n 12 "$ref/bin/flutter" test --no-pub --concurrency=1 --reporter expanded \
      --name '^keyboard text selection works \((RawKeyEvent|ui\.KeyData then RawKeyEvent)\) \(variant: TargetPlatform\.' test/widgets/editable_text_test.dart
)
printf 'Editable raw transcripts: %s\n' "$scratch"
