# Real browser mouse-look regression

Opt-in test of the actual Incular WASM/WebGL2 host on Chromium. A trusted
CDP click acquires the document's real Pointer Lock; synthetic PointerEvents
with measured deltas assert delivery while locked. The test also checks
non-gesture rejection, a real denied lock in a sandboxed iframe, touch/mouse
routing, external and explicit unlock, Escape, focus loss, re-lock, foreign
DOM lock isolation, last-window close, and delayed native grant after cancel/close. No physical mouse benchmark.

Requires the workspace toolchain, wasm32-unknown-unknown, matching
wasm-bindgen CLI, Node.js and Chromium. Run from this directory:

```sh
cargo build -j1 --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir . --out-name mouse_look \
  "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/debug/incular_mouse_look_browser_fixture.wasm"
node run.mjs /path/to/chromium
```

The fixture serves only test assets from a loopback HTTP server; generated
bindings, WASM and the headless browser profile are not committed.
