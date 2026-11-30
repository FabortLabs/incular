# Finite ListView builders and separators

The four pinned originals at `widgets/list_view_builder_test.dart:237,
333,372,411` passed in Flutter and the native tree.

- The fixed 300px rows build exactly [0, 1, 2] at zero, then only
  [3], [4], and [5] at offsets 150, 600, and 750 respectively.
  Visible rows are distinguished from merely cached rows.
- Zero or one item produces no separator. At two items there is
  exactly one; at 25, the viewport has five visible separators
  between its six visible items, with none after the last.
- The accessibility count is 0, 1, 2, 3, 4 for those item counts,
  not the number of alternating physical slots. An authored pinned
  comparison also verifies that separator labels remain accessible
  without item indices. Only items are indexed, consecutively.
- A shrink-wrapping list inside a SingleChildScrollView relayouts
  from 35px to 70px when a second 35px row is added. Both rows
  remain mounted at their real positions.

Incular previously exported three accessible items for a two-item
list because it counted the separator slot and restored its index
via a fallback. The viewport now remaps physical slots to logical
item indices and keeps separator semantics unindexed, leaving paint,
hit testing, and widget keys unchanged.

All 27 focused native tests passed. The 31 existing broader-list
failures were unchanged and were not credited.

## Open-ended builders

The original mount/dismount smoke test at :11 passed in Flutter.
It deliberately omits the item count and allows an unbounded
builder. A fixed substitute count in native code would not pair
that contract; the registration remains open.
