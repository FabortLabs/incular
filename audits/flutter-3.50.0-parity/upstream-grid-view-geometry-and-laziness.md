# GridView lazy layout, paint, and rebuilding

All eleven unchanged GridView registrations covered here match the pinned
Flutter revision. The mounted Incular comparisons observe actual render
bounds, display-list rectangles, builder calls, and touch dragging at the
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
  tile 4. Both call all 20 previously mounted builders in ascending order
  before the new cache retains just six entries. Incular previously ran
  only the six survivors, even though the visible geometry matched.
- **Discovering the last row (:918).** The mounted position initially
  reports positive infinity, rather than the finite indexing bound
  used internally by the native grid. A 1,300-pixel touch path at
  100 pixels per second reaches the first absent child at index 12.
  Both then publish and settle at exactly 472 logical pixels.
  Incular additionally verifies the initial and final metrics
  notifications and that neither scrollbar draws a thumb for the
  open-ended range.
- **Count and extent controls (:58, :128).** Both constructors create
  200 × 200 tiles in the 800-wide view. Touch taps reach the target
  tile without firing on a drag. The large drag puts tile 41 at
  (300, 100); the count constructor also reveals and correctly taps
  tile 37 after dragging back.
- **Distant horizontal jumps (:172).** At offsets 0, 3,025, and 975,
  the native fixture records the same materialized and visible index
  ranges as Flutter. A position jump itself builds nothing; the next
  frame builds only the destination cache range.

## Replacing child descriptors before cache eviction

The pinned `grid_child_list_rebuild_order_test.dart` separates a new
child list from a change in column geometry alone. Reusing the same
Flutter list or the same Incular descriptor handles runs zero extra
ordinary builders. A fully replaced list runs the previous twenty
callbacks before eviction. Replacing index 19 and never-materialized
index 39 calls precisely builder 19, and both tiles are absent after
the frame. No extra child enters the new cache.

The packed grid refreshes the actually mounted old slots in ascending
order, retaining inherited subscriptions across synthetic row moves
when the scope is unchanged. A replacement stateful child initializes,
builds, and disposes, whereas an outgoing LayoutBuilder does not
receive a layout callback. An inherited reader rebuilds once and
continues to receive provider changes. A changed child with a global
key keeps its element when it moves to a new row. Seven authored
Flutter probes and 69 focused Rust tests passed. The two unchanged
official registrations now match; the authored controls add no
registration credit.

## Keyed tile relocation (:15)

The original asserts that changing a builder's item count calls
`findChildIndexCallback`, while initial layout does not. The focused
native test also verifies that a normal scroll does not call it.
An additional probe swaps two keyed tiles in different rows, both
while visible and after both have been parked with keep-alive. The
native checks track each tile's original mounted element and state,
its final bounds, exactly one paint per tile after the swap, and
absence from both paint and accessibility while parked.

Ordinary grids still batch their tiles in rows. A GridView that
supplies the callback materializes its tiles as siblings instead,
so moving to a new row does not imply changing the mounted parent.
Tile positioning and the cache window still use the regular grid
layout. For parked tiles, the callback transfers cached children
to their destinations before reconciliation takes place.

Both authored probes (visible and parked) pass on the pinned
Flutter revision. The focused native regression pack (grid geometry,
extents, cache, and local keep-alive) passed 22 tests.

### Explicit children move by key without an index callback

The pinned static-list probe swaps two local keys while their tiles
are visible and while both are kept alive offscreen. Both tiles keep
their state and exchange exact positions. When a keyed tile moves
into an occupied slot during a column change, the previous occupant
leaves the tree and the moved tile keeps its element.

Incular previously matched static packed tiles by slot, recreating
the two moved states. An explicit list now looks up destinations
only when a mounted key changes slots. The same lookup transfers
keep-alive requests to the new positions. Internal row packing and
ordinary scroll materialization stay in place. Three pinned authored
comparisons and 75 focused Rust checks passed. These comparisons add
no original registration credit.

## Column reflow retains surviving tiles

In the pinned `grid_tile_state_after_column_change_test.dart`, a
stateful tile stays mounted and keeps its tap count when switching
from four to two columns, whether by changing the delegate or by
resizing a maximum-width grid. A focused editor also retains focus
and accepts text after it moves down a row.

Incular's packed path previously recreated tile 5 when it moved
from y=55 to y=110; the independently owned tile path already
kept it. A viewport containing one packed grid now reuses surviving
tiles across its internal row parents only when the column count
changes. It does not expose an artificial deactivate/activate pair,
restart the text input client, or materialize otherwise excluded
tiles. The ordinary packed scroll path remains in use. A separate
test puts the grid between a 40-pixel header and a footer; reflow
keeps the same tile when its origin moves from (200,95) to (400,150).
The adoption is limited to the changed grid's sliver scope. A
third probe puts two grids with the same local tile index in one
viewport, and changes both column counts. Each tile retains its own
state and moves to its own new origin. The reflow checks each grid's
retained identity as well as its slot, so another sliver taking over
that slot cannot claim its tiles. A further pinned probe puts two
grid lanes inside a main-axis group, so both share the same outer
scope. Each tile keeps its own state as it moves; Incular matches
the complete packed-grid scope path, not just the outer group.
A decorated lane exercises all four bytes of that path without
remounting either lane's surviving tile.
At half opacity the previously remounted lane now keeps its own tile
in both implementations. The native clipping-plus-opacity control
retains it as well; these paint wrappers do not add a new grid scope.
A nested `SliverSemantics` lane retains both its separate annotation ID
and the state of its visible tiles across a column-count change. The
pinned Flutter probe and the native geometry and semantics suites
verify this supplementary case; it adds no upstream registration credit.

