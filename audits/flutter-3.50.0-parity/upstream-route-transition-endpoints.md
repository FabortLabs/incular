
# Mounted route transition endpoints

Pinned originals `routes_test.dart:546,599,1321,1378,1431` passed.
Incular has the same strict endpoint: a reverse run still presents the
same keyed content at exactly 300 ms (default) or 150 ms (custom)
and retires it at the next 1 ms checkpoint. Native comparisons check
actual paint for the keyed box, accessibility visibility for the
text, and the mount and animation state, not just configured
durations. The predecessor is genuinely covered when the opaque
page settles and visible again after exit.

A push interrupted at 200 ms of a 300 ms forward run reverses from
its current composited opacity, without a frame that jumps toward
either endpoint. With a 150 ms full reverse duration, its partial
run keeps the content at 100 ms and removes it at 101 ms. All five
native fixtures passed without modifying the transition driver.

## Secondary animation before and after removal

Pinned originals `routes_test.dart:655,710,934` passed. Native mounted
checks verify the predecessor tracks the actual successor's controller
through a regular pop, then detaches to a controller-free dismissed
animation. Immediate removal detaches in its first frame and preserves
the predecessor's visible content without reversing the removed route.
A stack of two initially created routes is already linked on its first
frame and the predecessor's sample reaches 0.9 after 30 ms of the first
reverse, matching the actual outgoing primary animation.

All eight native transition cases and the immediate-removal paint
control passed. Interrupted replacement and train-hopping are tracked
separately and are not implied by these checks.

## Mid-flight replacement and secondary handoff

The unchanged `routes_test.dart:799,868` originals passed. The
outlet distinguishes the logical successor from a replaced route
that still paints under its replacement, and keeps the previous
secondary animation until the new one meets it. It then switches
to the new primary and immediately discards the temporary link.
If the replacement is itself popped mid-handoff, it creates a
fresh handoff from the current train, releases the old one, and
ultimately detaches to the dismissed animation. Native checks use
the pinned 300 ms timings and the replacement's ease-out-expo
primary curve, verify the actual driver identities and values, and
ensure the disposed connections no longer retain controllers.

The public route animation may now be curved independently of its
linear controller. The barrier correctly applies its own easing
to that primary sample rather than applying it to the raw clock.
A separate pinned Flutter probe and native painted-alpha control
both passed. The focused native run passed 54 transition, removal,
dialog and barrier tests. No original credit is added for the
authored barrier probe.

## Simulation-driven routes

Pinned originals `routes_test.dart:1495,1572` passed. A page route can
now supply a fresh simulation for forward and reverse, receiving the
current raw controller value and direction. Returning no simulation
preserves the normal route durations. A simulation controls the
sampled value and completion, even when both configured durations
are a full day.

The mounted native gravity case checks real paint and visibility in
both directions and verifies the factory receives 0/forward and
1/reverse. The constant-velocity case checks actual transformed
content at y=600,300,0 on entry and y=0,300,594 while reversing,
then verifies removal at the terminal sample. Twelve transition,
23 dialog, and one immediate-removal native cases passed.

## Design-neutral delegated transitions

The pinned same-transition originals `routes_test.dart:2149,2198`
passed. The native counterparts cover equal default page transitions
and the same live-only (no snapshot preference) transitions through
pop. Two adjacent pages that share the same explicit delegate also
avoid installing it twice.

In the neutral Flutter probe and mounted native counterpart, an
incoming route delegates a horizontal translation to its predecessor.
The receiver's incompatible vertical secondary translation is
suppressed, the delegate receives the mounted route context and
snapshot preference, and the existing child stays mounted. Both
engines place it at x=-200,y=0 halfway through entry and exit; a null
delegate result leaves the primary transition but still suppresses
the incompatible secondary. At idle the previous delegate stays
cached, as in Flutter, but does not affect layout, and a different
next route clears it. Only the preference is forwarded: no automatic
raster snapshots are added.

The native baseline also exposed an owner bug: an offstage outgoing
page reading the successor's clock muted that clock and delayed its
first reverse sample by one frame. The clock now follows its
navigator's actual TickerMode, not the scopes of observing widgets.
A mounted control exercises a disabled navigator and its re-enable.
All 64 targeted native transition, focus, and dialog tests passed.

Reference originals `routes_test.dart:762,2097,2254` also passed
on Flutter. They require Cupertino-specific routes or motion.
They are recorded as only partially compared: the platform-neutral
delegation, active wrapper removal and retained-coordinate behavior
are checked, not Cupertino rendering or its transition design.
