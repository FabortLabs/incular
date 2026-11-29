# SliverAnimatedList sizing by the explicit animation builder

The grouped Flutter 3.50.0 originals `initialItemCount` and `insert`
at `packages/flutter/test/widgets/animated_list_test.dart:178,206` passed
on the pinned runner. The native fixtures mount a real CustomScrollView:

- Initial rows arrive with completed animation value 1, and the builder's
  100 px rows occupy y=0–100 and y=100–200. The default duration is 300 ms,
  matching the pinned AnimatedList constant.
- A 100 ms insertion grows the explicit size-transition builder through
  0, 50, and 100 px. Adding two more rows at the front produces the same
  animation on each, while the previously mounted row remains at 100 px
  and becomes logical row 2. Final bounds are consecutive 100 px intervals.

Previously, the sliver multiplied an estimate by the animation value and
imposed it as a fixed layout constraint, even for builders that sized
their own widgets. It now measures those builders' actual heights. The
animation-blind convenience still supplies automatic scaling for the
transition; its resting rows also keep their measured sizes.

## Batch edits and composition

The grouped originals at :283, :336, :411 and :460 also passed. The
native controller now starts a batch on a single frame clock, maps
logical indices past still-outgoing slots, and retains each explicit
removal builder while its animation runs. The native checks exercise
0/50/100 px batch insertion, the shrinking outgoing row in front of two
live rows, three independent 50 px outgoing rows during a bulk removal,
and correct offsets before, during, and after removal when two 100 px
rows in a separate sliver precede the animated list.

## Keyed child lookup

The original :11 and grouped :510 passed on the pinned runner. A native
viewport replacement does not call the key lookup on initial mount; it
calls it for already materialized keys when the delegate is replaced.
A separate native case reorders the live data while an earlier physical
slot is still animating out. The callback maps live logical indices
past the outgoing slot. The real row bounds move and the existing
element identities survive, including after the removal finishes.
