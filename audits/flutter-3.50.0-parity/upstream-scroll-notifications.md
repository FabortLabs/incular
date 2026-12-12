# Scroll notification geometry, depth, and routing

Pinned Flutter 3.50.0 `widgets/scroll_notification_test.dart:10,72,115,172,218`
passed on Linux. Three originals have mounted native counterparts:

- Initial layout and later content resize dispatch exactly one metrics
  notification with the current extent snapshot. Ordinary touch sends
  Start, UserScroll, Update, End, and idle UserScroll, with no metrics
  publication. Identical relayout sends nothing.
- An inner viewport's five notifications reach inner and outer listeners
  with depths 0 and 1 respectively.
- The same five arrive at the home listener when the nested view is
  hosted by a mounted WidgetsApp.

Shrinking the content from 1,000px to 500px after a 10px touch used to
emit an extra Update of -10px. Flutter corrects the attached position's
pixels during layout without reporting user activity. Incular now also
treats this as a metrics change rather than a scroll update, while
retaining direct unattached controller behavior and deferred jumps.
All 34 adjacent focused widget tests and 35 scroll core tests passed.
The wider list target still has 38 older failed assertions, with no
new failures; the former prototype test is green.

## Initial payload and observer gaps

The basic lifecycle and observer registrations also require drag
details on Start, Update and End. Native updates expose a local
pointer position, but the other lifecycle details and full positions
were missing. The observer descriptor also did not install a retained
subscription scope. The following batches address both gaps.

## Observer lookup and listener lifecycle

A mounted ScrollNotificationObserver now publishes its nearest retained
state to descendants. It delivers the same Start, UserScroll, Update,
End, and idle sequence without blocking the next ancestor. Layout
metrics become a zero-delta Update for observer subscribers only, while
outer listeners still see Metrics. The first layout of a viewport
created by a Builder now refreshes its routed subscriptions before
publishing metrics, instead of missing that initial event.

An observer keeps listeners across a compatible child rebuild, and
dropping a registration before its turn removes it from that dispatch.
The 38 focused native tests passed. The next slice checks the observer's
original drag-details assertions as well.

## Physical drag payloads

Both the direct listener and mounted observer now receive the actual
accepted touch: Start at (100, 100), Update at (90, 90) with gesture
delta (0, -10) and scroll delta +10, and a depth-zero End with zero
velocity. After removing the observer subscriber the second gesture
reaches only the parent listener. The two pinned original cases are
now paired.

Starting a ballistic run does not close the live bracket on pointer
release. The separate pinned probe `scroll_ballistic_drag_details_test.dart`
and its native equivalent both reach 160px at release, move farther
under physics, then see one End with no drag details. An ordinary
programmatic jump has no drag payload, even when triggered from a
direction listener inside an active drag.

The metadata is attached only to the activity or gesture update that
owns it. Trackpad physics keeps the same recorded release velocity.
The focused widget controls include the trackpad, sliver group,
layout notification, and new payload targets.

## Scrollbar thumb drag

The last original case uses a neutral RawScrollbar on an 800×600
viewport with 1,200px of content. Touch down at (797, 45) sends Start;
two 10px moves send Updates at exactly 20px and 40px; release sends
one End at 40px. Before the fix the first update was 20.000002px,
even though the conversion was an exact 2:1 ratio.

Raw and implicit scrollbar conversion now multiplies the track
distance by the scroll range before division, narrowing only the
final value to f32. The pinned original and all 58 targeted native
notification and scrollbar tests passed. All six registrations in
the original notification file now have paired native evidence.

## Typed geometry notifications

The authored `typed_scroll_metrics_notifications_test.dart` verifies
that a typed metrics listener receives the initial 1,200px extent and
the later 600px extent, but none of the five touch activity events. Its
true return stops only metrics from reaching the outer listener. A
typed scroll listener and the outer untyped listener still receive
the same complete touch lifecycle.

