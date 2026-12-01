# Explicit widget transition geometry

Pinned `widgets/transitions_test.dart:10,162,187,209,238` passed, along
with the four native tests in `flutter350_explicit_transition_geometry`.

- Completed FadeTransition widget diagnostics format without throwing.
- AlignTransition moves a retained 120 × 40 child through exact left,
  midpoint, and bottom-right positions. Independent 0.3 × 0.4 factors
  keep the 80 × 50 child itself unchanged, while its enclosing align
  box remains 24 × 20. A curved transition also lays out and paints
  with a zero-area viewport.
- RelativePositionedTransition uses all four physical insets in an
  RTL Stack. Actual child rectangles are (0, 0, 630, 340) and
  (50, 100, 665, 420) at 0 and 0.5, with the same retained child.

## SizeTransition alignment and clipping

All six pinned SizeTransition cases (:286, :322, :359, :421, :484
and :512) passed. The actual mounted transition clips a 100 × 100
child to 0, 50, and 100 px in the animated axis and never rescales
the child. An independent fixed cross-axis factor survives reverse
motion and a genuinely zero-area viewport paints without error.

The public two-axis `alignment` works separately from the old
`axis_alignment`. In RTL, explicit top-left keeps the child's
origin (0, 0) at each sample; the untouched directional default
places it at x=100 with y=-50, -25 and 0. The authored
`size_transition_physical_alignment_test.dart` asserts both
results in Flutter. An animation driven by a typed f32 tween
can now feed the transition without copying values to a second
controller. All 17 focused native transition tests passed.
