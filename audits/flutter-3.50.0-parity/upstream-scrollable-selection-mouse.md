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
