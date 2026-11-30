# Mounted viewport anchors and mixed slivers

Five selected originals in `widgets/slivers_test.dart` passed on
pinned Flutter. The native target is
`incular-widgets --test flutter350_slivers_mounted_viewport`.

- :94 and :152: five 400 px adapters stay laid out at their exact raw
  positions under an 800 by 600 viewport. Offsets 0, 200, 600 and
  900 reproduce the original visible sets with zero or 100 px
  of anchor. Native hit testing reaches the actual visible boxes.
- :210: at offsets 0, 70, 140 and clamped 184.2, the real drag shows
  TOP, A, B and BOTTOM respectively, through two natural lists, a
  fixed list and a grid. The supplemental pinned
  `mixed_sliver_visibility_test.dart` checks those exact positions,
  including the partly clipped B tile at 140 px.
- :1441 and :1498: a static empty grid and zero-count lazy grids
  with both delegate types lay out with a zero scroll range. Native
  checks that a zero-count builder is never invoked, even with
  10 px row spacing or automatic column count.
- The native SliverList, SliverFixedExtentList and SliverGrid static
  constructors use the normal child delegate rather than an eager
  layout path.

## Grid reflow, semantic indices and live layout dimensions

Five more originals passed on pinned Flutter.

- :429: inserting intermediate children keeps the four expected cells
  at their exact new coordinates in two rows and two columns.
- :464: a 4 px cross extent with 8 px spacing and two tiles is valid;
  all four materialized tiles have zero rather than negative sizes.
- :1088 and :1461: mounted fixed-list items publish indices 10–12,
  and the grid's child builder delegate publishes 7–9. The fixed
  list needs explicit IndexedSemantics wrapping, so its Dart
  builder-option case is a paired API mismatch.
- :1554: a native fixed sliver now exposes its last layout dimensions
  through the viewport. Main and cross extents are 600 and 800,
  preceding extent is zero, and the jump changes the sliver's
  scroll offset from 0 to exactly 150 in that frame.
