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

The three originals (:196, :231, :266) now compare against actual
ConstrainedBox declarations. Each raw bound round-trips, one or both
axes fill the finite parent, and the supplied Placeholder still
reports a finite natural intrinsic size there. The other axis keeps
its independently configured finite bounds. The layout bounds are
normalized before layout; the ordinary Constraints type still
rejects infinite minima.

An authored Flutter control and the corresponding mounted Incular
cases put a naturally 9 × 11 child inside all three declarations.
They agree in actual and dry layout on 800 × 20, 20 × 600, and
800 × 600. Native controls also reject invalid raw bounds and verify
that replacing them with normal finite bounds removes both fill
flags. The authored control and 13 focused native tests passed.
The match is for bounded parent inputs, as in the originals; on an
unbounded parent Incular retains its finite fallback rather than
applying an infinite minimum.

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
bash "$r" probe constrained_box_infinite_axes_test.dart
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_constrained_box_intrinsics --test flutter350_upstream_intrinsic_child_constraints \
  --test flutter_intrinsic_align_geometry_parity -- --test-threads=1
```

## Stack participation and painted Placeholder children

Five authored pinned Flutter controls passed. Stack takes width and
height maxima independently from non-positioned children. A
positioned child must not inflate either intrinsic or an enclosing
IntrinsicWidth. Adding or removing one child's parent-data position
updates the cached result without remounting the Stack. A Builder
can supply a positioned child without being run by an intrinsic
query. IndexedStack still includes inactive non-positioned siblings.

The native baseline had no dry intrinsic result for any of the
three layers: ordinary Stack, IndexedStack, and a Placeholder with
an explicit child. The latter includes a positioned paint layer in
Incular so it now reports only its child's 37 × 23 natural size.
The retained query uses the same parent-data boundary as actual
Stack layout and excludes positioned children without laying them
out or running a builder. The layout-time intrinsic probe prefers
that query over falling back to actual layout. The original
IntrinsicWidth geometry already passed before the change and
remains a control. All five paired native controls and 22
neighboring retained stack and constraint tests passed. These
authored measurements do not add upstream registration sites.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe stack_intrinsic_participation_test.dart
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_stack_intrinsic_participation --test flutter350_indexed_stack_parity \
  --test flutter350_constrained_box_intrinsics -- --test-threads=1
```
