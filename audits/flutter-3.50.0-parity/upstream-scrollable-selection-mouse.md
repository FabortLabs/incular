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

All five probes initially failed at those points. The four edge-scroll
probes are still explicitly ignored on normal runs pending implementation
and are not counted as paired. The restoration probe passes normally
after the fix below, alongside the six in-viewport comparisons.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/scrollable_selection_test.dart \
  'select to scroll forward' 'select to scroll backward' \
  'select to scroll forward - horizontal' 'select to scroll backward - horizontal' \
  'preserve selection when out of view.'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_scrollable_selection_mouse -- --test-threads=1 --ignored
```


## Preserve an offscreen selection

For :742, the mounted native row now retains the 2–4 range across
both scroll-away-and-return sequences, even when it is past the cache
window. The same row is parked, not painted in the viewport or remounted
on return. Read-only selection uses the existing automatic keep-alive
protocol and holds leases for at most the two endpoints, not every
crossed row. Clearing the selection releases the lease, allowing the
row to be evicted normally on the next scroll-away. This covers the
default automatically retained lazy list; it does not override an
application that opts out of automatic keep-alives. The four separate
auto-scroll cases remain unpaired.

The target passed seven tests with the four known edge cases ignored;
19 adjacent selectable-region edge and handle regressions also passed.
