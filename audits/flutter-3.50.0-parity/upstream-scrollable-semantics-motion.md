# Scrollable accessibility during motion and lifecycle changes

Pinned `widgets/scrollable_semantics_test.dart` :42, :399, :450, :511
and :536 passed. The following are paired with mounted runtime tests:

- :42 drives repeated touch gestures (200 px at 1,000 px/s) at both
  boundaries and in the middle of the list. The same semantic node
  advertises absolute offsets throughout, offers each physical
  scroll direction only when it can move toward that edge, and
  never advertises horizontal actions on this vertical list.
- :399 replays the actual samples, timing and pinned test font. The
  range is 0–520 px and the two flings settle at 394.3 and 520 px,
  with the associated changes in available actions.
- :511 checks that items 1–3 are already published and visible while
  the original pointer is still down.
- :536 checks off, on, off and on. Disabling clears all nodes. Both
  enabled states contain one viewport boundary and scrolling pane,
  two visible LTR labels, and the third label retained but hidden.

The old variable-row ListView published a maximum of 1,166 px at
rest for the known 520 px range in :399. A ListView without supplied
item extents now uses the existing SliverList measured-child estimate
instead of assigning its lookup seed to every unmeasured row. Explicit
item extent descriptors still specify their own range. This changes the
same range consumed by touch physics and the accessibility graph.

:450 is not paired. It supplies no item count and requires an infinite
maximum, including after 394.3 and 788.6 px touch flings. The available
Incular ListView constructors require a finite count, so a large finite
stand-in would not satisfy the configuration or the reported range.

:183 also passed in Flutter and remains open. It substitutes a custom
scroll position that hides its dimensions specifically during semantic
collection, then asserts implicit scrolling is still flagged but no
directional or absolute scrolling actions are supplied. Incular's
retained controller does not expose this custom position hook. A
normal zero-range viewport is not the same scenario.

The nine adjacent reveal tests and 14 focused list, cache and viewport
tests passed. A separate legacy list integration target had exactly
the same 39 failures, with identical assertion payloads, before and
after this change (60 pass in each run). Most expect an event sequence
without `UserScroll`. Those failures were not changed or counted
as evidence of parity.
