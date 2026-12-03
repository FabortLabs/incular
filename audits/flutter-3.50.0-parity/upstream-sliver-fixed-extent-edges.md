# Fixed-extent sliver edges

All 18 registrations in pinned `rendering/sliver_fixed_extent_layout_test.dart`
passed. The focused Incular target `flutter350_sliver_fixed_extent_edges`
compares materialization, retained paint, and the real layout protocol.

- Lines 13 and 116: with a 600 px viewport and no cache, pages 0, 1, and 2
  replace one another at offsets 0, 600, and 1200; only the selected page
  is attached and painted. Flutter's 1199.999999999998 double rounds to
  1200 in Incular's coordinate type. A separate representable one-ULP
  predecessor of 1200 now also drops page 1, even when coming from page 1.
  Neither test silently rounds the retained controller to the edge.
- Lines 49, 60, 65, 81, 89: an extent of zero materializes only index zero.
  The exact 600 px end selects index 0, 601 selects 1, 2700 selects 4, and
  six exact 414 px items select index 5. The mounted layout verifies
  offsets and sizes from the configured extent.
- Lines 55, 73, 98, 107: the direct double-precision maximum
  child query returns zero for the zero endpoint and distinguishes
  `600 + 1e-10` (index 1) from `600 + 1e-11` (index 0). An extent of
  `411.42857142857144` with the original six-item offset plus `1e-11`
  still returns 5. Both earliest and latest indices use the pinned
  strict pixel threshold. The active f32 cache layout continues to
  treat one representable pixel step as the rounding tolerance.
- Lines 150, 194, 238, 283: public metrics from both real sliver
  descriptors agree with the retained layout. The query uses the
  configured item extent, including min/max index at 0, 45 and 1200
  pixels, index-10 offset and total extent. There is no deprecated
  redundant extent argument in the Rust API. The mounted renderer
  also uses these metrics for total extent, child offsets, and
  the cache interval, without changing the compositor coordinate type.
- Line 328: with all three 30px children initially cached, contracting
  the real retained window to its middle child removes exactly one
  leading element and one trailing element. The middle child retains
  its identity and paints at local zero with the position still at 30px.
  Incular verifies actual retirement rather than querying Flutter's
  inactive garbage plan.
- Lines 349 and 381: a custom fixed sliver can estimate its scroll
  extent. Debug layout rejects 250 for 100px children. It accepts
  200.0000000000001, applying both of Flutter's 1e-10 tolerances in
  double precision before narrowing to the native coordinate type.
  The accepted estimate publishes an 80px maximum in a 120px viewport.
  The three pinned originals and 20 focused native tests passed.

The old viewport-sized layout used plain division for its cache
boundaries, unlike the fixed-size list. Both now share the same
constant-time, ULP-aware interval calculation.

## Exact row edges after a deep seek

A four-million-row list uses fixed 9 px extents and a 96 px viewport.
At the representable offset 30,000,012, the twelve visible rows start
at −6, 3, 12, and successive 9 px intervals. Pinned Flutter materializes
only those twelve rows. Incular chose the same range, but converted
each absolute row position to f32 before subtracting the scroll offset.
The second row incorrectly started at y=4.

Sliver placements now retain their main-axis position in f64 until the
viewport resolves it. A deep viewport places its retained rows relative
to a nearby origin before storing the drawable f32 coordinates. Its
scroll transform and cache coverage use that same origin. Moving by
another two pixels within the retained rows needs neither a new builder
call nor a new layout, and the earliest half-pixel of the second row
still hits the second row. This does not change the precision of the
public controller's input offset. The comparison is authored.

The paint check also exercises two lost-edge cases. At 16,777,214,
the first visible pixel belongs to a row that begins before the
viewport. The ordinary f32 boundary snap could mistake the seek
position for the next row's start. In a 93 px viewport at 30,000,004,
the last row starts at y=92; summing the viewport end in f32 rounded
that one visible pixel out of the cache. Fixed and viewport-sized
extents now select those high-position windows with their exact
edges. Ordinary short windows retain their established rounding
policy. The pinned Flutter and wgpu Vulkan captures check the actual
bands, including the first and last pixels, without scrollbar or
overscroll ink. The native GPU control also runs the RTL axis.

All 107,040 native GPU pixels across both axes passed the band check,
including return to the origin. The pinned paint and hit-test probe
passed, as did 114 selected Rust metric, runtime, widget, and GPU tests.
