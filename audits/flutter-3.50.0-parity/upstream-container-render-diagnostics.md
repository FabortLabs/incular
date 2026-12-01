# Container render diagnostics

Six original registrations at `widgets/container_test.dart:66,75,140,244,374,529`
passed with the pinned Flutter SDK. Ten focused Incular checks passed across
`flutter350_container_render_diagnostics`, `flutter350_element_diagnostics`,
and `flutter350_container_shape_clip`.

The control uses a Container with a background, foreground, explicit size
and additional constraints, margins, padding, and bottom-right alignment.
It checks the one-line Container description and the diagnostic tree of its
mounted children. Diagnostic severity controls exposure of measured constraints,
size, offset, dirty flags, optional baseline, and render identifier. The outer
box measures 63 × 88 with the aligned child at (26, 43); changing the width
to 54 recomputes the outer width to 64 and the child x offset to 27.

The four level-specific comparisons are partial: Incular exposes retained
layout information, but does not reproduce Flutter’s RenderBox text or private
wrapper hierarchy. The painter error case is partial as well. Incular reports
the actual number of unclosed saves separately from a restore without a save
and tests that subsequent recordings work, but it does not attach Flutter's
BoxPainter diagnostics subtree.
