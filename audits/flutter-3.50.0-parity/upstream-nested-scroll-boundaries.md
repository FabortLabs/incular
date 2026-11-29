# NestedScrollView outer clip and motion handoff

Pinned Flutter 3.50.0
`packages/flutter/test/widgets/nested_scroll_view_test.dart:141,1260,1288,1316`
passed. In Incular a real touch gesture starts one pixel below a
104 px neutral sliver header. The compared controller offsets are exact:
54 px gives (54, 0), 104 px gives (104, 0), and 154 px gives (104, 50).
The fixed header remains 104 px high. Material's AppBar is only a
reference fixture; no design-system work is claimed.

In the runtime clip case an overflowing nested viewport starts with
hard-edge coverage. Updating the same mounted viewport to anti-alias
preserves its render identity, updates the render configuration, and
submits anti-aliased coverage in the display list.

## Resizing header and inertia cancellation

Pinned :1345, :1383, :1411 and :1439 passed as well. A neutral resizing
header starts at 200 px and its child shrinks to 104 px. A body drag of
150/200/250 px yields (150, 0), (200, 0), or (200, 50), respectively.
The handoff uses the outer scroll extent, not the collapsed paint size.

A real correlated trackpad inertia-cancel packet adds no displacement
to the two nested offsets, which stay (104, 50). It was formerly ignored
in the runtime. The authored active-motion control also verifies that
the signal stops a driven scroll on the hit path at its current offset,
rather than allowing it to continue toward its old target. Active
ballistic ancestors are considered without single-winner wheel
resolution, and an out-of-range position can settle with zero velocity.

## Explicit controller and scroll policy

Pinned :727 and :869 passed with their native companions. The outer
controller starts at offset 50 with a 150 px header, jumps to 0 with a
200 px header, and drives a 100 ms linear scroll through offset 25 and
175 px at the halfway frame. At the outer limit (200), selecting each of
four independent non-Material bodies keeps that outer offset, attaches
the selected body's position at zero, and exposes its actual first row.
The position listener observes the driven offsets.

An outer never-scrollable policy prevents touch input from moving a
floating header. A clamping policy in the same scene gives the positive
control and moves it. The descriptor forwards the optional policy to
its retained outer viewport; this is not an override of an independently
configured body's physics.

Pinned :837 also ran successfully, but its custom Dart physics subclass
returns a new spring simulation through an overridden factory. The
native value-type policies do not expose that arbitrary factory. This
registration remains open, rather than treating a built-in spring as
equivalent.

## Bouncing body

The original :657 passed in both iOS and macOS policy variants.
A real 200 px drag holds a nested body beyond its leading extent,
keeping its second row outside the viewport for one second while
the finger is down. Releasing settles both controllers exactly at
zero and restores the visible row. The native case uses the original
body row heights and a 200 px neutral resizing header.

The separate originals at :600 and :626 both passed in iOS and macOS
policy variants. Native fling sampling checks the second row moves
out of the viewport; catching the motion holds its displaced offset
across a five-second wait and the next short movement. Reversing
quickly after a released bounce keeps the header at 200 px and still
leaves the first row displaced after the sampled 20 ms.

The inner nested ballistic map had clamped even a bouncing simulation
and ended it on the first sampled edge. It now follows the inner
position's bouncing policy, letting the spring advance through the
overscroll and settle. Outer projection and clamping policies still
stop on their configured edges.

## Replacing the active inner viewport

The pinned :2963 completes layout after a neutral wrapper is inserted
around the inner list during an active touch drag. Its mounted native
companion verifies the list was scrolling before the change, remains
attached after the rebuild, and does not retain the old drag. Releasing
the old touch and starting a new one moves the outer header by exactly
50 px without prematurely scrolling the body.

## Header extent during a fling

Flutter :3002 passed for a pinned header changing its maximum extent
from 340 to 80 px, then back, while a nested pair processes a fling.
The native fixture keeps the same overlap handle across both rebuilds.
As in Flutter, both flings start at the viewport center. The first
starts over the expanded header before any prior input binds the body.
Both releases leave live scroll activities, and the outer position is
within its new extent after the 500 ms settling step in either direction.
The same native fixture failed to start a live fling before the nested
body attached through its own inherited scope.

