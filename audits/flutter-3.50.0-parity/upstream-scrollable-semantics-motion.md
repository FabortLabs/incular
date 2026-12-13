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

:450 now pairs. The native ListView uses the open builder with no
item count and fixed 20-pixel children, plus Flutter's drag-start policy.
Before the repair, the semantic tree leaked the viewport driver's internal
finite slot limit (85,898,035,200 px) while the controller's public metrics
were already infinite. The semantic node and its advertised actions now
share one public metrics snapshot. The same node reports an infinite
maximum and offsets 0, 394.3, and 788.6 after the two original touch
flings, without eagerly constructing the list. In a separate native
control, a builder returning None discovers its real 600-pixel end,
retains the same node, and withdraws the forward action at that end.
The exact Flutter test and 11 focused native scrolling and tooltip
semantics checks passed.

:183 now pairs; see Scrolling before dimensions are exposed below.

The nine adjacent reveal tests and 14 focused list, cache and viewport
tests passed. A separate legacy list integration target had exactly
the same 39 failures, with identical assertion payloads, before and
after this change (60 pass in each run). Most expect an event sequence
without `UserScroll`. Those failures were not changed or counted
as evidence of parity.

## Shared paint, pointer, and accessibility geometry

The pinned authored `scroll_paint_hit_semantics_clip_test.dart` uses a
100×100 viewport and three 40px rows at device pixel ratio 1. At scroll
20 the first row's paint origin is -20px, its accessible rectangle
starts at y=0 and is 20px high, and tapping its visible part still
reaches the first row. The last row is clipped to 20px before scrolling
and is wholly visible afterward. All three labels retain their node
identities. The scroll node reports a structured position of 0 then
20 with extents 0–20, not a display value containing an encoded ratio.

The native control now asserts those same bounds and identities from
the actual graph, keeps the paint and hit assertions, and checks that
the pictures are reused without building more rows. The previous
debug-string expectation predated the structured scroll fields.
The pinned probe and all 21 sliver semantics controls passed. The list
target recovered this one control and retained its other 31 failures.
This is an authored comparison, not an upstream registration.

## Scrolling before dimensions are exposed

The pinned :183 original and an authored transition probe both passed.
The native mounted custom position has a real 1800 px range; it is not
a zero-range placeholder. Its accessibility node keeps the implicit
scrolling flag and up-swipe action while omitting the numeric metrics
and absolute scroll-to-offset. The authored Flutter probe verifies the
up-swipe independently because the upstream matcher tests the exact
action combination. Revealing dimensions and jumping to 40 px fills
in the metrics and absolute action on the same semantic ID. Native
dispatch then moves to the requested 60 px, but rejects a stale
absolute request when the position defers dimensions again, even
before the semantic update is published.

The 25 attachment and 15 focused Runtime checks passed. Attachment
controls distinguish a genuine measured zero range from the geometry
left by a detached controller and from provisional page dimensions.
