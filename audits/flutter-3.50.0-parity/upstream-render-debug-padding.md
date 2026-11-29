# Opt-in debug padding paint

Flutter `rendering/debug_test.dart:56` passed on the pinned Linux tester
and is paired with the native canvas command tests. Missing or empty
inner geometry produces exactly one translucent gray rectangle.
Nonempty geometry produces two even-odd paths: a blue padding fill and
an opaque two-logical-pixel inner outline clipped to the outer bounds.

The native test examines actual contours, paints and covered points,
including the unpainted child interior, the area outside the outer box,
a one-pixel gap that truncates the outline, and a wider gap that retains
fill without spreading the outline. The helper is debug-only and
does not change normal widget painting.

The same exact-name reference run also passed the four render-object
cases at :85, :123, :159 and :181. They additionally require a box or
sliver to drive the debug overlay from real layout. The canvas helper
alone does not close those registrations.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream rendering/debug_test.dart \
  'debugPaintPadding' \
  'debugPaintPadding from render objects' \
  'debugPaintPadding from render objects' \
  'debugPaintPadding from render objects with inverted direction vertical' \
  'debugPaintPadding from render objects with inverted direction horizontal'
cargo test --locked --offline -j1 -p incular-rendering \
  --test flutter350_debug_padding -- --test-threads=1
```

## Mounted boxes and slivers

`Padding` can now omit its child without a dummy render object. The same
mounted box reserves 30×25 for asymmetric insets alone, becomes 60×47
with a 30×22 child at (10, 12), and returns to the original size when
the child is removed. The pinned Flutter probe and the native runtime
test both verify that sequence without replacing the outer element.

The opt-in native debug switch paints a half-pixel-inset one-pixel cyan
outline, then the gray empty or blue occupied padding overlay. It
does not run layout on toggle, and the normal scene has no diagnostic
border at all. An enabled occupied box preserves a hole over the child;
turning it off retains the ordinary child paint. All sixteen focused
native tests across the padding, pipeline and sliver-builder targets passed.

- **:85 and :123, partial.** The original box paint behavior is covered.
  The virtual sliver-side gray fill and blurred axis/padding guides
  still need a native overlay derived from the sliver's own geometry.
- **:159 and :181, reference passed and native comparison open.** The
  original invokes sliver debug paint with vertical-up and horizontal-left
  layout. The padding-box overlay is not a substitute for those paths.

The probe is additional evidence, not another original registration.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe padding_empty_box_test.dart
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_debug_padding_boxes --test flutter350_rendering_pipeline \
  --test flutter350_sliver_layoutbuilder_parity -- --test-threads=1
```
