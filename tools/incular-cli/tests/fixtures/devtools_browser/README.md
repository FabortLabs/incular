# Real browser DevTools transport regression

This manual test uses the actual target agent compiled to WebAssembly and the
actual CLI loopback web server/relay; it substitutes a tiny command pump for a
rendered app. It does not test GPU rendering, mobile simulators or blocking
automation actions. Run from this directory with the matching wasm-bindgen CLI
(0.2.126), the Rust wasm32 target, Python's `websockets` package and Chromium
installed. Use an isolated build directory if desired.

```sh
cp ../../../../../Cargo.lock Cargo.lock
cargo build -j1 --bin relay-server --features server
cargo build -j1 --lib --target wasm32-unknown-unknown
mkdir -p site
cp index.html site/
wasm-bindgen --target web --out-dir site --out-name fixture \
  target/wasm32-unknown-unknown/debug/incular_devtools_browser_fixture.wasm
python run.py target/debug/relay-server site --chrome chromium
```

The fixture checks same-origin credential POST, absence of credentials in
the HTML, foreign origins, discovery PID, authenticated Hello, busy and
takeover, opaque telemetry and strict/local separation, oversized messages,
reload and disconnect cleanup. The script uses a temporary discovery directory
and Chromium profile. The CLI unit tests also check the actual relay's
ordered close and isolation without any browser or renderer.
