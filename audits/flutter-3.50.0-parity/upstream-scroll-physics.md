# Pinned Flutter scroll physics

Reference: `packages/flutter/test/widgets/scroll_physics_test.dart`.
Focused native targets: `incular-scroll --test flutter350_scroll_physics_boundaries`
and `--test physics_audit`.

## Boundary primitives

Five original registrations passed. Ordinary bouncing permits
selection-edge scrolling; page snapping prohibits it, including with
clamping bounds (:33). With a 100 px viewport and 20 px of existing
overscroll, easing by 10 px produces just 4.212 px of motion in either
direction (:179). Inside the extents, both directions pass through
unmodified (:198). The resistance function matches the three literal
samples each for normal and fast rates (:287).

A redundant clamping boundary call carries the original physics,
position metrics and proposed pixels in a typed Rust error (:302).
The direct boundary API also covers crossings of either edge, outward
movement already beyond either edge, and gradual inward recovery.
Bouncing does not reject boundary movement. This boundary query is
distinct from the existing bounded raw-delta convenience helper.
