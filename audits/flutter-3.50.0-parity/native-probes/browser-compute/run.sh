#!/usr/bin/env bash
# Link a focused Foundation probe and run it in headless Chrome.
set -euo pipefail
if (( $# < 1 )); then
  printf 'Usage: %s PATH_TO_CHROME [CHROME_ARGUMENT ...]\n' "$0" >&2
  exit 2
fi
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
root=$(cd -- "$here/../../../.." && pwd -P)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/incular-browser-compute.XXXXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
cd "$root"
cargo build --locked -j1 -p incular-core --lib --target wasm32-unknown-unknown \
  --message-format=json > "$scratch/artifacts.json"
mapfile -t flags < <(python3 - "$scratch/artifacts.json" <<'PY'
import json
import sys
from pathlib import Path

libs = {}
directories = set()
for line in Path(sys.argv[1]).read_text().splitlines():
    record = json.loads(line)
    if record.get("reason") != "compiler-artifact":
        continue
    for filename in map(Path, record["filenames"]):
        if filename.suffix in {".rlib", ".rmeta", ".so", ".dylib", ".dll"}:
            directories.add(filename.parent)
        if filename.suffix == ".rlib":
            libs[record["target"]["name"]] = filename
for name in ("incular_core", "wasm_bindgen", "wasm_bindgen_futures"):
    print("--extern")
    print(f"{name}={libs[name]}")
for directory in sorted(directories):
    print("-L")
    print(f"dependency={directory}")
PY
)
(( ${#flags[@]} >= 8 ))
CARGO_MANIFEST_DIR="$here" CARGO_PKG_NAME=browser_compute_probe CARGO_PKG_VERSION=0.1.0 \
rustc --edition 2024 --crate-type cdylib --target wasm32-unknown-unknown \
  -C debuginfo=0 -C opt-level=1 "${flags[@]}" \
  "$here/browser_compute.rs" -o "$scratch/raw_browser_compute.wasm"
"${WASM_BINDGEN:-wasm-bindgen}" --target web --out-name browser_compute \
  --out-dir "$scratch" "$scratch/raw_browser_compute.wasm"
cp -- "$here/index.html" "$here/../browser-platform/run.mjs" "$scratch/"
INCULAR_TEST_WASM_MODULE=browser_compute node "$scratch/run.mjs" "$@"