## Zero-size viewport

The pinned :3577 and native fixture both mount a centered, exactly
zero-size nested viewport with a nonempty dynamically built header and
plain body. Layout completes, the mounted viewport measures exactly
zero on both axes, and the initial position does not move.

## Empty and zero-height headers

The pinned :3260 and :3276 passed on all six target-platform variants.
The mounted native matrix applies the same 20 px touch drag to short
and long bodies for each platform. It covers an empty header builder
and zero-height scrolling, pinned, floating, and pinned-plus-floating
headers, with and without an overlap absorber. All 108 native
combinations stay at the start for the short body and scroll for the
long body; outer range stays zero.

## Taps during a fling

Flutter :312, :394, and :508 passed on the pinned checkout. Before
the fix, all three native companions failed. The first tap stopped
only the visible outer position, leaving the hidden body ballistic
to consume a second tap. Also, an out-of-range spring continued
suppressing child hit testing at both ends.

The mounted tests now verify item taps near the leading edge before
and after spring recovery; an in-range stop tap for both the outer
and inner positions that does not activate the item, followed by
taps that do; and five consecutive taps on the trailing row while
the body settles monotonically back to its exact end. A child tap
can briefly hold an out-of-range position without leaving it stuck.

## Fractional floating-header handoff

Flutter :2689 passes the high-velocity fling, fractional reverse
drag, and second fling without a precision exception. In the
native comparison, the first drive used the body's pre-collapse
viewport dimensions and stopped 93.83 px past its real end.
Nested ballistics now rebuild from the live position and velocity
when their scrollable dimensions change. The same fixture settles
at its actual end, leaves the header at 133.79816 px after the
fractional drag (within f32 precision), and finishes the second
fling with both positions finite and in range.

## Catching a deep leading overscroll

In pinned :197, a 2,000 px drag displaces the body by 1,974.0862 px,
then a 600 px returning fling takes up the full amount of its drag
before starting the spring. The first frame is stationary, recovery
is monotonic, and neither the outer offset nor its position listener
moves at all. The native comparison now matches these exact displacement
and activity checks within f32 precision. Its nested gesture no longer
inherits the generic scroll position's startup threshold or carried
momentum; Flutter's coordinator omits both.

## Zero-velocity recovery and exact reversal

The pinned iOS :2397 and :2425 cases pass with the bottom row centered
at 585 px. In the native fixture, the bottom row is initially absent,
appears at the same center after the first fling, remains visible
during recovery, and finishes at 585 px both after a stationary
release and after a tap catches and releases a moving spring.

The pinned :2460 passed on iOS and macOS. Both native platform variants
move to (outer, body) = (0, -5) on a 5 px overscroll. The next 500 px
reversal unwinds those 5 px, consumes 200 px in the header, then passes
exactly 295 px back to the body.

## Floating header paint and pinned obstruction

All eight pinned float cases (:1704, :1745, :1788, :1878, :2180,
:2220, :2272, :2317) pass. Their neutral mounted native matrix reads
actual `RenderSliver` paint extent and child geometry after touch
and wheel input. Unpinned headers reveal 50 px of a 56 px child
before expanding; a pinned 200 px header paints exactly 56, 106,
and 200 px through collapse and reverse. The body receives only the
remaining delta, and a fixed 56 px pinned header never scrolls away.

The overlap absorber previously left the 56 px pinned obstruction
in the outer scroll range. A reverse gesture then spent those 56 px
on an already fully visible header instead of returning them to the
body. The absorber now removes the permanent obstruction from its
documented layout and scroll extents and publishes a stable 56 px
to the matching injector, while preserving the child's real paint.

## Directional snap on a wheel signal

Pinned :1834 passes. With floating enabled but header-first scrolling
disabled, a 300 px wheel signal hides the 56 px header. The 30 px
reverse signal snaps it fully open and a 30 px forward signal snaps
it closed. The native test records the child's real paint at each
endpoint and confirms the outer offset remains exactly 56 px. Before
the fix, the reverse signal left the header hidden because snap chose
the closest visual edge instead of the last scoped scroll direction.

