# Stretch overscroll transform fallback

The first four paired registrations in the pinned
`widgets/overscroll_stretch_indicator_test.dart` are :96, :557, :875
and :1336. The tested Flutter configuration uses the transform
fallback, not a different renderer. Incular keeps wgpu.

- A vertical drag sends no confirmation to a horizontal indicator,
  leaves rows at their original coordinates, and creates no filter.
- A matching-axis confirmation can be vetoed before it affects the
  actual visual row geometry. Both cases are tested during the hold
  and after release.
- The second 34-pixel row is centered at y=51. Pulling 610 or
  1,000 pixels in a 600-pixel viewport clamps at the same native
  y=52.631784 (32-bit tolerance), matching the pinned Flutter
  transform-fallback value.
- The horizontal indicator emits a matrix image filter only when
  the stretch is nonzero. Idle and settled frames have no filter.

The native tests are in `flutter350_overscroll_edge_routing`.
