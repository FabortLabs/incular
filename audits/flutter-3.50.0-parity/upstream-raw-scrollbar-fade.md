# RawScrollbar fade and real pointer events

Reference: Flutter 3.50.0 at `ab2912035e160d9cad6306df307576da6128ebdb`.

Mounted native runtime tests drive a 20-pixel touch scroll in a 4,000-pixel
view. The 90-pixel thumb moves to y=3 and stays fully opaque while held,
including after six seconds. On release it stays at alpha 102 for 600 ms,
reaches alpha 79 halfway through the 300 ms reversed animation, then
disappears. Re-entering the track during that fade restores alpha 102 at
the original coordinates. Hover also works before the first scroll.

An authored Flutter test and a native red/green test cover a previously
missed transition: a programmatic scroll while the mouse is over the
track starts a new timer. A subsequent genuine hover inside the same
track cancels that timer without requiring exit and re-entry. Once the
pointer leaves, the timer and exact opacity curve resume. Incular had
ignored the second hover because the hit scrollbar did not change.

All four selected Flutter originals, the authored Flutter test, and 10
focused native tests passed. The original at line 728 constructs a hover
event but does not dispatch it; it is recorded as partial rather than
counted as proof of real hover routing. The authored test dispatches
actual pointer events and verifies their effect.

## Ordering when release and hover arrive before one frame

The unchanged :728 registration passed again. An exact native replay
without dispatching the fabricated mouse event keeps the 6 × 90 thumb
at (794, 3), alpha 102, both after the initial drag and at the first
frame three seconds after release. Those are the original assertions,
so the registration is paired. An authored extended check then
measures a difference: at the next two 150 ms frames Flutter samples
alpha 79 and no thumb, while native only arms its timer on the
first post-release presentation and starts fading 600 ms after it.

Four pinned authored cases distinguish no hover, a real mouse event
at x=790 outside the visible track, one at x=795 before release, and
one at x=795 after release. Only the last case keeps the thumb opaque
indefinitely. In the old native path the late real hover also faded:
its cancel was queued before the next tick noticed that scrolling had
already ended. Incular now records the scroll state before queuing
hover or exit, preserving the order of those two real input events
without inventing a timer or moving the thumb. The x=790 and
hover-before-release controls still fade. All 95 focused native input,
cursor, notification, and scrollbar/2D tests passed.

## Idle frame demand before the fade

The pinned authored scheduler probe requests no frames until the
600 ms fade timer expires. After 150 ms of fade the expected
alpha-79 thumb is painted; at 300 ms thumb ink is gone, although
Flutter's ticker still requests a terminal frame. The binder
settles once that frame is drained.

Native previously kept asking the host to draw while the timer
was simply waiting. Both explicit and automatic desktop scrollbars
now return one upcoming deadline separately from active animation.
The native tests verify no immediate frame at 599 ms, active frame
demand at 600 ms, the same fading ink, and no remaining wake at exact
completion. Hover cancels a deadline, exit can set a new one, and
removing the bar retires it. This reduces unnecessary frame requests
without changing native fade geometry or interpolation. All 99
focused native tests passed. This is an authored performance
comparison, with no new original-registration credit.

## Automatically installed desktop scrollbars

A pinned Linux ScrollBehavior installs the real RawScrollbar around
the scrollable. A second genuine mouse move in the same track cancels
the timer rearmed by programmatic movement. A hover immediately after
a content drag release also holds the thumb, without a frame in
between. The pinned thumb remains at (794, 3) with alpha 102 after
enough time for the uncancelled fade to finish.

Native's automatic overlay had both defects: unchanged hover targets
did not cancel the timer, and a release plus hover within one frame
could rearm the timer after the hover. It now observes the controller
before applying hover and processes every real hover sample, not
just entry. The mounted native tests verify both stale deadlines are
gone and that the settled hovered scrollbar does not request more
frames. Both pinned authored cases and 112 focused native checks
passed. No new original registration is credited.

## Overlapping automatic scrollbars use paint-order input

A pinned Linux ScrollBehavior installs two automatic scrollbars in
overlapping sibling views. With both offsets at 20, a real mouse
drag moves the front view to 180 and leaves the rear view at 20.
The native baseline did the reverse because it chose the first
allocated scroll viewport.

Automatic thumb hits now follow the existing pointer hit ancestry
so a covered sibling cannot capture the drag. A scrollbar painted
as an ancestor foreground still takes precedence over its
descendants. The runtime reuses its pointer hit rather than walking
the view tree again. The pinned probe and 113 focused native checks
passed; the authored case adds no original-registration credit.

### Mobile host delivery of an idle deadline

Android and Winit already schedule the runtime's idle deadlines.
UIKit used to pause its display link when there was no immediate
work, without scheduling the next deadline. The mobile bridge now
arms one cancellable delayed wake for UIKit on the existing Tokio
runtime and reuses the main-thread wake callback. The shell rechecks
the current native surface and frame demand before resuming the
display link. Immediate work, replaced deadlines, and teardown no
longer leave an active stale timer; Android keeps its native looper.

The Linux mobile-engine validation includes simulated clock tests
for exactly one wake, later/earlier deadline replacement, cancellation,
and drop, plus the no-surface engine control. Nine focused tests
passed. No iOS device presentation was measured.

The Apple Rust target and dependencies were available for a
cross-check, but it stopped before the iOS crate: a dependency's C
build requires Apple's `xcrun` and SDK, which are absent from the
Linux host. UIKit wiring remains source-checked, not device-verified.

## The exact trailing thumb edge belongs to the track

Pinned Flutter leaves the vertical offset at 0 for a touch at
y=89.99, then pages to 480 for touches at y=90 and y=90.01. The
horizontal counterpart leaves the offset at 0 at x=159.99 and
pages to 640 at x=160 and x=160.01. Native originally accepted
the trailing thumb coordinate as thumb capture, and its separate
page-direction check made equality a no-op even after classification.

Native scrollbar hit rectangles now include the leading edge and
exclude the bottom/right edge for mouse, touch and trackpad. The
boundary goes to the surrounding track and the later paging direction
recognizes equality. Six pinned and 121 focused native tests passed.
The automatic overlay also distinguishes the same edge. Its older
full-viewport paging action differs from RawScrollbar's 80% animated
page and is a separate follow-up, not part of this comparison.

## Automatic scrollbar track paging

Pinned Flutter's Linux automatic scrollbar animates from 20 to
500 over 100 ms; the 50 ms sample is 260. A held accepted track
tap starts the same single page without waiting for release. A
later release, cancel, or sideways movement does not undo or
repeat the page once it owns the tap.

The native automatic baseline jumped a full 600 px to 620 on
pointer down. Both automatic and explicit mounted track paging
now share the physics acceptance, clamped 80% target, and
100 ms ease-in-out animation. This does not change the public
low-level synchronous RawScrollbar pointer helper. Four pinned
and 112 focused native cases passed, including the trailing-edge
tap and reverse page. No original registration is credited.
