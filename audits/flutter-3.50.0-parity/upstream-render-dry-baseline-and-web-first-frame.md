# Rendering: dry baseline guards and web first-frame notification

The four pinned dry-baseline originals and eleven focused native
retained-baseline tests passed. The original browser-only first-frame
test passed in real headless Chrome using the pinned Flutter checkout.

| Original | Native result |
| --- | --- |
| `cached_intrinsics_test.dart:208` | Paired difference. Native shaping cannot dry-measure an application LayoutBuilder. It returns no dry baseline both before any layout and after valid wet layout, never invokes the builder speculatively, and never returns the stale 20 px wet metric. Flutter's user-defined RenderBox reports an assertion instead. |
| `:238` | Paired difference. Native tests verify matched dry and actual geometry for supported text and shifted wrappers across different constraints. They do not inject two inconsistent Dart callbacks or reproduce Flutter's mismatch exception. |
| `:261` | Paired difference. The checked fixture below refuses stale geometry; Incular does not expose a RenderBox dry-baseline override that can imperatively access a stale raw size. |
| `:278` | Paired difference. Unavailable dry geometry is stable and does not prevent a later real frame or erase its actual baseline. The native path does not have Dart's debug flag or its mismatch-reporting callback. |
| `aligning_shifted_box_baseline_test.dart:13` | Scope-excluded. The original composes Material DropdownButtonFormField and AlertDialog. The generic shifted-box and Wrap behavior is tested separately without Material. |
| `first_frame_test.dart:16` | Paired difference. The pinned Chrome harness received Flutter's `first-frame` method on `flutter/service_worker`. Real browser Incular now emits the corresponding window event after the first settled WebGPU render, without emulating the private service-worker wire. |

The browser wire and four dry baseline cases are documented differences.

```sh
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
bash "$r" upstream rendering/cached_intrinsics_test.dart \
  'Dry baseline Asserts when a RenderBox cannot compute dry baseline' \
  'Dry baseline Catches inconsistencies between computeDryBaseline and computeDistanceToActualBaseline' \
  'Dry baseline Accessing RenderBox.size in computeDryBaseline is not allowed' \
  'Dry baseline debug baseline checks do not freak out when debugCannotComputeDryLayout is called'
CHROME_EXECUTABLE=/path/to/chrome bash "$r" web-render-first-frame rendering/first_frame_test.dart \
  'Flutter dispatches first frame event on the web only'
cargo test --locked --offline -j1 -p incular-widgets \
  --test flutter350_layoutbuilder_baseline_parity -- --test-threads=1
```

## Checked dry baseline and stale layout geometry

Incular's checked query now distinguishes a supported box that has no
baseline from an application LayoutBuilder whose baseline is unavailable
until real layout. The latter reports an error even after a successful wet
layout. A mounted stateful measurement fixture records exactly two actual
layout calls, at 200×200 and 10×10. Opposite-size dry queries return no
metric, never call the application builder, and leave the current layout
size and baseline (100 and then 5) unchanged.

This closes the four dry-baseline comparisons as contract differences,
not identical debug behaviors. Flutter permits independent imperative
RenderBox callbacks, records debug errors for invalid raw-size access or
inconsistent results, and optionally suppresses the consistency check
during a known-unavailable probe. Incular exposes a checked built-in query
without invoking that category of callback. The five exact Flutter dry
test registrations and sixteen focused native measurement tests passed.

## Browser first-frame readiness after WebGPU submission

The pinned framework registration at :16 passed again in Chrome. This
observes the private framework message; the pinned web engine handles it
by waiting for the first frame's render work, then dispatching
`flutter-first-frame` from a requestAnimationFrame callback on `window`.
The engine source also releases a first frame with no requested scene;
it waits for pending renders and counts terminal render failures as
settled.

Incular emits the same DOM event from its browser adapter after the
primary canvas host reports a settled submission or terminal error.
A deferred initial scene or retryable surface skip does not trigger it,
and later rendered frames do not emit it again. Native hosts never
dispatch the browser event. Incular does not synthesize the private
framework message or implement the engine's no-scene completion rule.

The [browser probe](check-web-first-frame.py) runs the real hosted widget
on Chromium's wgpu WebGPU backend. It intercepts the actual GPU command
buffer submitted to a texture from the canvas, not a string declaration
or simple texture acquisition. While the runtime gate is held, neither
the canvas submission nor the event occurs. Once released, the first
submission comes before the event on a later animation callback. A
second real repaint submits again and produces no second event. The
same browser fixture without the change submits to the canvas but never
dispatches readiness. The probe also awaits the queue's work and samples
the browser image: the first and second draws show exact RGB values
(230, 0, 20) and (0, 30, 220). This verifies the Incular fixture's
presentation, not a Flutter/native full pixel golden or fault injection.

The default headless software flags initially acquired a canvas texture
and submitted a buffer, but Chrome destroyed the device before work
completed. An independent WebGPU page without Rust reproduced the same
device failure and a white canvas. Using the Chrome for Testing
SwiftShader ICD with Vulkan compositing resolved the control and the
Incular browser fixture. The Linux flags follow the [Chrome headless
WebGPU guidance](https://developer.chrome.com/blog/supercharge-web-ai-testing);
the fixture still uses Incular's wgpu WebGPU backend, with SwiftShader
as the WebGPU adapter.

```sh
CARGO_PROFILE_DEV_DEBUG=0 cargo build --locked -j1 \
  --target wasm32-unknown-unknown -p incular-web -p incular-wgpu \
  --no-default-features --features incular-wgpu/webgpu \
  --example flutter350_first_frame
python3 audits/flutter-3.50.0-parity/check-web-first-frame.py \
  target/wasm32-unknown-unknown/debug/examples/flutter350_first_frame.wasm \
  --browser /path/to/chrome-headless-shell \
  --swiftshader-icd /path/to/vk_swiftshader_icd.json
```
