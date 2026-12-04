# Rendering: empty boxes and remaining painting-context diagnostics

The ten pinned originals below passed unchanged. Two new mounted
diagnostic checks and five native repaint-boundary checks passed.

| Original | Native result |
| --- | --- |
| `wrap_test.dart:13` | Partial. An unlaid native Wrap's real render configuration reports horizontal direction, start alignment for items and runs, start cross alignment, and zero spacing in both axes. A valid empty layout paints nothing. The detached Dart object's diagnostic formatting is not reproduced. |
| `flex_test.dart:1235` | Paired diagnostic timing difference. Flutter reports the missing direction during layout and does not produce a secondary overflow error. Incular reports a single typed configuration error before layout; the valid empty Flex records no overflow decoration before or after layout. The mounted recovery is verified below. |
| `proxy_box_test.dart:735,754,772` | Partial. A mounted repaint boundary keeps its owned layer through compositor-only work, repaint and reparenting. Its actual offset becomes (50, 50), pending work clears, and the new color is painted instead of the old one. Native callbacks do not have Flutter's mutable offset-layer factory, so the three misuse assertions aren't reproduced. |
| `proxy_box_test.dart:1015,1027` | Reference only. Rust's retained proxy composition and typed constraints don't provide Dart RenderProxyBox mixin inheritance or subclass-owned covariant constraints. |
| `painting_context_test.dart:13,23` | Paired. See the lazy picture recording follow-up below. |
| `painting_mocks_test.dart:20` | Reference only. Display-list and renderer setup do not expose Flutter's binding-level scene, recorder and canvas factory override callbacks. |

This closes the *undispositioned* Rendering inventory, not outstanding
Rendering parity work. The partial and reference-only rows remain
explicit in the ledger. The original batch added no paired credit; the follow-up below pairs both painting-context originals.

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

## Lazy picture recording

The two pinned originals each start with a real empty container and
zero estimated bounds. The matching Rust cases confirm each hint alone
immediately appends one real retained Picture with only that hint set.
Two hints and actual drawing share the same picture until it is
finalized. The next picture has neither hint, and flattening plays all
three rectangles in order without transferring either hint to the
whole scene. A failed or abandoned recording only removes its own
tentative picture, preserving previously published siblings.

Both pinned Flutter originals and all 27 focused rendering tests
passed. These cases verify the lifecycle and advisory metadata,
not GPU cache allocation.

## Cold Wrap inspector defaults

The unchanged `wrap_test.dart:13` passed again. Native DevTools now
reports the Wrap's horizontal direction, start alignment for items,
runs and the cross axis, and zero spacing on both axes from the live
configuration. The cold node is pending layout and paint, with no
measured constraint, size or placement. The inspector no longer
confuses a never-laid-out Wrap with a real zero-sized Wrap, and
reading the defaults leaves the tree untouched. This is a paired
diagnostic difference: Flutter formats its detached render object's
tree as text; native publishes typed data only for mounted nodes.
All 42 focused native checks passed in the same batch.

## Rejected Flex direction and clean overflow recovery

The unchanged :1235 reference passed. The native tests distinguish the
first missing-direction error from ordinary overflow state. A real
800 px wide row starts with a single 125 px overflow report and the
80 px trailing indicator. Rejecting a replacement with no direction
leaves its live render identity and previous display list intact,
without another report. Correcting the direction on the new empty
row removes both the former child's paint and the indicator, on
the same render object and again on a quiet frame.

All thirteen focused native overflow and empty layout cases passed.
Flutter reports the invalid direction during layout; Incular rejects
it during configuration, so the case is a paired mismatch, not an
exact diagnostic-string match. These are display-list checks, not
a GPU golden, and there is no production change.
