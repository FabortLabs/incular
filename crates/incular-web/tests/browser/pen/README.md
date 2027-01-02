# Browser pen input regression

This opt-in browser fixture runs the actual web host on WebGL2, using
synthetic PointerEvents in Chromium. It checks fractional DPR coordinates,
pressure/tilt, coalesced samples, eraser identity, button transitions,
focus cancellation and unchanged mouse/touch delivery. It does not claim
physical tablet testing.

Requires the workspace Rust toolchain, wasm32-unknown-unknown, matching
wasm-bindgen CLI, Node.js and Chromium. Run from this directory:

```sh
cargo build -j1 --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir . --out-name browser_pen \
  "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/debug/incular_pen_browser_fixture.wasm"
node run.mjs /path/to/chromium
```

For a headless sandbox that already isolates processes, the script also
accepts Chromium's additional flags after the executable. The local server
binds loopback only, serves the test assets and closes when finished. The
generated files and Chromium test profile are ignored.
