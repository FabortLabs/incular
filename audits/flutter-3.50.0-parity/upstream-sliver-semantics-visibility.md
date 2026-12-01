# Sliver visibility, pinned headers, and semantic paint order

All eight original registrations in `widgets/sliver_semantics_test.dart`
passed on pinned Flutter 3.50.0. The offscreen case (:246) was previously
counted; these regression fixtures compare the other seven as well.

- At offset 300 in a 200 px viewport, Items 1 and 2 are visible, cached
  Items 0 and 3 are hidden, and no other rows appear. The pane has
  implicit scrolling and both vertical directions plus ScrollToOffset.
- At offset 280 in a 600 px viewport, a pinned header covers the
  leading row of either a lazy SliverList or several box adapters.
  The first row is retained but hidden, rows 1–3 stay visible, and
  cached rows 4–5 are hidden. All four combinations of list/adapters
  and forward/reverse matched, including the reverse traversal order.
- For the centered viewport, offsets 280 and -880 cover the first
  forward and backward row respectively. Only the active header is
  published, and going backward reverses the pane's reading order.
- At offsets 0, 200, and 100, the persistent header stays visible
  outside the scrolling pane, with its own tag and route/heading
  semantics. The pane's actions and exact visible/cached rows match.
  The original assertion omits an explicit tag comparison in two
  states; the supplemental reference probe checks the tag directly
  and confirms that a persistent delegate always sets it.

The inverse hit-test list was wrong in Incular: a synthetic scrolling
pane used its reading order for point dispatch, losing the viewport's
physical sliver order. The pane now ranks actual retained children by
their sliver paint order, without changing geometry-based reading order
or logical scroll indices. Excluded headers stay outside the pane.
The supplemental Flutter and native tests toggle FirstIsTop →
LastIsTop → FirstIsTop in the same widget and confirm that, with an
explicit semantic text direction, reading order stays Item 0–4 while
inverse hit-test order changes 4–0 → 0–4 → 4–0.

The scroll scaling regression now checks both the moving, unclipped
widget rectangle and the published accessible rectangle clipped to
the viewport. It still verifies that compositor-only scrolling neither
relays out nor rebuilds and leaves 128 static siblings unchanged.
Fifty-eight focused native checks passed across six targets, together
with the eight originals and two supplemental Flutter checks.

## Mounted point dispatch across a pinned header

A supplemental probe dispatches real semantic tap actions with the viewport
at offset 150. The pin occupies (0, 0)–(800, 56). The first 200px row still
has an accessible exposed strip at (0, 56)–(800, 150). Flutter and Incular
published those exact world-space bounds. A point at (20, 25) runs only the
header callback; (20, 80) runs only the row callback; (800, 80) is outside
both. The pinned Flutter probe and 25 focused native runtime tests passed.
This is additional validation, not another upstream registration.
