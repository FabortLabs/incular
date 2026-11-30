# Rendering: empty boxes and remaining painting-context diagnostics

The ten pinned originals below passed unchanged. Two new mounted
diagnostic checks and five native repaint-boundary checks passed.

| Original | Native result |
| --- | --- |
| `wrap_test.dart:13` | Partial. An unlaid native Wrap's real render configuration reports horizontal direction, start alignment for items and runs, start cross alignment, and zero spacing in both axes. A valid empty layout paints nothing. The detached Dart object's diagnostic formatting is not reproduced. |
| `flex_test.dart:1235` | Partial. Missing Directionality is reported as a single typed mount error. With an explicit direction, an empty Flex can be inspected and painted before and after layout without any overflow decoration or another error. Flutter triggers the invalid direction later during layout and records its own overflow check text. |
| `proxy_box_test.dart:735,754,772` | Partial. A mounted repaint boundary keeps its owned layer through compositor-only work, repaint and reparenting. Its actual offset becomes (50, 50), pending work clears, and the new color is painted instead of the old one. Native callbacks do not have Flutter's mutable offset-layer factory, so the three misuse assertions aren't reproduced. |
| `proxy_box_test.dart:1015,1027` | Reference only. Rust's retained proxy composition and typed constraints don't provide Dart RenderProxyBox mixin inheritance or subclass-owned covariant constraints. |
| `painting_context_test.dart:13,23` | Reference only. There is no public native lazy picture-recording context with independent isComplex/willChange cache hints. Native caching is not evidence of either explicit hint. |
| `painting_mocks_test.dart:20` | Reference only. Display-list and renderer setup do not expose Flutter's binding-level scene, recorder and canvas factory override callbacks. |

This closes the *undispositioned* Rendering inventory, not outstanding
Rendering parity work. The partial and reference-only rows remain
explicit in the ledger. None of this batch added paired credit.

```sh
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
bash "$r" upstream rendering/proxy_box_test.dart \
  'RenderObject with repaint boundary asserts when a composited layer is replaced during layer property update' \
  'RenderObject with repaint boundary asserts when a composited layer is replaced during painting' \
  'RenderObject with repaint boundary asserts when a composited layer tries to update its own offset' \
  'RenderProxyBox behavior can be mixed in along with another base class' 'computeDryLayout constraints are covariant'
bash "$r" upstream rendering/painting_context_test.dart 'PaintingContext.setIsComplexHint' 'PaintingContext.setWillChangeHint'
bash "$r" upstream rendering/painting_mocks_test.dart 'createSceneBuilder et al'
bash "$r" upstream rendering/flex_test.dart 'Can call methods that check overflow even if overflow value is not set'
bash "$r" upstream rendering/wrap_test.dart 'Wrap test; toStringDeep'
cargo test --locked --offline -j1 -p incular-widgets \
  --test flutter350_render_empty_layout_diagnostics --test flutter350_repaint_boundaries \
  -- --test-threads=1
```
