#!/usr/bin/env bash
set -euo pipefail
if (( $# < 1 )); then
  printf 'Usage: bash run.sh PATH_TO_CHROME [CHROME_ARGUMENT ...]\n' >&2
  exit 2
fi
here=$(cd -- "$(dirname -- "$0")" && pwd -P)
root=$(cd -- "$here/../../../.." && pwd -P)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/incular-browser-editor-arrows.XXXXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
cd "$root"
cargo build --locked --offline -j1 -p incular-web --no-default-features --lib --target wasm32-unknown-unknown \
  --message-format=json > "$scratch/artifacts.json"
mapfile -t artifacts < <(python3 - "$scratch/artifacts.json" <<'PY'
import json
import sys
from pathlib import Path

names = ("incular_config", "incular_core", "incular_platform", "incular_runtime", "incular_text", "incular_widgets",
         "wasm_bindgen")
libraries = {}
paths = set()
for line in Path(sys.argv[1]).read_text().splitlines():
    item = json.loads(line)
    if item.get("reason") != "compiler-artifact":
        continue
    for file in map(Path, item["filenames"]):
        if file.suffix in {".rlib", ".rmeta", ".so", ".dll", ".dylib"}:
            paths.add(file.parent)
        if file.suffix == ".rlib" and item["target"]["name"] in names:
            libraries[item["target"]["name"]] = file
for name in names:
    print(f"--extern\n{name}={libraries[name]}")
for path in sorted(paths):
    print(f"-L\ndependency={path}")
PY
)
(( ${#artifacts[@]} >= 14 ))
INCULAR_FLUTTER_AHEM_PATH="${INCULAR_FLUTTER_AHEM_PATH:-$root/.tmp/flutter/packages/flutter_tools/static/Ahem.ttf}" \
CARGO_MANIFEST_DIR="$here" CARGO_PKG_NAME=browser_editor_arrows_probe CARGO_PKG_VERSION=0.1.0 \
  rustc --edition 2024 --crate-type cdylib --target wasm32-unknown-unknown \
  -C debuginfo=0 -C opt-level=1 "${artifacts[@]}" "$here/probe.rs" -o "$scratch/raw.wasm"
"${WASM_BINDGEN:-wasm-bindgen}" --target web --out-name browser_editor_arrows \
  --out-dir "$scratch" "$scratch/raw.wasm"
fixture=index.html
if [[ ${INCULAR_WEB_EDITOR_CHARACTER_ACTION_PROBE:-0} == 1 ]]; then
  fixture=character-action.html
elif [[ ${INCULAR_WEB_EDITOR_DELEGATION_PROBE:-0} == 1 ]]; then
  fixture=delegation.html
fi
cp -- "$here/$fixture" "$scratch/index.html"
cp -- "$here/../browser-platform/run.mjs" "$scratch/"
INCULAR_TEST_WASM_MODULE=browser_editor_arrows node "$scratch/run.mjs" "$@"
