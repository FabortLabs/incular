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

## Position reconfiguration

All five targeted Flutter references passed. Native viewport tests
run in `incular-widgets --test flutter350_scroll_physics_position`.
A fast 300 px fling with page physics collapses the 300 px nested
header, reaches the body, and settles both offsets within their
respective extents (:353). Equivalent resolved physics compare equal
without asking for a position update (:570).

For changed custom release physics (:439) and bounce deceleration
(:479), both implementations switch to the new physical behavior.
Native tests sample the changed release simulation, verify the
retained offset, and check that normal-to-fast deceleration shortens
travel. Incular keeps the same mounted position attachment when
updating physics; Flutter replaces its distinct ScrollPosition for
both changes. The rows are paired mismatches, not passes.

Flutter's :538 Dart covariant-parent case ran on the reference. The
Rust value type currently has no subtype parent graph to exercise
that path, so the native counterpart remains open.