A delegate-update probe toggles the child-index lookup on an already
mounted grid while changing the column count. Flutter retains the tapped
tile and moves it to the expected origin in both directions. Incular
previously matched the geometry but remounted the tile. It now transfers
the logical tile between packed-row and independent-tile ownership without
reusing a generated row as a user widget. The focused offscreen editor
also retains its input session and accepts text on reveal. Three pinned
Flutter probes and 61 focused Rust tests passed. These supplementary
comparisons do not change the upstream registration count.

The pinned lookup-and-reorder control adds the application callback in
the same update that swaps two keys. For a visible or parked local
tile, the old state moves only when the callback returns its new
index. A null result keeps the old index for reconciliation, so the
key arriving at a different slot mounts fresh. Incular previously
inferred the move from the final keys even after a null result. The
ownership transition now uses the callback result already obtained
for the active and parked cache, with one lookup per key. Four pinned
variants and 46 focused Rust checks passed. This covers adding a
lookup to a packed grid, not the already-independent reorder path.

A `SliverLayoutBuilder` control changes the physical viewport width
from 800 to 400. The generated grid goes from four columns to two,
and tile 5 keeps its mounted state as its origin moves from
(200,30) to (200,60). The builder still receives the new constraints.

A keep-alive tile is also scrolled beyond the cache before changing
columns. It stays absent from visible semantics while parked, then
returns at (400,110) with its original state after scrolling back.

An exploratory 800×600 debug workload with 20,000 declared tiles
and repeated 240-pixel jumps measured 75.3 ms/frame at 40 columns
for row packing versus 96.4 ms for independently owned tiles.
After the initial reflow fix, packed scrolling measured 73.9 ms
on the same workload and retained the same peak element count.
These timings are local CPU observations, not release or GPU
benchmarks; they motivate keeping the dense packed path.

```sh
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
bash "$r" upstream widgets/grid_view_test.dart \
  'Empty GridView' 'One-line GridView paints' 'GridView.builder control test' \
  'GridView.builder with undefined itemCount' \
  'SliverGrid sets correct extent for null returning builder delegate'
bash "$r" upstream widgets/grid_view_test.dart \
  'GridView - change crossAxisCount' 'GridView - change maxChildCrossAxisExtent'
bash "$r" upstream widgets/grid_view_test.dart \
  'GridView.builder respects findChildIndexCallback' \
  'GridView.count control test' 'GridView.extent control test' 'GridView large scroll jump'
bash "$r" probe grid_keyed_reorder_test.dart
bash "$r" probe grid_child_list_rebuild_order_test.dart
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_grid_view_geometry_and_laziness --test flutter350_grid_extents \
  --test flutter350_grid_view_cache --test flutter350_local_keep_alive -- --test-threads=1
```

## Optional accessibility indexes

The pinned `grid_optional_semantic_indexes_test.dart` probe checks actual
mounted semantics. Built-in grids generate indexes by default. Turning
off `add_semantic_indexes` for static, builder, count, or extent grids
keeps a child’s explicit index 42 without assigning indexes to the other
tiles. A custom delegate with a callback that skips the middle tile and
starts at offset 7 publishes [7, none, 8]. Incular's row-packed path
previously substituted its own absolute index for the skipped middle tile.
The paired native checks cover both row-packed and independently owned
tiles. This supplementary comparison does not add an original registration.

Toggling the setting on a mounted grid clears and then restores its
scroll index (0 → none → 0). Both backends retain the same scroll owner,
its three-item total, and all three labels across the toggle.

The same probe distinguishes known tile geometry from an announced count.
A built-in grid with three declared tiles announces three by default.
Custom and uncounted-builder grids leave the count unset; supplying
`semantic_child_count(2)` announces two without changing the first visible
index. Incular previously announced a custom delegate's actual count
even when its caller had not requested it.

## Tile repaint boundaries

In the pinned `grid_repaint_boundaries_test.dart` fixture, default and
explicitly enabled tile boundaries keep two independent layers. Marking
only the first custom painter dirty changes paint counts from [1, 1]
to [2, 1]. With boundaries off, Flutter gives the tiles no independent
layers and calls both painters again ([2, 2]).

Incular now exposes the built-in `GridView::add_repaint_boundaries` option.
Enabling it creates separate retained tile layers; disabling it leaves
them shared. The existing Incular default is shared layers, unlike
Flutter, because the retained painter still avoids rerunning the
unchanged tile ([2, 1] in all tested modes). A custom delegate's setting
remains authoritative. The mounted test verifies the two tile positions,
layer identity across invalidation, and per-tile painter counts, not a
GPU timing benchmark. No original registration changes disposition.
