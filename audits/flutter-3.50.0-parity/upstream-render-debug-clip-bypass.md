# Retained clip diagnostics

The pinned Flutter `foundation/service_extensions_test.dart:1088` focused
test passes: the flag defaults false, changes request a frame and reads
do not. The focused runner leaves the selected callback and assertions
unchanged. Flutter's clip layers skip their scene operation while this
flag is enabled; clip calls inside the recorded Picture still apply.

The authored Flutter pixel probe verifies the default, bypass, and restored
states of retained rectangle, rounded rectangle, rounded superellipse and
path clips under an opacity of 128. The native software Vulkan readback
covers the same distinction, with an additional oval and a second oval
whose bounds equal the entire source. The latter still changes the retained
opacity source generation when bypassed, and its corner pixels become
visible before being clipped again. The first run exposed an isolated
effect capturing the old clip bounds even when its clip command had
disappeared. Both bounds and the source generation now follow the flag.

The runtime test verifies independent runtimes, no additional layout or
widget repaint, stable hit testing for the mounted clipped render box, and
no new frame when writing the same value. Release builds keep normal
clipping. This is partial parity with the original extension because the
typed, runtime-local check is not Dart VM transport or a process-global flag.

```sh
bash audits/flutter-3.50.0-parity/run-service-extension-reference-linux.sh \
  'Service extensions - debugDisableClipLayers'
bash audits/flutter-3.50.0-parity/run-reference-linux.sh \
  probe debug_clip_layer_pixels_test.dart
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_debug_clip_bypass --test flutter350_debug_opacity -- --test-threads=1
INCULAR_WGPU_REQUIRE_GPU=1 cargo test --locked --offline -j1 -p incular-wgpu \
  --features vulkan --test flutter350_debug_clip_bypass -- --test-threads=1
```
