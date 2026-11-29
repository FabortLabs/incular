#!/usr/bin/env bash
set -euo pipefail
audit=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
root=$(cd -- "$audit/../.." && pwd -P)
unset SWARMING_TASK_ID
export DART_SUPPRESS_ANALYTICS=1 FLUTTER_SUPPRESS_ANALYTICS=true CI=true
ref="$root/.tmp/flutter"
[[ $(git -C "$ref" rev-parse HEAD) == ab2912035e160d9cad6306df307576da6128ebdb ]]
mkdir -p -- "$root/.tmp/flutter350-full-audit"
scratch=$(mktemp -d "$root/.tmp/flutter350-full-audit/linux-local-shape-border-gold-XXXXXXXX")
mkdir "$scratch/test"
cp -- "$audit/reference-probes/pubspec.yaml" "$scratch/pubspec.yaml"
for file in continuous_rectangle_border_test.dart rounded_superellipse_border_test.dart common_matchers.dart; do
  fixture="$ref/packages/flutter/test/painting/$file"
  git -C "$ref" show "HEAD:packages/flutter/test/painting/$file" > "$scratch/test/$file"
  cmp -- "$fixture" "$scratch/test/$file"
done
echo "Local original goldens: $scratch"
cd -- "$scratch"
flutter="$ref/bin/flutter"
"$flutter" pub get --offline >pub.log 2>&1
nice -n 12 "$flutter" test --no-pub --update-goldens --concurrency=1 --reporter expanded --name '^Golden test ' test/continuous_rectangle_border_test.dart
nice -n 12 "$flutter" test --no-pub --update-goldens --concurrency=1 --reporter expanded --name '^RoundedSuperellipseBorder looks correct for ' test/rounded_superellipse_border_test.dart
python3 "$audit/check-original-shape-border-pixels.py" "$scratch/test" "$audit/reference-probes/fixtures" "$@"
