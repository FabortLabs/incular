# SliverList materialization and placement without a cache

Pinned Flutter: `ab2912035e160d9cad6306df307576da6128ebdb`. All five original registrations in `rendering/slivers_block_test.dart` passed.

The two basic list cases now pair the actual retained viewport in both vertical directions. An 800×600 viewport has five variable-list children whose requested sizes are 100×400, with cache extent zero. The native tests check every mounted child and its global origin at the first layout, after an actual relayout, and at offsets 200, 600, 900, then 200 again. Offscreen children are absent from the retained arena, not just hidden from hit tests or eliminated from a picture. Both focused native tests passed.

The three remaining original registrations now also match. The native
correction controls perturb the retained variable sliver after its first
real layout, then run the same 0 → 900 → 0 movement through the actual
viewport. The first row is retired and re-created on return. Neither the
0.001 positive perturbation nor the negative 1e-13 precision perturbation
emits a correction. The spy verifies the geometry output directly, and
an independently forced nonzero correction proves it would catch a request.

Sliver box parent data exposes the optional physical index and offset,
and the keep-alive request. The golden diagnostic checks all original
unset, keepAlive, positive, and negative index states. An actual laid-out
child independently verifies the same format for index 1 at 100.0px.
All 148 focused native tests passed; these controls do not change
the renderer's coordinate width.

## Widget viewports with new positions and retained children

All five unchanged `widgets/slivers_block_test.dart` registrations
passed. These are mounted widget-level counterparts, separate from
the renderer-only registrations above.

- **71 and 92:** replacing the position under the same 800 × 600
  viewport reproduces the visible rows and their exact global origins
  at offsets 0, 200, 600, 900, and 200. The native tests exercise both
  fresh eager lists and a reused explicit delegate. Before the fix,
  both forgot the replacement controller's 200 px initial position
  because its new row estimate provisionally gave a zero range.
  Pending pixels are now measured against real leading cells before
  they can be consumed, even if the viewport already laid out under
  another controller. Existing handoff and restoration precedence
  are retained.
- **115:** preserving the key across the unequal-height row reorders
  preserves both element and render identity and matches each origin.
  Deletion retires the element and removal/reinsertion gives a new
  generation.
- **226 and 296:** real paint installs a viewport clip for a 4,000 px
  adapter or list at offsets 0 and 100. With 400 px of content and
  offset zero, neither paints a viewport clip. Flutter's immutable
  `ViewportOffset.fixed(100)` can also scroll fitting content and clip
  its displaced edge. The normal native ScrollController clamps
  that new fitting position to zero and does not clip. These two
  registrations record that difference.

All 30 selected viewport, replacement-controller and restoration
tests passed. The existing ListView fixture was updated to assert
its established retained-position handoff, not a reset to zero; only
the newly attached controller can move that viewport afterward.
