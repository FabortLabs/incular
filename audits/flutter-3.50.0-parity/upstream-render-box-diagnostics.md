# Rendering boxes: sizing, hit-test and baseline diagnostics

Ten unchanged pinned Flutter registrations passed. Six mounted native
fixtures, ten existing actual/dry baseline fixtures and the targeted
compile-fail check passed.

| Original | Native result |
| --- | --- |
| `box_test.dart:111` and `:1298`, missing layout/size | Partial. A default layout delegate supplies the measured parent size and places its child normally. A custom size function without a return value is rejected at compile time. Flutter's mutable missing-size object and its error console do not exist in this API. |
| `:139`, invalid paint parent-data | Reference only. A mutable Flutter child can be assigned a wrong parent-data subtype. Incular's retained placements don't expose such a setter, so a valid Rust transform wouldn't test the same failure. |
| `:194`, illicit size mutation/adoption | Reference only. No raw render-object size setter or native equivalent of Dart's debug size provenance. |
| `:274`, invalid size access during dry layout | Reference only. The retained query and typed layout delegates aren't a Dart RenderBox dry callback with access to a mutable child size. |
| `:300`, actual-baseline child size | Paired diagnostic difference. Both render pipelines read measured padding while resolving a baseline. The native control also checks the child size and the retained text baseline through a live padding change. |
| `:733`, unconstrained box diagnostics | Partial. A childless centered constraints transform exposes its real render configuration and pending layout/paint flags before layout, and resolves to zero size under loose constraints. This is typed mounted information, not Flutter's detached RenderBox text. |
| `:1199`, invalid hit tests | Partial. The checked native hit test reports the matching never-laid-out summary and hint; a valid zero-size layout and an ordinary miss still return no target. A real 100×100 layout hits at (99, 99) but not at (100, 100). The second Flutter case fakes an impossible missing size after successful layout; Incular does not expose that override. |
| `:1329`, baseline recovery after error | Paired diagnostic difference. Both recover from a real layout-time failure; see the mounted retry below. The native lifecycle has no Dart `debugDoingBaseline` flag. |
| `size_test.dart:13` | Paired difference. The original's body lays out a 100×100 constrained box under loose constraints. Native gives the same dimensions but does not use Flutter's private `_DebugSize` type. The mounted Stack follow-up is below. |

The original partial comparisons carried no paired credit; the focused follow-ups below supersede the relevant dispositions.

```sh
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
bash "$r" upstream rendering/box_test.dart \
  'hit testing error message' 'Does not throw when accessing child size from computeDistanceToActualBaseline' \
  'debugDoingBaseline flag is cleared after exception' 'Invalid size access error message' \
  'UnconstrainedBox.toStringDeep returns useful information'
bash "$r" upstream rendering/box_test.dart \
  'performLayout error message' 'applyPaintTransform error message' 'Set size error messages' \
  'Error message when size has not been set in RenderBox performLayout should be well versed'
bash "$r" upstream rendering/size_test.dart 'Stack can layout with top, right, bottom, left 0.0'
cargo test --locked --offline -j1 -p incular-widgets \
  --test flutter350_render_box_diagnostics --test flutter350_layoutbuilder_baseline_parity \
  -- --test-threads=1
cargo test --locked --offline -j1 -p incular-widgets \
  --doc 'custom_layout::SingleChildLayoutDelegate::get_size' -- --test-threads=1
```

## Inspecting a cold constraints transform

The unchanged :733 original passed. Native DevTools now reports
the actual center alignment and explicit LTR direction before the
first layout, without presenting zero placeholders as measured
bounds. The childless render is pending both layout and paint.

In the authored follow-up both engines keep the same parent render
when switching to RTL top-start alignment and adding a 20 × 30 child.
Under tight 80 × 60 bounds, the child is at (60, 0), and native
DevTools reads the updated declared alignment and direction. This
is a paired diagnostic difference: Flutter prints a detached render
object's deep dump while Incular exposes typed data for a mounted
one. Both pinned cases and 38 focused native checks passed.

## Retrying an actual baseline after a layout error

The unchanged :1329 original passed. Flutter catches a throw from an
overridable baseline method, then lays out a valid root. In the authored
mounted probe `baseline_layout_retry_test.dart`, a 20 × 10 child is at
local y=10 for baseline 20. Resizing the baseline target to 26 throws
during layout; after the override recovers, the same render objects
place the child at y=16, not the cached y=10.

Incular rejects an invalid replacement layout with a typed constraints
error. The last valid baseline and text geometry remain readable and
the same mounted render objects recover to baseline 26, moving the
text exactly 6 px without changing its size. A separate native case
covers failure before the first successful layout. The failure
mechanisms differ: this does not assert equivalence with Flutter's
debug flag or its overridable render callback. Both pinned cases and
20 focused native checks passed.


## Four zero insets at the hit boundary

The pinned :13 original passed unchanged. Its body measures a
100 × 100 constrained box and checks Flutter's debug-only size type;
despite the name, it does not actually mount a Stack. The authored
follow-up mounts a Stack with all four insets set to zero. The same
child render fills 100 × 100 and then 80 × 120 from (0, 0), even
though the child's own preferred size is 13 × 7.

Actual pinned pointer input reaches the child one quarter pixel inside
the trailing corner, but not exactly on its right or bottom edge.
Native's checked hit test chooses the same render inside and no target
on either boundary. Both pinned cases and all eight focused native
diagnostics checks passed. Incular reports the plain measured Size,
not the private Dart provenance wrapper.


## Reading measured padding around a text baseline

The exact :300 original and the authored mounted probe passed. The
original Flutter render class can read its laid-out Padding child
while calculating an overridden baseline. In a neutral text control,
both engines grow an Ahem child's surrounding padding from 10 to
16 px. The measured height grows from 30 to 42, the same padding
render moves from y=57 to y=51, and the actual padded baseline grows
from 18 to 24. The glyph stays at y=67, corresponding to the same
75 px alphabetic baseline. Flutter's subpixel shaped width is checked
separately with a 0.0001 px tolerance; the native width is exactly
30/42 px.

Incular uses the retained text's measured metrics rather than
calling an overridable Dart RenderBox method. A separate native
baseline-less padding control still uses bottom-edge placement
at 75 px without inventing an alphabetic baseline. Both pinned
tests and 22 focused native checks passed.
