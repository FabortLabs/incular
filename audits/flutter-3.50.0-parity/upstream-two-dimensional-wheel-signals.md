# Mounted two-dimensional scroll wheel input

Before the fix, the mounted scroll view showed scrollable cells on both
axes but never registered a wheel signal. Both native regression cases
failed at the first in-bounds wheel event. A bare viewport remains a
layout object and does not claim wheel input on its own.

The authored pinned Flutter probe uses the actual
`TwoDimensionalScrollable` to verify signal resolution: with an
in-bounds diagonal sample the inner horizontal position wins, a
vertical-only signal moves the outer position, and a blocked horizontal
position lets the vertical position claim the next diagonal sample.
The native mounted regression now exercises the same offsets. It also
verifies physical reversal, mouse axis flipping, hit testing on a
scrollable with no cells, and the existing separate distance-routing API.
Changes use each axis's live metric lease and preserve listener
arbitration and the one-winner discrete signal rule.

Three native 2D regressions and the existing wheel-arbitration,
wheel-basics, and reversed-grid hit tests passed. All tests were run
with one offline Cargo job and single-threaded test binaries. The
authored Flutter probe does not add to original-case coverage.
