#!/usr/bin/env bash
# Exercise the actual Winit Incular web host with DOM wheel events and trusted Control transitions.
set -euo pipefail
if (( $# < 1 )); then
  printf 'Usage: bash run.sh PATH_TO_CHROME [CHROME_ARGUMENT ...]\n' >&2
  exit 2
fi
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
root=$(cd -- "$here/../../../.." && pwd -P)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/incular-browser-trackpad.XXXXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
cd "$root"
cargo build --locked --offline -j1 -p incular-web -p incular-wgpu --features incular-wgpu/webgl --lib --target wasm32-unknown-unknown \
  --message-format=json > "$scratch/artifacts.json"
mapfile -t flags < <(python3 - "$scratch/artifacts.json" <<'PY'
import json
import sys
from pathlib import Path

needed = {
    "incular_config", "incular_core", "incular_runtime",
    "incular_web", "incular_widgets", "serde_json", "wasm_bindgen",
}
libraries = {}
paths = set()
for line in Path(sys.argv[1]).read_text().splitlines():
    item = json.loads(line)
    if item.get("reason") != "compiler-artifact":
        continue
    name = item["target"]["name"]
    for file in map(Path, item["filenames"]):
        if file.suffix in {".rlib", ".rmeta", ".so", ".dll", ".dylib"}:
            paths.add(file.parent)
        if file.suffix == ".rlib" and name in needed:
            libraries[name] = file
for name in sorted(needed):
    print("--extern")
    print(f"{name}={libraries[name]}")
for path in sorted(paths):
    print("-L")
    print(f"dependency={path}")
PY
)
(( ${#flags[@]} >= 14 ))
CARGO_MANIFEST_DIR="$here" CARGO_PKG_NAME=browser_trackpad_probe CARGO_PKG_VERSION=0.1.0 \
rustc --edition 2024 --crate-type cdylib --target wasm32-unknown-unknown \
  -C debuginfo=0 -C opt-level=1 -C link-arg=--strip-debug "${flags[@]}" "$here/viewer.rs" -o "$scratch/raw.wasm"
"${WASM_BINDGEN:-wasm-bindgen}" --target web --out-name browser_trackpad \
  --out-dir "$scratch" "$scratch/raw.wasm"
cp -- "$here/index.html" "$here/run.mjs" "$scratch/"
node "$scratch/run.mjs" "$@"
