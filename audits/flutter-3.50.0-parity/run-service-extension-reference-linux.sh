#!/usr/bin/env bash
set -euo pipefail

(( $# >= 1 && $# <= 5 )) || {
  printf 'Choose one to five exact "Service extensions - NAME" test names.\n' >&2
  exit 2
}
audit=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
root=$(cd -- "$audit/../.." && pwd -P)
flutter_root="$root/.tmp/flutter"
revision=ab2912035e160d9cad6306df307576da6128ebdb
[[ $(git -C "$flutter_root" rev-parse HEAD) == "$revision" ]] || {
  printf 'Expected pinned Flutter checkout %s\n' "$revision" >&2
  exit 1
}
source_fixture="$flutter_root/packages/flutter/test/foundation/service_extensions_test.dart"
mkdir -p "$root/.tmp/flutter350-full-audit"
scratch=$(mktemp -d "$root/.tmp/flutter350-full-audit/linux-service-extensions-XXXXXXXX")
mkdir "$scratch/test"

pattern=$(python3 - "$source_fixture" "$scratch/test/service_extensions_test.dart" "$@" <<'PY'
from pathlib import Path
import re
import sys

source, destination, *names = sys.argv[1:]
if len(set(names)) != len(names) or any(
    not name.startswith("Service extensions - ") for name in names
):
    raise SystemExit("Give distinct exact service-extension test names.")

text = Path(source).read_text(encoding="utf-8")
for name in names:
    if text.count(f"test('{name}',") != 1:
        raise SystemExit(f"Could not identify a unique registration: {name}")
old = "expect(testedExtensions, hasLength(serviceExtensionCount));"
if text.count(old) != 1:
    raise SystemExit("The pinned suite completeness assertion changed.")
# Three extensions are marked covered by setup/teardown independently of
# selection. Keep the check on the total number registered by the binding.
new = f"expect(testedExtensions, hasLength({len(names)} + 3));"
Path(destination).write_text(text.replace(old, new), encoding="utf-8")
print("^(?:" + "|".join(map(re.escape, names)) + ")$")
PY
)
cat > "$scratch/pubspec.yaml" <<'YAML'
name: incular_service_extension_reference_probe
publish_to: none
environment:
  sdk: ^3.13.0-0
dependencies:
  flutter:
    sdk: flutter
dev_dependencies:
  flutter_test:
    sdk: flutter
YAML
printf 'Pinned service extension reference run: %s\n' "$scratch"
cd "$scratch"
export CI=true FLUTTER_SUPPRESS_ANALYTICS=true
flutter="$flutter_root/bin/flutter"
"$flutter" pub get --offline > pub.log 2>&1 || { cat pub.log >&2; exit 1; }
"$flutter" test --no-pub --concurrency=1 --reporter expanded --name "$pattern" \
  test/service_extensions_test.dart 2>&1 | tee result.log
python3 - "$@" <<'PY'
from collections import Counter
from pathlib import Path
import re
import sys

reports = (
    re.fullmatch(r"\d+:\d+ \+\d+: (Service extensions - .+)", line)
    for line in Path("result.log").read_text(encoding="utf-8").splitlines()
)
assert Counter(m[1] for m in reports if m) == Counter(sys.argv[1:])
PY
rm -rf -- "$scratch/build"
