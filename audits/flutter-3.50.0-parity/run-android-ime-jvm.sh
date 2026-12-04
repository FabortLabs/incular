#!/usr/bin/env bash
# Compile the real Android shell and run its IME-subscription JVM tests.
# The SDK jar provides API signatures, not an Android device implementation.
set -euo pipefail

if [[ $# -ne 1 || ! -f "$1" ]]; then
    printf 'Usage: %s /path/to/android.jar\n' "$0" >&2
    exit 2
fi

repo=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
kotlin=${KOTLINC:-kotlinc}
java=${JAVA:-java}
main="$repo/crates/incular-android/android/src/main/kotlin/dev/incular"
test="$repo/crates/incular-android/android/src/test/kotlin/dev/incular"

"$kotlin" -jvm-target 17 -classpath "$1" "$main"/*.kt -d "$scratch/android-shell.jar"
"$kotlin" -jvm-target 17 -classpath "$1" \
    "$main/CursorAnchorUpdates.kt" "$main/ExtractedTextUpdates.kt" \
    "$test/CursorAnchorUpdatesTest.kt" "$test/ExtractedTextUpdatesTest.kt" \
    -include-runtime -d "$scratch/tests.jar"
"$java" -classpath "$scratch/tests.jar" dev.incular.CursorAnchorUpdatesTestKt
"$java" -classpath "$scratch/tests.jar" dev.incular.ExtractedTextUpdatesTestKt
printf '%s\n' 'Android Kotlin shell compiled and IME subscription JVM tests passed.'