Native `ScrollMetricsNotification` carries the metrics snapshot and
viewport depth independently of `ScrollNotification`. The previously
available normalized `on_notification` callback still receives both.
Converting a metrics event for an observer retains its depth and
snapshot, with no drag payload. Flutter's synthetic update has a null
scroll delta; the existing normalized native stream represents that
as zero, without claiming actual movement. The pinned authored case
and 62 focused native tests passed; this adds no registration credit.

## Direction, cancellation, and a ballistic handoff

The authored reversed-axis control follows the physical finger in both
axes, with scroll positions 122, 144, 166 vertically and 78, 56
horizontally. It records one direction event before the first Update and
idle after End. A stationary sample before release makes the motion
pause explicit, rather than treating a late release event timestamp
as a substitute for elapsed sampling time.

An accepted touch cancel is not the same as tearing down an unaccepted
stream. Flutter's accepted recognizer sends the real drag end sample:
the slow cancel closes at offset 78 with zero velocity, position (50, 52),
then idle. A fast cancel at offset 160 instead enters the same ballistic
handoff as release; the only End arrives after settlement and has no
pointer payload. Incular previously dropped the slow cancel's details
and ended a fast cancel immediately. Both now use the accepted end
sample; teardown without a gesture sample remains distinct.

Five pinned authored cases passed. The three adjacent native targets
passed all 44 tests. Six older list controls now assert the actual
direction/update/idle lifecycle while retaining their physics checks;
the wider list target now has 68 passes and the same other 32 failures.
No registration credit was added for authored controls.

## Jumping while a finger is down

The pinned `scroll_view_test.dart:1005` scenario first has an accepted
touch drag. Calling jumpTo(550) closes that drag with End and idle,
then publishes the separate Start, Update, End bracket for the jump.
The same pointer can move again without changing pixels or emitting
another scroll notification. Before the fix it published only Update
inside the live drag and let the next pointer move scroll again.

A public jump now invalidates the active attached touch's ownership.
A retained pointer captured before that jump cannot resurrect its
drag on later moves. A contact that has already been released is
tracked separately from a pointer still down, keeping the independent
ballistic behavior and existing driver tests intact. The reentrant
direction-listener jump also no longer applies a stale drag sample.

The original Flutter case, 88 adjacent widget checks, and 32 scroll
core checks passed. The wider list suite retained the same 31 older
failures and added none.

### Older viewport test expectations

The pinned direction and ballistic detail probes were rerun. A drag
publishes its first user direction before the first update or outward
overscroll; velocity does not create a fresh direction event; the final
End precedes the idle event. Twelve older native checks for taps and drag
competition, layout shifts during a drag, and boundary flings now assert
the complete event sequences rather than the older direction-free ones.
The three hard-boundary controls also independently require the correct
positive or negative direction followed by zero. Offset, geometry, no-
movement and end-of-animation assertions are unchanged. The larger list
target moves from 69 to 81 passing tests; 19 expectations remain open.
This backfill adds no original-suite credit.

Eight activity-ownership checks now also include direction and idle:
a captured replacement or unmount closes its own bracket, while a
stale drag or fling driver cannot close the new one. The update-listener
checks still independently verify that later ticks cannot overwrite
the replacement offset. The complete focused viewport target is now
89 passing and 11 remaining nested-drag expectations.

The remaining eleven checks exercise Incular's ordinary nested viewport
drag cascade. The viewport that owns the finger publishes direction
and idle, even at a hard boundary. Ancestors receiving only leftover
movement keep their original Start/Update/End traces without emitting a
second gesture direction. Replacement, scroll-axis mismatch, and
reentrant jump assertions are preserved. The separate pinned Flutter
NestedScrollView direction registration and reentrant jump probe were
rerun, without treating ordinary nested viewports as that coordinator.
The entire focused viewport list target now passes all 100 tests,
alongside 29 primary-controller and notification tests.
