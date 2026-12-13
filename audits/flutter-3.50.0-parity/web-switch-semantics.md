# Web switch state reaches Chromium accessibility

The pinned Flutter engine's checkable projection uses the declared
toggle state for a switch's `aria-checked` value. The retained Incular
node already held both true and false. Its Web projection previously
looked only at the separate checked field, leaving a toggled-only switch
without the attribute.

The native browser fixture reproduced a missing attribute for explicit
off. After the fix, a real WebGPU canvas produced the expected pixel
and the same DOM switch published off, on, unspecified, and off again.
Chromium's computed accessibility tree agreed for both declared values.
A checkbox with an explicit checked value preserved that value even with
an opposing toggle flag; an ordinary command did not acquire
`aria-checked`. This is browser accessibility-tree evidence, not a
physical-device or screen-reader test.

Reproduce with a wasm32 build and a local Chromium supporting WebGPU:

```sh
cargo build --locked --offline -j1 -p incular-web -p incular-wgpu \
  --features incular-wgpu/webgpu --target wasm32-unknown-unknown \
  --example flutter350_switch_semantics
python3 audits/flutter-3.50.0-parity/check-web-switch-semantics.py \
  target/wasm32-unknown-unknown/debug/examples/flutter350_switch_semantics.wasm
```

The browser harness also accepts `--browser`, `--wasm-bindgen` and
`--swiftshader-icd`. This authored comparison does not add an original
Flutter registration.
