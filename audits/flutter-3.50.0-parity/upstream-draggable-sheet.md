# Draggable sheet geometry and controller ownership

The pinned Flutter registrations at :125 and :143 verify that a 125 px
upward touch drag grows a 150 px sheet to 275 px in an 800 × 600 viewport
whether its maximum fraction is 0.6 or 1.0. The native test drives real
runtime pointer samples and verifies the retained child bounds: top
450 → 325 px, bottom fixed at 600 px. The original at :443 keeps the
initial 0.7 fraction even with snap enabled. All six Flutter platform
variants and the matching native platform matrix were exercised, with
actual layout checked at multiple frame times.

The public controller can now be supplied explicitly. It has one live
sheet owner, so a second sheet is rejected without redirecting the handle.
After disposal the same controller can attach to a replacement and a
jump to 0.6 produces a 360 px child. The pinned :1104 and :1296 both
passed, and native tests use mounted sheets instead of simulated
controller ownership.

Flutter :1619 verified that a drag with NeverScrollableScrollPhysics
does not change the sheet; replacing the physics lets the next drag
increase its height by 300 px. The native regression initially reproduced
the bug: it grew from 150 px to 450 px while disabled. The touch gesture
chain now excludes explicitly disabled positions, and the sheet delegate
also respects that policy for an already routed sample. The retained
fixture replaces the physics using the same attached controller, repeats
the touch, and verifies both geometry and controller measurements.

All five new runtime tests, 43 existing draggable-sheet checks, and 46
nested-scroll runtime checks passed. No performance comparison is implied.

## Programmatic extent

The pinned originals :1018, :1263, and :1548 passed. Native mounted checks
cover exact conversions (0.25 ↔ 150 px), a commanded height of 360 px and
a real drag back to 240 px. Explicit linear and interval curves are sampled
at their 50, 75 and 100 ms milestones: the interval leaves the sheet at
360 px halfway, then reaches 390 and 420 px. The existing curve-free native
API retains its original easing.

A real retained rebuild preserves a programmatic jump and animation,
and reset restores the initial fraction. An additional control checks
that a pristine sheet adopts a new initial fraction and that a same-value
programmatic command is still a takeover, so a later initial-property
edit does not move it. Re-scheduling a snap when the configured snap
targets change is a separate open behavior and is not counted here.
Eight focused runtime tests and 43 sheet controls passed.

## Touch release snapping

The exact original :602 passed on all six target platform variants.
The native touch test initially stopped at 0.90, because the mounted
release path bypassed the sheet's snap configuration. It now runs the
extent simulation on the frame clock. With 0.50 as the only supplied
snap fraction, stationary releases from 0.90 and 0.30 land exactly at
1.00 and 0.25, respectively. The mounted native platform matrix verifies
both fractional size and the corresponding 600 px and 150 px layout.

The runtime keeps the explicit snap duration, or uses a minimum speed
of 1,600 logical pixels per second in the default case. Endpoint samples
publish the actual configured boundary instead of rounding through a
fraction/pixel conversion. Touch motion, reset, and programmatic sizing
can supersede the sheet's internal motion. Nine focused runtime checks
and 43 sheet controls passed.

The exact upstream :1872 minimum-notification fixture passed on Flutter,
and was verified separately with mounted notifications below. The paired
count for this batch included only :602.

## Reconfiguring an attached sheet

All six pinned variants of :632 passed. The native reproduction follows
the same retained state through updated initial sizing (0.50 → 0.60),
a capped user drag to 0.90, a tighter maximum of 0.80 that retains
user ownership, and a subsequent drag to 0.60. Before the fix, enabling
snap left this last 0.60 unchanged. After the fix, a post-layout
callback uses the new geometry and moves it to 0.50; replacing the snap
points moves it back to 0.60 on the frame clock. Both transitions are
checked against the actual viewport and controller measurements.

The callback coalesces configuration updates, targets only a still-live
attached list, and only schedules movement after a user drag. Ownership
tokens stop stale callbacks on later gestures or programmatic takeover.
Ten focused runtime and 43 widget checks passed.

## Extent notifications from the mounted list

The pinned originals :1836 and :1872 passed. The native fling for :1872
already reached the exact 0.25 limit, but its listener received no event.
The actual attached list now supplies the bubbling route. Its last
notification contains exactly 0.25 (with no tolerance), matches the
150 px layout, and reaches both the list's listener and an enclosing
listener in order. An additional mounted check verifies depth zero
inside an enclosing viewport and one outside it, plus propagation
stopping at a consuming listener.

The :1836 native fixture sends the same real swipe before and after
replacing the list in a retained sheet. The close-on-minimum flag remains
false in both sets of extent notifications; the second is collected after
the controller moves back to the starting size and the old trace is
cleared. Thirteen focused runtime and 43 widget controls passed.

## Snap list validation and reset

Pinned :155 rejects a target above the maximum, one below the minimum,
and a repeated target. The strict native builder rejects all three
before a viewport is mounted, reports the offending index, additionally
rejects descending and non-finite values, and revalidates the list if its
bounds change. The existing permissive native `snap` convenience still
normalizes inputs; callers who want Flutter's validation use `try_snap`.

Both expansions of the original :466 passed. Native real touch input
snaps the sheet from 0.50 to 1.00, then either the public controller or
the mounted actuator resets it to 0.50. It stays at 300 px over later
frames rather than snapping again. Fourteen focused runtime and 44
widget checks passed.

## Controller size listeners

The pinned :1319, :1376 and :1423 registrations passed. The native
controller can register a listener before attachment. No event is sent
on the initial layout. Real touch samples report 0.40, then 0.45 and
0.50; a jump reports 0.60; four linear animation updates report
0.70, 0.80, 0.90 and 1.00; and a mounted actuator reset reports 0.50.

The same listener survives replacing widget parameters. Lowering the
minimum without changing the live extent produces no event, and a
parent resize that changes only pixels is also silent. Changing the
pristine initial fraction or tightening a minimum that clamps a
user-driven size produces exactly one notification. Seventeen focused
runtime and 44 native widget tests passed.

## Mounted interaction and rebuild controls

The four pinned originals :1072, :1663, :1708 and :1767 passed. Native
tests check that an ease-in-out-back curve can request a sample below
the initial minimum without stopping the animation before 0.60.
A real drag and released snap run across nine layout/tick frames
without rebuilding the sheet's child. Tapping the child's actual
control invalidates its retained builder and rebuilds once.

The controller-control fixture uses a raw tap to switch between two
public controllers. Only the new attached controller receives subsequent
size events. A pending animation from the previous controller becomes
interrupted, and unmounting the sheet similarly interrupts the new
pending driver. All 20 focused runtime checks passed. This covers the
number of child builds, not a CPU or GPU throughput comparison.

## Authored regression: leaving a reset actuator

A pinned Flutter probe moves a globally keyed sheet from actuator A
to a sibling with no actuator, then into actuator B. Both actuator
scopes stay mounted. The sheet and its list retain their identity,
0.80 extent, and 100 px offset when A broadcasts. After entering B,
only B can restore 0.50 and zero offset. The native reproduction
initially reset to 0.50 from A even after the move. Retained layout now
clears the old subscription when there is no current actuator and
does not resubscribe when the scope has not changed.

The authored Flutter probe, 21 mounted native runtime tests, and 44
widget tests passed. Flutter's mounted inherited notifier can
acknowledge a broadcast even if no descendant changes; the Incular
actuator's existing return value still reports a state change, not
broadcast acknowledgement. This comparison checks actual geometry
and consumes no original registration credit.
