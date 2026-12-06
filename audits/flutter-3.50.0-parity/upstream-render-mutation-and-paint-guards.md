# Rendering: paint reentry and mutation boundaries

All eight selected original Flutter registrations passed unchanged.
Four focused native checks passed.

| Original | Native result |
| --- | --- |
| `paint_error_test.dart:17` | Paired mismatch. Reentering the production paint path with the same live retained render ID already active produces a structured Paint recursion report with the constraints, repeated node and actual backtrace. After unwinding, the same tree paints the expected rectangle. Flutter's error console uses different report formatting. |
| `paint_error_test.dart:67` | Paired mismatch. A native retained repaint boundary paints the correct scene without an external compositing-bit call; explicitly updating compositor state leaves those commands unchanged. Native code has no user-settable Flutter compositing-dirty bit and does not throw the Dart assertion. |
| `mutations_test.dart:40` | Paired mismatch. Keyed children move and keep their live render IDs. Flutter reenters the child layout method but skips the actual child layout work on equal constraints; the native Inspector measures actual work and has no Dart-style overridable layout entry. A cross-axis size change reruns both children on both backends. |
| `mutations_test.dart:101` | Paired mismatch. Both reject a layout request on a disposed render object. The focused native test drives the actual layout-dirty method with the retired render ID after reusing its arena slot. The structured invariant panic identifies the exact old generation; the replacement stays clean and receives no layout. A request on the live generation still performs one layout. The native error is an internal retained-identity failure, not Flutter's public disposed-object `FlutterError`. A separate public boundary test covers paint invalidation of a retired element. |
| `mutations_test.dart:123,147,176,196` | Paired mismatches. Flutter rejects synchronous dirtying of the same, sibling, descendant or out-of-band render object. Incular delegates cannot mutate the render hierarchy directly; their public relayout requests schedule the change for a fresh frame. See the mounted comparisons below. |

The disposed-object original and both focused native layout tests passed.

```sh
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
bash "$r" upstream rendering/paint_error_test.dart \
  'reentrant paint error' 'needsCompositingBitsUpdate paint error'
bash "$r" upstream rendering/mutations_test.dart 'moving children' \
  'Throws when illegal mutations are attempted:  on disposed render objects' \
  'Throws when illegal mutations are attempted:  marking itself dirty in performLayout' \
  'Throws when illegal mutations are attempted:  marking a sibling dirty in performLayout' \
  'Throws when illegal mutations are attempted:  marking a descendant dirty in performLayout'
bash "$r" upstream rendering/mutations_test.dart \
  'Throws when illegal mutations are attempted:  marking an out-of-band mutation in performLayout'
cargo test --locked --offline -j1 -p incular-widgets \
  --test flutter350_render_mutation_boundaries -- --test-threads=1
cargo test --locked --offline -j1 -p incular-widgets \
  --lib paint_phase_tests -- --test-threads=1
cargo test --locked --offline -j1 -p incular-widgets \
  --lib layout_builder_invalidation_tests -- --test-threads=1
```


## Actual work when a keyed child moves

The original :40 passed unchanged. An authored pinned companion
counts both layout method entry and actual execution, in addition to
positions and identities. Reordering changes each child's counts from
(1 entry, 1 execution) to (2, 1); a clean frame leaves those counts
unchanged, and increasing row height to 60 changes them to (3, 2).
Each child is still 20 pixels wide.

The native Inspector reads real retained render counters rather than
using builder calls as a proxy for layout. The parent runs once on
the reorder while child render counts stay at one. The next clean
frame does no work. At height 60 child counts advance to two and
both retain the original render ID.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe keyed_child_actual_layout_counts_test.dart
cargo test --locked --offline -j1 -p incular-widgets --features devtools \
  --test flutter350_render_mutation_boundaries --test devtools -- --test-threads=1
```


## Reentry of a dirty picture below a repaint boundary

The unchanged :17 and an authored nested pinned probe both passed.
Flutter reports the reentrant child, then captures the corrected red
picture next to the unchanged blue sibling. The old white picture is
gone and the area beyond both remains clear.

The native test drives the real paint path while the exact dirty render
is already active. Its structured report identifies that render and
includes a backtrace. The next successful paint keeps the same render
identity, produces red alongside the original blue, and never restores
the old white picture. A further clean paint stays corrected. This
compares Flutter's error and pixel recovery with the native paint guard
and recorded commands, not exact Dart console wording.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream rendering/paint_error_test.dart 'reentrant paint error'
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe nested_paint_reentry_recovery_test.dart
cargo test --locked --offline -j1 -p incular-widgets --features devtools --lib paint_phase_tests -- --test-threads=1
```


## Painting without an externally scheduled compositing-bits step

The pinned :67 original asserts that directly painting a boundary with
dirty compositing bits is illegal. Native callers cannot supply those
bits; normal retained painting prepares its own state. The native test
now submits and reads back WGPU pixels both before and after an explicit
compositor update. The actual boundary identity is unchanged, the queued
update is consumed, and all 14,400 pixels are identical: only the
16 × 16 painted rectangle at (20, 20) is opaque. This is an ordering
and interface difference, not Dart error fidelity.

## Layout requests while a delegate is running

The exact four pinned originals reject direct render-object
mutation in the same, sibling, descendant, and unrelated layout
boundary cases. The mounted Incular comparisons use the supported
`LayoutRelayout` delegate signal at the same four boundaries.

The frame that issues the request leaves the existing child at its
original position and schedules a fresh frame. The next frame moves
that same mounted child exactly 12 pixels, once, at unchanged
dimensions. The ancestor in the descendant case legitimately lays
out again because it consumes its child's size; the sibling and
separate layout boundary do not. A subsequent idle frame does not
rerun either delegate or request another frame. All four originals
and all four mounted native tests passed. The different response to
a layout-time request is an architectural mismatch, not a reproduced
Dart assertion or a new native render-object mutation API.

```sh
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_layout_mutation_signals -- --test-threads=1
```
