# PageView fractions, controller replacement, and visible touch routing

## Current recheck

The pinned :591 original and all eight native fraction/controller checks pass. This confirms the controller handoff notes below, including the retained logical page rather than the incoming controller’s initial page.

All eight associated pinned Flutter originals and seven of eight focused Rust tests pass. The intentional Rust failure is controller replacement.

| Registration | Outcome |
| --- | --- |
| :591 | The 7/8 fraction works (x=50/750 around the initial item; x=-650/50/750 around page 10). Flutter keeps page 10 when the controller is replaced with a fresh 39/40 controller and repositions at -770/10/790. Incular goes to page 0; page 0 is physically at x≈10 with width 780, confirming the new fraction took effect but the active page did not transfer. |
| :696 | All initial and page-10 neighbor coordinates match at the 1/8 fraction. |
| :739 | The 5/4 fraction places an 800px viewport's 1000px page at x=-100 on both page 0 and after a jump to page 10. |
| :771 | Replacing 5/4 with 4 then explicitly jumping to page 10 puts its 3200px page at x=-1200, as expected. |
| :805 | At 5/4, page 0 and final page 2 both center at (400,300) after settling. |
| :840 | Real normalized taps activate the first three and last three partially visible pages, including the manually inset edge tap. |
| :886 | Final page remains centered at (400,300) through a 300px-to-200px width change when the existing controller is shared. |
| :928 | An out-of-range jump past the final page emits no change callback, both immediately and after a frame. |

Run cargo test --locked -p incular-runtime --test flutter350_upstream_page_fraction -- --nocapture.

## Preserve the live page when changing controllers

The pinned `:591` replacement now matches. At page 10 the incoming 39/40
controller takes over the retained viewport at page 10; the neighboring
pages start at x=-770, x=10 and x=790. Position transfer occurs on the
first successful metrics publication, after acquiring the incoming
controller's lease. It cannot overwrite the position of a controller
whose live attachment rejected the claim.

An authored comparison also switches controllers with snapping disabled.
At viewport width 800, page 1.8 is 1260px at fraction 0.875 and 1080px
at fraction 0.75. Both frameworks preserve that fractional page instead
of applying the incoming controller's configured initial page 4. This
does not cover a controller swap while the viewport is collapsed to zero
or while a ballistic motion is active.

## Collapsed handoff and oversized resize

Three authored comparisons pass against pinned Flutter. Replacing a
controller at zero width retains page 2 despite the incoming controller's
initial page 4; expanding to 300 pixels with fraction 0.75 yields offset
450. A 200-to-300-pixel resize at fraction 1.25 uses the **new** centering
origin with the **old** width to decode pixel 425, then yields page 1.55
at 618.75 pixels, with snapping both on and off. These authored controls
do not add original registrations to the ledger.

## Native PageView regression fixtures use the real viewport

The older `scroll_pages_reorder` target had four baseline failures.
Three tests were inspecting the PageView's mounting wrapper instead
of its retained sliver and pages, and one expected a replacement
controller to reset to page zero. Pinned Flutter verifies that a
same-type controller replacement transfers the identical live
position, detaches the previous controller, and lets only the new
one drive it. The earlier fractional/unsnapped handoff probe still
passes alongside this new exact-position control.

The native target now inspects the actual rendered pages for cache
membership, geometry, fraction/axis/reverse changes, and identity.
It also checks detachment and verifies that the old controller's
movement does not drive the retained page. All 19 focused native
tests pass. These are test corrections and authored comparisons;
none add to the count of upstream registrations.

## Switching a mounted PageView's scroll axis

The [pinned axis probe](reference-probes/test/page_view_axis_rebind_test.dart)
switches the same unsnapped PageView horizontal → vertical → horizontal
in a 200 × 120 box while page 2 is partly visible. With fraction 0.75,
the page stays at 1.6 and pixels rebase 240 → 144 → 240. With fraction
1.25, Flutter applies the new centering origin when decoding the
old pixels, just as in the resize test above. The page therefore goes
1.6 → 1.64 → about 1.573333, and pixels go 425 → 261 → about 418.3333.

