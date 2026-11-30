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
