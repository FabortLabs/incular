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