Native already agrees on both sequences and the actual layout origins
of the visible page. It retains the same keyed element, moves it along
the new axis, and does not emit an extra page change. The two pinned
authored cases and 32 focused native cases passed. No new original
registration is counted.

### Changing axes during a live touch drag

The [pinned active-drag probe](reference-probes/test/page_view_axis_active_drag_test.dart)
reproduces a Flutter debug discrepancy: changing axes during a drag
leaves the old activity referenced, and the fresh recognizer reports
two stale-drag assertions. It verifies those diagnostics explicitly,
not a failure that Incular should reproduce.

Incular's old contact did not move the new viewport while down, but
releasing it still applied its old velocity: the rebased offset fell
from 273 to about 263.58 after 300 ms. A real axis change now retires
contacts on that viewport's attachment after updating its geometry.
Their later moves and releases are inert, a wrong-axis swipe does
nothing, and the first fresh swipe along the new axis scrolls normally.
The mounted position, page rebase, and other scroll activities are
not replaced to clear the contact. The pinned authored probe and 50
focused native gesture, controller, and viewport checks passed.

### Reversing direction without changing axes

The [pinned reversal probe](reference-probes/test/page_view_reverse_active_drag_test.dart)
keeps the same stream when only `reverse` changes. The page does not
jump on update. The next 20 px of leftward motion subtracts 20 px
from the offset, the following 10 px to the right adds 10, and a
leftward release flings toward smaller offsets.

Incular already retained the drag but initially applied the 20 px
leftward movement in its old direction. It now reads only the current
axis/reversal pair for each drive and release sample, without copying
the other viewport metrics. The same activity continues through the
update, both exact movements match, and the release uses the new
direction. The pinned probe and 30 focused native gesture and
controller checks passed. This does not change the deliberate contact
retirement when the axis itself changes.

### Accessibility actions on a square PageView

The [pinned semantics probe](reference-probes/test/page_view_axis_semantics_test.dart)
switches a 120 × 120 PageView from horizontal to vertical without
changing its scroll dimensions. Both frameworks keep the same
semantic node and position, withdraw the horizontal actions, and
publish vertical actions. An old horizontal action does nothing.

A valid upward accessibility action advances 80% of the viewport.
With snapping disabled both finish at 336 px (page 2.8). Flutter's
snapped case continues to 360 px (page 3); Incular previously stopped
at 336 regardless of the policy. The snapped native request now
schedules the existing page-settling simulation after the 80% move.
The two pinned variants and 25 focused native accessibility, viewport
and gesture tests passed. Settlement is compared, not animation
timing or a physical screen reader. These authored controls do not
add an original registration to the ledger.

The same action was checked at fractions 0.75, 1.25 and 2.0. The
smaller and 1.25 snapped pages settle at 270 and 465 px respectively.
At fraction 2 the 96 px increment is under half a page, so snapping
returns to 540 px; without snapping it stays at 636 px. Flutter and
native both emit page callbacks `[3, 2]` for the snapped fraction-2
control and just `[3]` for the other cases. The callback uses the
notification metrics even when the controller ultimately reports
the prior logical page. All six pinned variants and 18 focused
native checks passed without another production change.

### Absolute accessibility offsets also respect snapping

Both a vertical PageView and a wheel ignore the x coordinate of
an absolute accessibility request. At y=96 the unsnapped controls
stay at 96 px. Pinned Flutter settles a page to 120 px and the
40 px fixed-item wheel to within one physical pixel of 80 px.
Incular previously stopped both at 96 px. The absolute action
now shares the existing semantic snap path, without changing
the ordinary controller jump. The pinned fixtures (seven PageView
and five wheel authored cases) and 18 focused native cases passed.
