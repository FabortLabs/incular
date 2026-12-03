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
