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

## Focus when a shadow moves from foreground to background

The pinned authored `container_decoration_focus_retention_test.dart`
focuses a real editable child by tap, selects offsets 1–3 in
`draft`, and moves one shadowed decoration across the text three
times. Explicit 4 px padding keeps the child layout unchanged.
Flutter retains the editor element and render object, the selected
range, and the open keyboard connection. Backspace still edits the
selection to `dft`.

Before the fix Incular replaced the keyed editor on the first move:
the full background painter wrapped the child in a different subtree.
The background now shares the foreground's retained decoratable box
and keeps the painter in its own slot. The test verifies the same
editor and geometry, a single fill on the correct side of the glyph
run, the same text-input client without reconnecting, and a real
Backspace. Forty-seven focused native checks and five required
WGPU Vulkan readbacks passed, including pinned shadow and clip
pixel fixtures. This authored case adds no upstream registration credit.