### Touch release

Pinned :1926 and :2050 pass. The native fixture uses the same 200 ms
ease-out snap style and checks actual header paint for 56 and 200 px
headers. Mixed drag directions neither float nor snap the header
while touch is held. Releasing with the last motion toward the
leading edge starts opening, with more than 10 px visible at 50 ms,
then grows monotonically to the full extent. The opposite release
closes it monotonically to zero. The outer offset stays unchanged.

The body-owned drag now also opens and carries the outer activity,
without delivering a second drag delta. The outer header receives
the same direction before the release, and an existing outer token
transfers to the fling when needed.

## Positioned headers and rebuilding physics

Pinned :3144 passes. An inner pinned header paints at origin zero
initially, at origin 56 px when scrolled beneath a pinned outer strip,
and back at zero after reversing, with 56 px of paint throughout.
The native injector had incorrectly lost its paint overlap when its
layout extent reached zero, making the two headers paint on top of
each other. It now retains its paint budget independently of layout.

Pinned :3430 and the native short/long body fixtures agree that the
81 px stationary pinned strip must not make a short list draggable;
a longer list still responds to the same 20 px touch.

Pinned :2643 also passed. The native header callback can read the
outer position at zero during the first build and again when replacing
its physics; the attached controller remains available after layout.

The original :1622 and native regression both rebuild the same view
from one preceding padded sliver to ten, moving the sticky absorber
out of the first visible screen. The native outer range changes
from 240 to 2,400 px without an offset jump or invalid layout, and
the shared obstruction stays at 56 px.

## Inactive body position

Pinned :3460 passes. The native neutral pager uses three individually
keyed sliver bodies under the same pinned header. It brings the indexed
row into view in the first body, selects the second, independently
scrolls that body and reverses 20 px, then selects the first again.
The first body's captured position is restored exactly. This is
distinct from the simultaneously mounted positions in the outer
controller probe.

## Early rebuilds and missing overlap producers

Pinned :2605 confirms the initial header reports an unscrolled body
when the focus machinery causes a warm-up rebuild. The native
fixture replaces its view before the initial layout, requests real
focus, and confirms the callback still reports false both before
the viewport attaches and after the focus-driven rebuild.

Pinned :3103 detects an explicit injector whose handle has never
received an absorbed extent. Native previously accepted it as zero
silently. The explicit handle now distinguishes missing from a
legitimate published zero and reports the same reason. Incular's
unpaired zero-overlap convenience constructor still works.

## Header-origin touch and bounce geometry

Pinned :678 demonstrates a header collapsing 200 -> 180 -> 160 ->
140 px through three 20 px header drags. The paired native viewport
then exposes the previously hidden fourth row after a fast fling,
keeps the collapsed height across two neutral page switches, and
returns to 200 px after a reverse fling started over the header.

Pinned :1189 passes on iOS and macOS. In both native platform variants
a header-origin drag moves the outer/body rectangles from y=(0,100)
to (-10,90) and back without changing either size. Repeated pulls
past the leading edge stretch only the body, with friction, and a
1 px reversal does not jump or reposition the header.

## Caller-defined release physics

Pinned :837 passes a custom spring whose initial and target pixels are
both 1,000 and whose velocity is 1,000. The finger release itself is
stationary. Before applying the simulation the native header stays at
zero offset; its first 20 ms frame moves the header upward under the
custom spring and normal clamping boundaries.

The native value policy now accepts a metrics-aware ballistic factory
and distinguishes a caller's absolute first sample from the ordinary
no-motion arming tick. Returning no simulation is also an override.
The normal built-in scroll physics remains unchanged.

### Handle lifetime diagnostics

Pinned :3565 passes the allocation event pair. In a native debug run
the shared overlap handle emits one creation and one disposal with
the same identity. Cloning the handle does not emit a new creation;
dropping a non-final clone does not emit disposal. No extra lifetime
tracking is kept in release builds.
