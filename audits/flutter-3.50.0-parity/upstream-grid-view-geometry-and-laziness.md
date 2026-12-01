# GridView lazy layout, paint, and rebuilding

Seven unchanged Widget GridView registrations pass on pinned
Flutter. The mounted Incular comparisons observe actual render bounds,
display-list rectangles, builder calls, and a touch drag at the real
retained input boundary.

- **Empty grid (:49), one-line paint (:445).** The empty grid mounts
  without painting or reporting scroll extent. A 200-high zero-cache
  grid paints exactly the two colored boxes in the visible row.
- **Bounded and open builders (:525, :544).** Three 200-high rows
  are visible before scrolling; tile 12 is outside the viewport.
  A 300-pixel touch drag on an open builder makes tile 13 visible.
  Cached elements are not counted as visible.
- **Changing fixed count or maximum width (:273, :372).** Both
  frameworks initially build the same first 20 items, show the first
  12, and size tile 4 at 200 × 200. After widening from two hundred
  to four hundred per column, both size tile 3 at 400 × 400 and hide
  tile 4. Flutter calls all 20 previous builders again. Incular
  calls only the six tiles left in the new cache range. The observed
  call sequence differs, even with matching visible geometry.
- **Discovering the last row (:918).** The initial Incular range
  exposes a huge finite estimate rather than Flutter's positive
  infinity. A 1,300-pixel touch path at 100 pixels per second reaches
  the first absent child at index 12. Both then publish and settle at
  exactly 472 logical pixels. The initial extent differs.

These comparisons don't claim keyed state relocation on rebuild.
That is independently exercised by the :15 callback original.

```sh
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
bash "$r" upstream widgets/grid_view_test.dart \
  'Empty GridView' 'One-line GridView paints' 'GridView.builder control test' \
  'GridView.builder with undefined itemCount' \
  'SliverGrid sets correct extent for null returning builder delegate'
bash "$r" upstream widgets/grid_view_test.dart \
  'GridView - change crossAxisCount' 'GridView - change maxChildCrossAxisExtent'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_grid_view_geometry_and_laziness -- --test-threads=1
```
