# Two-dimensional delegate repaint isolation

The unchanged originals in `widgets/two_dimensional_viewport_test.dart` at
lines 16 (builder) and 467 (eager list) pass on all six target-platform
variants. Each delegate adds one repaint boundary by default and contributes
none when configured not to. Flutter's route and platform-specific scroll
decorations account for the other boundaries in its fixture; they aren't
part of the cell delegate comparison.

Incular now mounts a real repaint boundary per built cell by default for
both sources. Opting out mounts the original cell directly. Tests inspect
the live compositor layer and exercise paint and hit testing; a compatible
configuration update reuses the cell, layer, and builder result. Local-key
moves keep the same cell and compositor layer rather than leaving the new
wrapper behind in the old slot. The widget descriptor is wrapped only when
a cell enters the retained cache, not on each layout. Renderer-neutral
layouts still return the source values.

Native checks: `flutter350_two_dimensional_repaint_boundaries`,
`flutter350_two_dimensional_delegate_bounds` and the two-dimensional cases
in `advanced_scrolling_retained_integration`, `scroll_scrollbar_2d`, and
`tree_error_policy` (offline, one Cargo job, single-threaded tests).
