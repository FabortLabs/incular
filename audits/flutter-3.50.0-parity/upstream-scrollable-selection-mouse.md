# Mouse selection across lazy scrollable members

The six pinned originals in `widgets/scrollable_selection_test.dart`
(:106, :155, :197, :254, :304, :376) ran unchanged, one case per
registration. The assertions concern paragraph selection, not the
Material wrapper used by Flutter's fixture. Incular uses only a
neutral `SelectableRegion` and a lazily built 100-item `ListView`,
with a real mouse contact routed through the runtime.

| Gesture | Native behavior matched |
| --- | --- |
| Single click + drag, both axes | Carries a base at byte 2 in the first paragraph; selects exact typed-endpoint ranges in each subsequent item. Intermediate items are selected completely. |
| Double click + drag, both axes | Initially selects the word `Item` (0–4). Moving to the gap extends to include the space (0–5); moving across items preserves the correct full/intermediate vs. partial/last ranges. |
| Triple click + drag, both axes | Initially selects all of item 0 and nothing from item 1. Crossing item boundaries selects complete paragraphs, including intervening rows. On the horizontal list, the same behavior occurs with the pointer 50px below the target line. |

The tests read the individual retained paragraph selections with their
base and extent, not just a highlighted or copied substring. The
fixtures use ASCII, so native UTF-8 positions equal Flutter's UTF-16
offsets. A control verifies these mouse drags never scroll the list
while inside the viewport. Native row sizing and font are not
compared, and edge-driven scrolling is a separate set of registrations.

All six focused native tests passed:

```sh
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_scrollable_selection_mouse -- --test-threads=1
```

## Verified failures at viewport edges and after eviction

Five more pinned originals (:438, :557, :619, :681, :742) passed.
The four real native edge drags have the same scroll extents (4200
vertical, 2080 horizontal) and both relevant directions. All leave
the scroll position unchanged when held just inside the viewport.
Once held past the viewport, Flutter advances on successive frames;
Incular remains at 0, 4000, or 2080 instead. Because the first
movement check fails, later endpoint ranges are not yet observed.
The fifth probe selects byte range 2–4 in row 50 and then makes that
row leave the viewport. Returning to it yields no retained selection
instead of the prior range.

All five probes initially failed at those points. They now pass normally
after the independent restoration and mouse-driven auto-scroll fixes below,
alongside the six in-viewport comparisons.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/scrollable_selection_test.dart \
  'select to scroll forward' 'select to scroll backward' \
  'select to scroll forward - horizontal' 'select to scroll backward - horizontal' \
  'preserve selection when out of view.'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_scrollable_selection_mouse -- --test-threads=1
