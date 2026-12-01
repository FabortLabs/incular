# AnimatedPositioned and AnimatedPositionedDirectional

Eight pinned registrations passed against real retained layout: the from-rect
constructor, interruption from the displayed midpoint, switching from an
explicit width to a trailing edge, and the zero-area directional case.
Interrupted and variable-switching cases run in physical, LTR, and RTL
coordinates. The native tests check retained identity, sizes and world-space
positions at every pinned sample, including the immediate 100→700 width
jump while the top edge keeps animating. The three original basics cases
also passed against Flutter, and the native mounted comparison matches
resolved parent data and world-space bounds before change, at the start,
after one second, and after two seconds in physical, LTR and RTL mode.
These are partial matches because the originals also assert Dart-private
render-tree diagnostic snapshots. The focused native target now passes 13
tests, including the previous eleven cases.

`AnimatedPositioned::from_rect` now copies all four inputs and leaves right
and bottom unset. One-line diagnostics and accessors expose the configured
values. Supplemental paired checks establish that three populated values on
one axis are invalid in debug builds and that an explicit direction on a Stack
does not provide an inherited Directionality to an animated descendant.
The native directional variant no longer silently assumes LTR there.

All eleven native comparisons and fourteen existing shared completion-timing
regressions passed in the named targets.
