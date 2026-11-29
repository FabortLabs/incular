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

The five probes are retained, explicitly ignored on normal runs
while implementation is pending, and not counted as paired. With
them enabled the focused run fails all five at those points; the six
in-viewport comparisons still pass.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/scrollable_selection_test.dart \
  'select to scroll forward' 'select to scroll backward' \
  'select to scroll forward - horizontal' 'select to scroll backward - horizontal' \
  'preserve selection when out of view.'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_scrollable_selection_mouse -- --test-threads=1 --ignored
```
