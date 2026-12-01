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
| `first_frame_test.dart:16` | Reference only. The pinned Chrome harness received Flutter's `first-frame` method on `flutter/service_worker`. Incular has no such Flutter service-worker wire channel; its native frame gate is a different interface. |

The browser wire case remains unpaired; the four dry baseline cases are documented differences.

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
