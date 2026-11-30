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

## Follow-up: published bounds after a cache-window relayout

Rechecking the earlier native suite found four failures on the prior
published master. Three initial assertions were using the raw layout
coordinate as the published accessibility coordinate after clipping
was intentionally introduced. The tests now assert both independently:
a partially visible row keeps its original 40 or 100 px layout size,
but its projected bounds are intersected with the viewport. ShowOnScreen
continues to reveal the whole retained target, using the same node ID.

With a centered viewport and zero cache, the negative leading and
trailing cases also exposed a real stale-projection bug. The controller
offset and retained row geometry moved to the intended location, but
projected bounds stayed at the previous clipped rectangle. Scroll-driven
cache relayout now marks affected semantics bounds explicitly; it no
longer depends on the separate compositor pass seeing the transform
change. Both negative cases now republish full 100 px bounds on the
same frame.

The five relevant pristine Flutter originals passed again, along with
all nine native reveal cases, eight viewport ShowOnScreen cases and
three semantics cache controls. These are repairs to existing paired
evidence, not new registration credit.
