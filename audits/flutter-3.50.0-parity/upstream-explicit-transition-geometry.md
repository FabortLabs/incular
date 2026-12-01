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
