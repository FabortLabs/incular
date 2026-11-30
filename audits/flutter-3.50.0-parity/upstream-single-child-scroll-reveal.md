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
