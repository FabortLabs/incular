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

## Pointer eligibility and inertia cancel

All five pinned originals passed. A hold leaves the child hittable,
whereas recognition of a touch drag suppresses new child hits until
the drag is disabled or ends. Turning drag off in the mounted view
restores hits immediately and prevents later movement of the stale
contact from scrolling. A ballistic blocks the child's hit region
until its real motion ends (:754, :775, and :799).

Previously only ballistics turned off child hit testing. A recognized
physical drag now does so as well when in bounds. A real bounce and
return on one held contact confirms that leaving the extents restores
child hits for the rest of that drag; it does not rearm the gate on
re-entry. The scrollable itself stays available to handle its own
gestures.

Position listeners see both the held drag and the wheel report the
non-idle direction for forward and reverse scrolls (:577). An actual
1000 px/s fling canceled after 200 ms stays at 344.0642 px within
0.0001, including after another 4.8 s (:1462).

## Pointer device policies

The four original cases passed in all ten variants. The native
viewport handles an unknown device by default, ignores a mouse
unless allowed, and gives an allowed mouse the same 200 px move
and exact return to zero on Android, iOS, and macOS (:1191, :1230,
and :1310).

Changing inherited drag devices from mouse to stylus on an already
scrolled lazy list keeps the same attachment and its 100 px offset.
A subsequent mouse drag leaves it at 100, and a stylus drag advances
to 200 (:1261). The test dispatches each physical device kind rather
than asserting only that the configuration contains the right enum.

## Local Scrollable behavior

Both pinned originals passed. A low-level Scrollable can now provide a
local behavior to the viewport using its controller without replacing
the inherited policy of differently owned nested scroll views. Starting
with an empty device set or with no override rejects the initial mouse
gesture. Enabling mouse input allows a subsequent physical drag to move
by exactly 200 px. The native test also verifies that the same implicit
controller and attachment survive the update and a second rebuild at
the new offset (:1578 and :1650).

A raw Viewport itself defers to its children. When returned directly to
Scrollable, it now receives Scrollable's hit policy, opaque by default,
so an empty-content region still accepts a valid drag. That policy does
not change standalone Viewport. Native scroll-intent, wheel, and touch
targets pass. A separate comparison confirmed the existing semantic
reveal suite has the same four failures at the prior published commit
and with this change; those are tracked in the follow-up reveal audit.
