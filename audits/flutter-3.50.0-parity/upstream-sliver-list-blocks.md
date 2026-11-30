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
