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