```


## Preserve an offscreen selection

For :742, the mounted native row now retains the 2–4 range across
both scroll-away-and-return sequences, even when it is past the cache
window. The same row is parked, not painted in the viewport or remounted
on return. Read-only selection uses the existing automatic keep-alive
protocol. Clearing the selection releases its leases. This covers the
default automatically retained lazy list; it does not override an
application that opts out of automatic keep-alives.

The target passed seven tests with the four known edge cases ignored;
19 adjacent selectable-region edge and handle regressions also passed.


## Mouse selection scrolls the intended viewport

The runtime now advances a viewport while a captured mouse drag is
held beyond its edge. The originating live viewport owns the motion;
the widget tree rejects snapping page physics and positions that
refuse user offsets. The driver caps the overdrag at 20 logical
pixels per 33 ms step. Each frame lays out the newly visible items
before extending the selection. The driver stops when the pointer
returns inside, the viewport reaches its bound, the pointer releases
or cancels, or application code takes over the scroll activity.

The original :438, :557, :619 and :681 now pair in both axes and
directions. The native tests verify no motion inside, successive
steps outside, the exact ends (4200 vertical and 2080 horizontal)
and the correct directed ranges on the last/first actual paragraphs.
They exercise real virtualized rows, not synthesized selections.

Five unchanged original controls also passed on pinned Flutter and
the native runtime:

| Original | Behavior |
| --- | --- |
| :1506 | NeverScrollableScrollPhysics leaves the offset at zero. |
| :1562 | A snapping pager stays on page zero while allowing selection in its text. |
| :1613 | A plain horizontal list still auto-scrolls. |
| :1661, :1667 | A same-axis inner list scrolls, while its snapping parent stays on page zero, on both axes. |

An additional reference and native fixture release the pointer while
there is substantial scrollable extent left. Both settle within one
more capped step and then remain stationary. The pinned Flutter
tester can finish a scheduled leg even after release; native closes
the driven activity immediately. This tests termination, not exact
per-frame timing of the released leg. It adds no registration credit.

The final focused run passed 17 mouse/list tests and 17 adjacent
selectable-region/handle tests. Keyboard and touch-handle edge
auto-scrolling require separate verification.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/scrollable_selection_test.dart   'automatic edge scrolling respects NeverScrollableScrollPhysics'   'paged scrollable does not flip pages during selection, but text still gets selected'   'mouse selection drag still edge auto-scrolls a non page-snapping scrollable'   'vertical ListView inside a PageView still edge scrolls during selection'   'horizontal ListView inside a PageView still edge scrolls during selection'
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe selection_edge_scroll_release_test.dart
cargo test --locked --offline -j1 -p incular-runtime   --test flutter350_scrollable_selection_mouse --test flutter350_selectable_region_handles   -- --test-threads=1
```

## Retain the middle of a selection, not just its endpoints

A pinned design-neutral probe selects `em 0Item 1Item 2Ite` across
four adjacent lazy rows, then scrolls far enough to discard an adjacent
unselected row. The same four Flutter paragraphs keep their ranges and
return without remounting in both ListView and a two-dimensional
viewport. Clearing while parked releases all four without moving
the scroll controller.

Incular previously held leases for the two endpoint paragraphs only:
the first middle row was unmounted and its selected text was lost.
The runtime now acquires one lease per selected paragraph inside an
automatic keep-alive scope, reuses existing leases, and releases any
paragraph that leaves the range. The two mounted native checks preserve
all four ranges, the combined selected string, and element identity
through an offscreen round trip. An unselected row is still evicted.

The pinned two-dimensional fixture excludes the parked cells from
semantic visitation but still hits their stale former positions. The
one-dimensional fixture does not. Incular intentionally excludes
parked rows from mouse hit testing in both viewports, so the invisible
text cannot intercept a pointer. These are authored checks, not extra
upstream registrations.

A longer native control holds a real drag below the viewport until
all 64 rows are selected, then reverses direction and shrinks to
three rows. Mounted rows are 18 initially, 64 at the long selection,
18 after contracting, and 18 after clearing and jumping to the
opposite end. An interior parked row still contributes to copied text
when selected and is evicted when the range no longer includes it.
All 47 focused scroll selection and keep-alive tests passed. Elapsed
time is logged only as a diagnostic, not a machine-dependent gate.

## Canceling an active mouse selection

The neutral pinned probe starts a real read-only selection at offset
2 in a lazy list, then scrolls by holding the mouse beyond the bottom
edge. Cancel is different from release: Flutter stops the scroll and
reports absent selection exactly once. Later frame ticks neither scroll
nor report selection; a fresh click at offset 2 on row 4 emits a new
collapsed selection. Incular previously stopped scrolling but retained
the canceled range (2–88 in the native run).

The active mouse selection now clears on pointer cancellation before
raw handlers can consume the event. This does not clear a touch long
press: the pinned Android control keeps the word and sends no content
update after cancel, as does the native control. The original Flutter
touch-spy registration (:891 in `selectable_region_test.dart`) passed
again, but remains partial for the custom selectable event payload.
The two authored probes do not add original registration credit.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe selection_edge_scroll_cancel_test.dart
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_scrollable_selection_mouse \
  --test flutter350_selectable_region_handles --test text_long_press \
  --test flutter350_editor_pointer_selection -- --test-threads=1
```
