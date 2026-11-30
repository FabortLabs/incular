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


## Mounted ListView controls

Flutter's explicit ListView drag control reaches 4,000 px and puts
Massachusetts at (400, 100), where a second tap reaches that row.
Incular already matched the CustomScrollView version but its ListView
went to 4,760 px: the gesture wrappers hid the rows' exact declared
heights from the static prefix. A gesture wrapper passes its constraints
and size through unchanged, so trailing geometry can use the declared
extent without speculative builds. The native ListView now matches the
drag, visible row location and both tap targets.

Three additional mounted ListView controls pass on both sides: each
non-null divider occupies an actual between-item slot with no trailing
divider, itemExtent = 30 gives each 20/30/40-declared row a 30px text
bounds height, and rebuilding a separated list preserves each keyed
item's independently allocated mounted value. The analogous original
SliverList.separated case passed only on Flutter; that constructor and
its indexed separator behavior remain open.

The three focused suites passed all 59 tests. The wider list target
retained exactly the same 31 older failures.
