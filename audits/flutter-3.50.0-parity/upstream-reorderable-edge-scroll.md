# Reorderable drag edge auto-scroll

The unchanged `widgets/reorderable_list_test.dart:1741` passed in the pinned
reference. Incular's native `reorder_edge_autoscroll_uses_velocity_and_keeps_proxy_at_the_pointer`
drives the mounted sliver with real pointer events and a deterministic clock.

With ten 100-pixel rows in a 600-pixel viewport, moving the first row
500 pixels only touches the boundary and does not scroll. Moving it
another 50 pixels initiates scrolling. A velocity scalar of 20 advances
240 pixels across twelve ticks; a scalar of 5 advances 60 pixels across
three ticks. The exact 4:1 ratio matches the reference. Native controls
also verify the reversed viewport, a zero cache extent, stable proxy
position and mounted identity while its initial slot is offscreen,
termination on release, disabled velocity, and refusal by never-scrollable
physics.

Both list surfaces default to Flutter's scalar of 50. The native edge
driver uses the same 20-pixel limit per step and rounded duration, and
shares the viewport position's scroll activity so the normal scroll
listeners observe movement. All 34 focused reorderable tests passed.
