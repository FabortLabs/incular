# Scrollable accessibility reveal

Nine registrations in pinned `widgets/scrollable_semantics_test.dart`
passed on both engines. Each native fixture mounts the real retained
viewport and sends the accessibility action to the actual child node,
then verifies the viewport or child geometry after layout:

- :233 reveals the first 40 px row in an 80-row list, from offset
  20 to 0.
- :276 and :339 place the first item exactly 56 px below the viewport
  origin in the presence of either a fixed pinned header with a sliver
  list or a collapsing 56–256 px pinned header with individual slivers.
- :622, :644 and :666 cover a 200 px viewport and 100 px rows.
  A start offset of 50 moves to 0 for the leading item, 100 for the
  trailing item, and remains 50 for the already fully visible item.
- :745, :767 and :789 repeat those movements with a viewport centered
  on sliver 5, a zero cache extent and a start offset of -250. The
  resulting offsets are -300, -200 and -250 respectively.

The native comparisons additionally check the retained node identity
and that a revealed row's rect does not change height or become a
different accessibility target. No implementation change was needed.
