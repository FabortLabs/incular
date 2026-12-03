#!/usr/bin/env bash
# Link the mounted Incular runtime and verify browser selection in Chrome.
set -euo pipefail
if (( $# < 1 )); then
  printf 'Usage: bash run.sh PATH_TO_CHROME [CHROME_ARGUMENT ...]\n' >&2
  exit 2
fi
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
root=$(cd -- "$here/../../../.." && pwd -P)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/incular-browser-selectable-region.XXXXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
cd "$root"
cargo build --locked --offline -j1 -p incular-runtime --lib --target wasm32-unknown-unknown \
  --message-format=json > "$scratch/artifacts.json"
mapfile -t artifacts < <(python3 - "$scratch/artifacts.json" <<'PY'
import json
import sys
from pathlib import Path

names = ["incular_config", "incular_core", "incular_navigation", "incular_platform", "incular_rendering", "incular_runtime", "incular_text", "incular_widgets", "js_sys", "wasm_bindgen", "wasm_bindgen_futures", "web_sys"]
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
    print(f"{name}={libraries[name]}")
print(*sorted(paths), sep="\n")
PY
)
(( ${#artifacts[@]} >= 13 ))
args=()
for library in "${artifacts[@]:0:12}"; do args+=(--extern "$library"); done
for directory in "${artifacts[@]:12}"; do args+=(-L "dependency=$directory"); done
CARGO_MANIFEST_DIR="$here" CARGO_PKG_NAME=browser_selectable_region_probe CARGO_PKG_VERSION=0.1.0 \
  rustc --edition 2024 --crate-type cdylib --target wasm32-unknown-unknown \
  -C debuginfo=0 -C opt-level=1 "${args[@]}" \
  "$here/browser_selectable_region.rs" -o "$scratch/raw.wasm"
"${WASM_BINDGEN:-wasm-bindgen}" --target web --out-name browser_selectable_region \
  --out-dir "$scratch" "$scratch/raw.wasm"
cp -- "$here/index.html" "$here/../browser-platform/run.mjs" "$scratch/"
INCULAR_TEST_WASM_MODULE=browser_selectable_region node "$scratch/run.mjs" "$@"
