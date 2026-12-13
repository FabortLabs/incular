#!/usr/bin/env bash
# Exercise Incular's mounted WebAssembly editor with actual spelling results.
set -euo pipefail
if (( $# < 1 )); then
  printf 'Usage: %s PATH_TO_CHROME [CHROME_ARGUMENT ...]\n' "$0" >&2
  exit 2
fi
here=$(cd -- "$(dirname -- "$0")" && pwd -P)
root=$(cd -- "$here/../../../.." && pwd -P)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/incular-browser-spell-toolbar.XXXXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
cd "$root"

if ! cargo build --locked --offline -j1 -p incular-web --no-default-features \
  --lib --target wasm32-unknown-unknown --message-format=json > "$scratch/artifacts.json"; then
  python3 - "$scratch/artifacts.json" <<'PYDIAGNOSTICS'
import json
import sys
from pathlib import Path

for line in Path(sys.argv[1]).read_text().splitlines():
    item = json.loads(line)
    if item.get("reason") == "compiler-message":
        print(item["message"].get("rendered") or item["message"]["message"], file=sys.stderr)
PYDIAGNOSTICS
  exit 1
fi
mapfile -t artifacts < <(python3 - "$scratch/artifacts.json" <<'PY'
import json
import sys
from pathlib import Path

names = ("incular_config", "incular_core", "incular_runtime", "incular_text", "incular_widgets", "wasm_bindgen")
libraries = {}
paths = set()
for line in Path(sys.argv[1]).read_text().splitlines():
    item = json.loads(line)
    if item.get("reason") != "compiler-artifact":
        continue
    for filename in map(Path, item["filenames"]):
        if filename.suffix in {".rlib", ".rmeta", ".so", ".dll", ".dylib"}:
            paths.add(filename.parent)
        if filename.suffix == ".rlib" and item["target"]["name"] in names:
            libraries[item["target"]["name"]] = filename
for name in names:
    print(f"--extern\n{name}={libraries[name]}")
for path in sorted(paths):
    print(f"-L\ndependency={path}")
PY
)
(( ${#artifacts[@]} >= 12 ))
CARGO_MANIFEST_DIR="$here" CARGO_PKG_NAME=browser_spell_toolbar_probe CARGO_PKG_VERSION=0.1.0 \
  rustc --edition 2024 --crate-type cdylib --target wasm32-unknown-unknown \
  -C debuginfo=0 -C opt-level=1 "${artifacts[@]}" "$here/probe.rs" -o "$scratch/raw.wasm"
"${WASM_BINDGEN:-wasm-bindgen}" --target web --out-name browser_spell_toolbar \
  --out-dir "$scratch" "$scratch/raw.wasm"
cp -- "$here/index.html" "$here/../browser-platform/run.mjs" "$scratch/"
INCULAR_TEST_WASM_MODULE=browser_spell_toolbar node "$scratch/run.mjs" "$@"
