# ListView offscreen extent changes

## Preserving the retained window

All three originals in pinned `widgets/list_view_correction_test.dart`
passed. The native fixture mounts a public `ListView` using the same 800×600
viewport, row order, box heights, cache settings, and controller jumps. Text
keys are for observing rectangles, not for reconciling the unkeyed rows.

* :9, zero cache. Shrinking the first row from 400 to 200 at offset 1,000
  keeps row 4 at y=200. A jump to 300 stays at 300 with row 2 at y=100.
  A jump to 50 corrects to zero with row 2 at y=200.
* :70, default cache. The same mutation preserves row 4 at y=200. The
  300 jump corrects to 250 with row 2 at y=−50. The next jump stays at
  50 with row 2 at y=150.
* :131, leading insertions. The new rows initially occupy y=0–10 and
  y=10–20, leave the viewport at offset 1,200, and grow offscreen. The
  first rewind corrects to a positive offset with B at y=−180–20.
  The second rewind places A at y=0–200 and B at y=200–400.

Before the fix, row 4 jumped up by 200 pixels in both shrinking cases,
and rewinding after growth stayed at offset zero. Tight, fully declared
ordinary rows now retain an identity-checked row origin as their prefix
changes, even when their sizes happen to be uniform. The cached leading
edge governs when the list settles back to its new prefix. The new exact
declarations are never replaced by old measurements. Explicit item
extents, prototype rows, and lists with runtime-measured rows keep
their separate layout paths.

Native checks passed for the three paired cases, uniform-size updates,
sliver-padding corrections, and centered viewports. The additional
`scroll_viewport_lists` baseline reports 60 passes and the same 39
pre-existing failures with and without this change; those do not count
as verified scenarios.

## Becoming draggable after appending

Both identically named cases in pinned `widgets/listview_end_append_test.dart`
passed (:10 with an explicit 200-pixel extent, :40 with measured 200-pixel
boxes). The native Runtime runs both forms. Three rows exactly fill the
600-pixel viewport. After appending, the fourth row is still below the
visible viewport, but becomes visible after a real touch from (0,300) to
(0,100) using `DragStartBehavior::Down`. The result is checked while
the touch is still held, as in the originals. Both Rust tests passed
without a production change.
