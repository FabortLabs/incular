# ConstrainedBox, Placeholder, and intrinsic dimensions

All ten unchanged registrations in `widgets/constrained_box_test.dart`
passed on the pinned Flutter checkout.

## Finite bounds and the Placeholder

The original Placeholder has zero intrinsic width and height even
though it uses 400 × 400 as an unbounded **layout** fallback. The
Incular baseline returned no intrinsic result, which also prevented
ConstrainedBox from applying most finite min/max bounds to it.
LimitedBox now forwards intrinsic queries to its child and shares
its constraint resolution between dry and actual layout. The
ConstrainedBox matrix applies each finite minimum or maximum only
to its own axis. The empty constrained box retains zero actual size
in a zero-sized view.

An authored control measures a 100 × 150 child inside a LimitedBox
with fallback 20 × 30. Intrinsics remain 100 × 150, dry layout limits
only unbounded dimensions, a parent minimum can exceed the fallback,
and dry queries leave actual mounted geometry unchanged. The Flutter
control and 12 focused native tests passed.

## Infinite axes

The three originals (:196, :231, :266) also pass. The local alternate
declaration uses SizedBox's infinite-axis fill flags on the same
retained constrained render object. It confirms finite intrinsic
dimensions while the filled axis occupies the bounded parent in wet
layout. These rows are partial until a native ConstrainedBox can
express the original infinite **additional** width or height together
with its other finite bounds. The ordinary Constraints type only
admits finite minimum dimensions.

```sh
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
bash "$r" upstream widgets/constrained_box_test.dart 'Placeholder intrinsics' \
  'ConstrainedBox intrinsics - minHeight' 'ConstrainedBox intrinsics - minWidth' \
  'ConstrainedBox intrinsics - maxHeight' 'ConstrainedBox intrinsics - maxWidth'
bash "$r" upstream widgets/constrained_box_test.dart 'ConstrainedBox intrinsics - tight' \
  'ConstrainedBox intrinsics - minHeight - with infinite width' \
  'ConstrainedBox intrinsics - minWidth - with infinite height' \
  'ConstrainedBox intrinsics - infinite' 'ConstrainedBox does not crash at zero area'
bash "$r" probe limited_box_intrinsics_test.dart
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_constrained_box_intrinsics --test flutter350_upstream_intrinsic_child_constraints \
  --test flutter_intrinsic_align_geometry_parity -- --test-threads=1
```
