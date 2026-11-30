# Pinned Flutter Scrollable touch physics

Reference: `packages/flutter/test/widgets/scrollable_test.dart`.
Native: `incular-widgets --test flutter350_scrollable_touch_physics`.

## Touch start and stationary thresholds

The six original registrations passed in all 11 selected variants.
Actual Android pointer events transfer every 0.5 px input immediately
(:296). On iOS and macOS, the first 3.5 px are absorbed, an extra
0.5 px breaks the threshold, and a deliberate 30 px start is preserved
in full (:310 and :340). A hesitant 10 px start advances by 3.5/3 px,
but the next 10 px and consecutive 0.5 px steps are not attenuated
(:358 and :379).

A zero-motion sample after 100 ms of quiet re-arms the threshold
without ending the original contact. The next three 1 px samples
do not move the scroll position; the fourth and fifth advance it
to 31.5 and 32.5 px respectively (:402). These are observations of
the mounted scroll controller after the actual pointer route, not
a direct invocation of the threshold function.

## Fling momentum and holds

All 11 original platform variants passed. The native rig sends 50
timestamped move samples per gesture and reads the live activity's
release velocity. On iOS and macOS, a same-direction second fling
exceeds 1100 px/s, while Android remains near 1000 px/s (:197 and
:217). A much slower third release decays below 200 px/s without
inheriting the carried velocity, and a reverse fling starts at
-1000 px/s (:230 and :254). A stationary 40 ms hold drops the prior
motion without moving the position (:274).

A leading overscroll starts at -200 px, rebounds, and stays at the
same partially recovered coordinate throughout a hold. Releasing
without a drag restarts the rebound and settles at exactly 0 (:169).
The native Runtime test also verifies frame demand: one frame is
enough while held, and after release two minute-spaced frames settle
rather than Flutter's three. Incular does not request the extra
stationary frame, so this original is a paired scheduling mismatch,
not a failure of the physical hold or rebound.
