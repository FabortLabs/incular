# Rendering: paint reentry and mutation boundaries

All eight selected original Flutter registrations passed unchanged.
Four focused native checks passed.

| Original | Native result |
| --- | --- |
| `paint_error_test.dart:17` | Partial. Reentering the production paint path with the same live retained render ID already active produces a structured Paint recursion report with the constraints, repeated node and actual backtrace. After unwinding, the same tree paints the expected rectangle. Flutter's error console uses different report formatting. |
| `paint_error_test.dart:67` | Partial mismatch. A native retained repaint boundary paints the correct scene without an external compositing-bit call; explicitly updating compositor state leaves those commands unchanged. Native code has no user-settable Flutter compositing-dirty bit and does not throw the Dart assertion. |
| `mutations_test.dart:40` | Partial. Swapping two live keyed row children reverses their actual positions while preserving the element IDs. Their layout builders do not rerun because their constraints remain the same. Flutter's test instruments calls into its render layout method rather than rebuilding the child under identical constraints. |
| `mutations_test.dart:101` | Paired mismatch. Both reject a layout request on a disposed render object. The focused native test drives the actual layout-dirty method with the retired render ID after reusing its arena slot. The structured invariant panic identifies the exact old generation; the replacement stays clean and receives no layout. A request on the live generation still performs one layout. The native error is an internal retained-identity failure, not Flutter's public disposed-object `FlutterError`. A separate public boundary test covers paint invalidation of a retired element. |
| `mutations_test.dart:123,147,176,196` | Reference only. The originals mutate the same, sibling, descendant or out-of-band Dart render object during layout. Native layout callbacks do not expose a mutable cross-render hierarchy, so those runtime assertions are not reproduced. |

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
