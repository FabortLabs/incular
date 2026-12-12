# Implicit animation edge cases

All 14 previously open registrations in the pinned
`packages/flutter/test/widgets/implicit_animations_test.dart` passed.
The [native tests](../../crates/incular-runtime/tests/flutter350_implicit_edges.rs)
verify the mounted layouts and actual public tween outputs.

- The quarter-point constraints stay tight at 17.5 by 45. The
  decoration interpolates from green toward yellow with the reference
  channel tolerance. Insets preserve separate 40 px and 45 px edges,
  and the matrix preserves the exact translated depth of 31 in
  addition to x=11 and y=21.
- The seven implicit boxes finish at zero size under real tight
  zero-area child constraints. The completed explicit SlideTransition
  also remains zero-size on a zero-sized view. No command has a
  non-finite affine transform.
- AnimatedPhysicalModel and PhysicalModel produce identical real
  paints and no clipping with matched default model fields.
- Replacing the mounted opacity curve releases the old Rust capture
  without replacing the child element; removing the widget releases
  the new capture. This compares the retained lifetime but is a
  paired mismatch for :587 because Incular stores the curve directly
  rather than exposing the disposed CurvedAnimation wrapper.

Eight focused native tests passed. No workspace-wide test was run.
