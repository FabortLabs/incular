# Image constructors and logical cache dimensions

The unchanged widget registrations at `widgets/image_test.dart:2909,
2925, 2941, 2953` passed. They check the logical cache size flag reaches
Flutter's resize provider from the network, asset, memory, and file
constructors.

Native tests mount the corresponding public conveniences under a DPR of
2 and actually decode the same 50 × 50 PNG. An absent or false flag
produces a 12 × 15 texture; a true flag makes the requested size logical
and produces a 24 × 30 texture. Switching back restores the physical
size. Every form paints at the same 75 × 60 widget size. In addition, the
network case verifies two distinct cache variants rather than a refetch
on each reconfiguration. It uses the application's shared HTTP loader
and a deterministic test HTTP response, not the public Internet. The
asset case resolves the PNG through the selected asset bundle and the
file case reads it through the filesystem provider.

## Native and web file availability

The unchanged registration at `widgets/image_test.dart:2893` passes
on pinned Flutter Linux and in Chromium. On native Rust, constructing the
descriptor does not touch the file, so a nonexistent path is accepted;
the neighboring real-file case still mounts and decodes. In actual Rust
WebAssembly loaded by Chromium, the same constructor immediately rejects
the path. The panic hook verifies the cause, and the fixture fails if the
constructor returns normally or WebAssembly merely fails to load.

This is a paired difference: Flutter raises a Dart assertion recommending
assets or network sources; Incular traps with a Rust panic recommending
assets or a browser-compatible provider. No browser renderer or download
is needed to check this constructor behavior.

```sh
CHROME_EXECUTABLE="$CHROME" bash audits/flutter-3.50.0-parity/run-reference-linux.sh \
  web-image widgets/image_test.dart 'Image.file throws a non-implemented error on web'
cargo build --locked -j1 --target wasm32-unknown-unknown -p incular-web \
  --no-default-features --example flutter350_image_file_availability
CI=true python audits/flutter-3.50.0-parity/check-web-image-file.py \
  target/wasm32-unknown-unknown/debug/examples/flutter350_image_file_availability.wasm \
  --browser "$CHROME" --wasm-bindgen "$WASM_BINDGEN"
```

The native HTTP-loader convenience constructor is target gated to match its
native-only argument types. The web library now builds, and the linked
WebAssembly browser-history probe runs in Chromium. This does not claim
that native HTTP loading provides Flutter's web image transport.
