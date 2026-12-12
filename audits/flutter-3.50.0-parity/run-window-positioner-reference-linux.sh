#!/usr/bin/env bash
# One focused geometry test file. Its dynamic anchor registration runs all
# 81 parent/child combinations, so individual exact-name filtering hides work.
set -euo pipefail
audit=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
root=$(cd -- "$audit/../.." && pwd -P)
flutter="$root/.tmp/flutter"
revision=ab2912035e160d9cad6306df307576da6128ebdb
[[ $(git -C "$flutter" rev-parse HEAD) == "$revision" ]] || {
  printf 'Expected pinned Flutter checkout %s\n' "$revision" >&2
  exit 1
}
scratch_root="$root/.tmp/flutter350-full-audit"
mkdir -p "$scratch_root"
scratch=$(mktemp -d "$scratch_root/linux-window-positioner-XXXXXXXX")
cat > "$scratch/pubspec.yaml" <<YAML
name: incular_window_positioner_reference
publish_to: none
environment:
  sdk: ^3.13.0-0
dependencies:
  flutter:
    sdk: flutter
dev_dependencies:
  flutter_test:
    sdk: flutter
  flutter_goldens:
    path: "$flutter/packages/flutter_goldens"
YAML
printf 'Pinned focused file: %s\n' "$scratch"
cd "$scratch"
export CI=true FLUTTER_SUPPRESS_ANALYTICS=true
"$flutter/bin/flutter" pub get --offline
"$flutter/bin/flutter" test --no-pub --concurrency=1 --reporter expanded \
  "$flutter/packages/flutter/test/widgets/window_positioner_test.dart" | tee result.log
python3 - result.log <<'PY'
import re
import sys
from pathlib import Path

log = Path(sys.argv[1]).read_text(encoding="utf-8")
matrix = set(re.findall(r"^\d+:\d+ \+\d+: WindowPlacementTest Can attach by every anchor given no constraint adjustment (parent: .+)$", log, re.M))
if len(matrix) != 81 or not re.search(r"^\d+:\d+ \+100: All tests passed!$", log, re.M):
    raise SystemExit("Expected 100 original examples, including all 81 anchor pairs.")
PY
