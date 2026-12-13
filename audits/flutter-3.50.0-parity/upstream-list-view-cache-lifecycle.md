# ListView cache lifecycle

Five selected `widgets/list_view_test.dart` originals passed on
pinned Flutter 3.50; all five mounted Incular tests also ran in
`incular-widgets --test flutter350_list_view_cache_lifecycle`.

- :149: a centered empty fixed-extent list lays out successfully; the
  native check also verifies attachment and 600 px viewport dimension.
- :158: the first colored row receives exactly 200 px. Real touch
  drags show rows 0–2, then 1–4, then 0–3 as in Flutter.
- :202: neither 2,025 nor 975 px jump builds synchronously. At frame
  time both frameworks initially build 0–4, then 8–14 after the
  forward jump. The overlapping backward jump runs newly mounted
  row `Builder` callbacks in order 7, 6, 5, 4, 3 without changing
  the sibling or paint order. The supplemental pinned
  `fixed_extent_list_mount_order_test.dart` and native control also
  check disjoint jumps: 3,200 px builds 14–19 and 75 px builds 0–4
  in ascending order because no old cache row survives there.
  This comparison covers mounted row callbacks, not the ordering a
  custom descriptor-producing delegate may observe.
- :283: a fixed-extent list grows from zero to two to five rows under
  the same 600 px constraints, with no stray visible children.
- :334: a centered zero-size list still materializes its offstage
  padded row in the cache. Native geometry puts it at (408, 308).

## Clip requests and changing axis

Five further pinned originals passed. The native check captures real
paint commands for all four cache/overflow combinations. A 500 px
cache materializes every child in a 200 px viewport, but that alone
neither causes nor suppresses clipping.

- :520 and :779: the natural and fixed overflowing lists each emit a
  single hard-edge rectangular clip, precisely the centered 800 × 200
  viewport at (0, 200).
- :763 and :807: on the same constraints the natural and fixed lists
  with one 100 px row emit no clip.
- :855: rebuilding the same controller's viewport from horizontal to
  vertical and back publishes main-axis dimensions 100 → 200 → 100
  and the correct axis in each frame.

## Keep-alive, hidden semantics and safe padding

The five further pinned cases passed on Flutter.

- :244: after the 1,025 px jump, ordinary rows 1 and 2 unmount
  and row 3 remains mounted but unavailable to visible semantics.
  Row 0 is only retained when its keep-alive client requests it;
  the late row 116 is materialized. Returning after an update
  restores the expected rows and retains the kept element IDs.
- :371 and :406: under the fixture's tight 600 px root bounds row 5
  is exposed and rows 6 through 8 are cached with hidden semantics.
  Explicitly marking row 6 dirty preserves its hidden flag and ID.
- :492: Incular used to ignore the nearest MediaQuery's implicit
  padding on ListView. It now consumes only its scroll axis, so the
  first child starts at y=30 and descendants still see 30 px on the
  horizontal edges. Explicit zero padding leaves the media data
  untouched. Controls verify persistent view padding is unmodified,
  scoped updates preserve row identity, and scrolling does not
  rebuild unchanged cached rows to reapply the scope.
- :827: a short horizontal list now exposes the same viewport,
  implicit scroll owner, and anonymous indexed row beneath the
  window. The owner reports index 0 and one child, without movement
  actions while the list fits. In the pinned
  `horizontal_list_indexed_blank_semantics_test.dart` control and
  its native counterpart, the owner keeps its identity when the
  list grows; movement actions remain on that owner only, and at
  offset 400 its first visible index is 4.

## Custom delegate layout completion

The pinned :455 original passed. A custom ListView child delegate now
receives the inclusive range once the viewport finishes layout.
Changing the item extent from 110 to 210 and then dragging 600 px
produces (0, 7), (0, 4), (1, 6), with no callback before the drag's
layout. Native controls also check that an empty committed layout
reports (0, 0) and an idle frame does not send a duplicate.
