# SingleChildScrollView reveal geometry

The five pinned cases at lines 505, 539, 593, 646, and 702 in
`widgets/single_child_scroll_view_test.dart` passed. The mounted native
fixtures use a centered box viewport with 20 100-pixel children and
initial offset 300. Reversed fixtures reverse their child list, just
as Flutter's non-sliver box does. They verify both the returned offset
and the projected rectangle for alignments 0 and 1, with the whole
target and a target-local 10 by 10 rectangle.

All four directions use the exact pinned offsets and projected coordinates.
Requesting a horizontal reveal from a vertical box viewport uses the
viewport's own axis, does not assert, and does not move the controller.
All eleven native box, sliver, and viewport reveal tests passed.

## Nested show on screen

Pinned cases 757, 960, 975, 990, 1005, and 1020 passed. In the
orthogonal fixture, both 200-pixel viewports start at 400 over the
10 by 10 grid of 100-pixel cells. A visible cell is a no-op. The
direct and diagonal cases end at the expected 300/400/500 offsets
on the corresponding axes. Both positions move during the same
two-second reveal and land on 500.

The native same-axis fixture checks all five paired initial/ending
positions, including revealing a target that is already visible
inside its own viewport, preserving an outer position that already
shows it, and making the outer viewport move when part of a nested
viewport clips the target. The runtime checks exact offsets and the
number of viewports asked to move.

## Scroll semantics and whole-child clipping

The three exact pinned semantic cases at 314, 418, and 461 passed.
Every tile remains in both the retained native semantic tree and
its logical order. Hidden flags change after scrolling and semantic
actions change at both boundaries. The final overscrolled jump is
checked after it settles, as the reference does. The 10,000-pixel
child extent remains the native semantics clip on both axes before
and after a 2,000-pixel jump. This is distinct from each published
accessible rectangle, which remains clipped to the visible window.
All fifteen focused native reveal, nested and semantic tests passed.
