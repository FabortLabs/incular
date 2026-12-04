# Reflowing a cached, variable-height list row

An authored Flutter 3.50.0 probe runs both
`CustomScrollView(slivers: [SliverList.builder(...)])` and
`ListView.builder` with 80 rows and a 200 px viewport. After a jump to
1056, row 22 begins at y=0. Row 18 is retained offscreen in the leading
cache. Changing its height from 48 to 80, then to 40 and back to 48
moves the same mounted row 22 to y=32, −8, and 0. The controller stays
at offset 1056, and a later jump lands at exactly 1104.

Before the fix, the first growth in Incular moved the controller to
1088 instead and kept row 22 pinned at y=0. Natural-height lists now
let the layout reflow at the existing pixels. This avoids the generic
viewport's implicit anchor adjustment; it does not suppress explicit
sliver scroll corrections for an incompatible leading edge.

An older million-row fixture separately expected a programmatic jump's
offset to increase as new rows were measured. It failed before these
changes. The revised test checks the opposite contract: an explicit
43,200,000 px jump keeps its requested offset immediately and in the
next layout, while materializing fewer than 100 rows. This is an
Incular sparse-list performance control, not a million-row Flutter
comparison.

Both pinned probes and 93 focused native list, correction, and performance
checks passed.

Evidence: `reference-probes/test/sliver_cached_refinement_test.dart` and
`tree_scrolling_slivers`. The two authored comparisons do not add to the
original-registration count.
