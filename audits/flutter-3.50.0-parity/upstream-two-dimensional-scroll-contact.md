# Two-dimensional scroll hit behavior and touch cancellation

The pinned unchanged `widgets/two_dimensional_scroll_view_test.dart`
cases at :375 and :412 passed in all six target-platform variants.
The native fixtures also exercise all six platform configurations
through mounted input instead of inspecting a descriptor.

- **:375:** An empty cell at the center of the viewport does not absorb a
  touch through a translucent two-axis scroll surface. The opaque
  background gesture receives the tap. An opaque scroll surface with the
  same cells blocks the lower gesture. Previously the view hardcoded the
  opaque policy rather than forwarding the caller's selection.
- **:412:** A physical 200-pixel touch fling on either axis leaves that
  position moving beyond 170 px and above 1,500 px/s. The untouched
  axis stays at zero. A tap stops the active position at its exact
  current offset without invoking a cell's callback. A second tap
  reaches the cell at the now-stationary point. The native test computes
  the expected vicinity from its explicit viewport touch coordinate and
  the stopped offset rather than using the Flutter finder's tap target.

The two-axis viewport previously omitted both controllers from the
same scrolling-activity hit gate used by ordinary scroll views, so the
stop tap also invoked the moved cell. The gate now considers both live
axis leases and leaves the scroll recognizer in the path. Holding without
motion and activities that intentionally allow child input retain the
existing shared policy. The focused hit-policy, cancellation and adjacent
trackpad checks passed (9 native tests).

## Supplied controllers and independent positions

The pinned :81 case passed in all six variants. Incular now accepts the
app's two controller objects in the scroll view constructor. A real
descendant resolves the same horizontal and vertical controllers through
the mounted scrollable scope.

In all six native policy configurations the first frame publishes
horizontal 50 and vertical 100. Both positions reach their independent
ends at 19,200 and 19,400. A simultaneous jump another 100 px on both
axes publishes those requested pixels and then settles each position at
its own end. The test uses a mounted 100×100 lazy grid of 200-pixel
cells in the same 800×600 viewport.

## Mounted direction and drag configuration

Pinned :26 and :325 both passed under all six target policies. A
descendant now reads the actual mounted scope: right/down with no
diagonal mode and a recognition-point drag by default, then left/up,
weighted continuous and down-point drag after a retained update.
The same scope and controllers survive that update, and both
controllers publish their newly configured physical directions.

The runtime also dispatches real touch input on both axes. A 60-pixel
first movement contributes zero immediately in Start mode and all
60 pixels in Down mode, while the other axis stays stationary. This
proves the setting reaches the recognizer rather than only the scope.

The checked Rust view setter rejects incompatible axes without
mutating either controller model. :26 is a paired diagnostic and
timing mismatch: Flutter's three invalid declarations produce build
assertions, and Incular's identical horizontal-only, vertical-only and
both-wrong options produce typed errors before mount. The retained
native grid already owns both positions at offsets 75 and 125 px.
Rejecting any of those configurations and resubmitting the unchanged
descriptor preserves both attachment IDs, all published metrics, and
the same cell at (−75, −125). Six pinned variants and ten focused
native scope and viewport guard tests passed. No production change.

## Pan with no range on one axis, and cache units

The six unchanged diagonal-behavior originals constrain only one axis:
horizontal range is 3,400 px with vertical range zero, or vertical range
is 3,600 px with horizontal range zero. In Free, WeightedEvent and
WeightedContinuous, flinging on the inactive axis leaves both offsets
at zero; flinging on the live axis finishes above 840 px, with the
inactive position still zero. Both runtimes drive real touch gestures
over mounted cells at 2,000 px/s and settle the ballistic activity.

The native horizontal Free case originally reached zero on release.
The retained pan was owned by the outer vertical position and the
runtime required that position to accept an offset, even when its live
horizontal peer had range. A shared pan now requires both attachments
to remain live and at least one axis to accept the drag; the independent
positions still apply their own range checks. This matches Flutter's
horizontal position enabling the outer pan without borrowing its range.

The seventh original forwards cache extent 1 in viewport units. The
mounted native fixture materializes all 36 cells with a 2,400×1,800 px
cache around an 800×600 px viewport, while exactly 12 cells are visible.
All seven pinned originals and five focused Rust cases passed.

Reference: `packages/flutter/lib/src/widgets/scrollable.dart`,
`_HorizontalInnerDimension.setCanDrag` at the pinned revision.

## First contact after a settled fling

The unchanged Flutter original at :557 and the native runtime each
tap cell (0,0), fling only vertically, and verify that the fling does
not tap a child. Before settling, the vertical position has passed
170 px with velocity over 1,500 px/s and the horizontal position remains
at zero. After the velocity reaches zero and the view has passed
800 px, the next tap immediately goes to the now-visible cell (0,4).
Both positions and both zero velocities stay unchanged by the contact.
This is distinct from the earlier case where a tap interrupts a still
moving viewport and must not yet reach a child.

## Keyboard dismissal on a moving grid

The unchanged Flutter original at :948 and an application-level native
test each tap an editable child, observe the keyboard open, and dismiss
it with a real diagonal drag in the adjacent grid. Opening an overlay
afterward does not restore focus or reopen the keyboard. Native checks
also cover inheriting the policy from ScrollConfiguration, overriding
an ambient OnDrag with Manual, and the default manual behavior.
Outside-pointer dismissal is disabled in the control so only a real
drag scroll update can cause the result.

The two mounted axis controllers now deliver updates through the
existing scroll notification and focus-scope mechanism. Replacing
the controller pair transfers both subscriptions to the new pair.
The original Flutter registration passes, and so do the focused
two-axis, one-axis keyboard dismissal and scroll lifecycle targets.

## Fast versus held release at the leading edge

The authored pinned Flutter and native controls use identical contact
timestamps under clamping physics. Both axis positions stay at zero
during the outward pull. With a fast release, Flutter's velocity
estimate starts an inward fling on the pulled axis; here the first
20 ms samples are 0, 158.975, 315.906, and 470.799 px before clamping
at 500 px. The native trace matches all 25 samples and the stationary
axis remains at zero. Holding the contact before release keeps both
positions at zero throughout. Both controllers finish idle in all
four cases. This verifies an unexpected but shared gesture outcome,
not a fix or a newly counted upstream registration.

## Reconfiguring one axis during a shared pan

In the pinned free-pan probe, the first two moves reach (50, 50).
Disabling horizontal scrolling does not disband the already-admitted
vertical-owned pan: one more 25 px sample reaches (75, 75). Disabling
vertical scrolling alone retires the old pan immediately, so (50, 50)
does not move. After either single-axis change, a fresh shared pan
continues to drive both positions. Reenabling the disabled axis
replaces the recognizer, so that contact cannot start moving again.
The native gesture route now honors this ownership without changing
either position's stored wheel, keyboard, or accessibility policy.

A physical cancel is not the same as replacing the recognizer. With
identical zero pointer timestamps both positions stop on cancel. With
the same 20 ms spacing in both frameworks, the accepted cancel carries
a release velocity and both positions remain ballistic. Pumping the
Flutter test clock alone does not advance its pointer-event timestamps.

Both axes disabled is a deliberate difference. Flutter retains an
earlier pan recognizer in that test transition, allowing both the old
and a fresh contact to move both positions. Incular stops the old pan
and leaves the grid idle on a fresh touch when neither axis admits
input. Ordinary locked-axis drags keep independent admission.

Evidence: `reference-probes/test/two_dimensional_live_disabled_axis_test.dart`
and `flutter350_two_dimensional_locked_drag`. These authored variants
do not change the upstream registration count.

All eight pinned variants and 141 focused native input, semantics, and performance checks passed.

## Changing the active pan mode

The pinned probe crosses between locked and shared recognizers while
a genuine touch is down. Switching Free to None leaves Flutter's old
pan alive and it continues to route motion vertically; even the next
touch is still handled that way in this mounted fixture. Switching
None to Free can leave the old horizontal hold active, and the next
touch raises the debug assertion `_hold == null`. The reference asserts
this observation rather than treating it as Incular's target behavior.

Incular now retires incompatible recognizer topology immediately.
An old pointer's next sample and even a fast release with no intervening
motion cannot move the reconfigured grid. A fresh touch uses the new
configuration: the fixture moves (30, 0) in locked mode and (60, 24)
in free mode.

Changing modes within one shared pan does not require retirement.
The same controller activities remain active. In the pinned
WeightedEvent to WeightedContinuous trace, the next mostly vertical
sample changes (60, 0) to (60, 110). A switch to Free instead consumes
both components, reaching (65, 110) from the weighted state. The native
test also checks a live Free to WeightedContinuous transition. The
mode and the existing angle history share one per-contact object;
the retained controller leases and scroll policies do not change.

Evidence: `reference-probes/test/two_dimensional_drag_mode_reconfiguration_test.dart`
and `flutter350_two_dimensional_locked_drag`. No original-registration
credit is added for these authored cases.

Ten pinned variants and 129 focused native gesture and scroll checks passed.

## One range disappears while a scrolled grid holds a touch

The pinned fixture mounts a real RenderTwoDimensionalViewport at
800 × 600 with 200 px cells. It scrolls to (140, 100), presses,
then shrinks the horizontal range from 600 to zero and restores it.
Both controllers retain their positions as objects, the vertical offset
stays 100, and the same visible cell moves from (60, 100) to (200, 100).
The horizontal offset clamps to zero when the range disappears and
does not jump back to 140 when it returns.

After the range returns, a locked contact can move only the surviving
vertical axis. Its first 8 px vertical movement is delivered even
though it is below the normal slop. The next movement reaches (0, 132),
and a fresh contact can again move horizontally. An uncontested free
pan instead retires at the dimension publication: neither old movement
scrolls, and a fresh contact moves both axes to (32, 108). A shared
pan still competing with a child press can remain pending through
rearm; see the mounted comparison in
[Two-dimensional delegate and render contracts](upstream-two-dimensional-delegate-and-render-contracts.md#a-pending-pan-competing-with-a-child-tap).

Before the fix the mounted native locked grid waited an extra move
before deltas were delivered, while its free grid mistakenly let the
old press move both axes to (64, 132). Remaining locked axes now
resolve after the usual arena competition, without reinstating the
retired axis or overriding a child's competing press. Reapplying
dimensions with an admitted axis cancels the old accepted scroll hold
or drag without canceling a pending child press. Offset-only
updates and unchanged dimensions do not rearm the pan. The reference
and native controls check the actual resize, both axis leases, the
keyed cell's mounted geometry, and the physical pointer sequence.

A separate diagnostic with a LayoutBuilder acting as the viewport
did not always publish a current metric snapshot after jumping. It can
preserve the old horizontal offset even with maximum extent zero. That
is not the RenderTwoDimensionalViewport result and was not copied to
Incular's mounted grid. These are authored cases, not new upstream
registration credit.

Evidence: `reference-probes/test/two_axis_grid_contact_resize_test.dart`
and `flutter350_two_dimensional_scroll_contact`.

The pressed-cell control leaves the pointer stationary while the free
pan is rearmed. Both engines dispatch exactly one tap to the same
mounted cell on release and leave both scroll offsets at zero. Three
pinned variants and 21 focused native contact, grid geometry, and
locked-drag cases passed.

With a tappable child and only the horizontal range collapsing, free
mode keeps its pending recognizer. After regrowth, the old contact
moves to (32, 108), then (64, 132); a fresh drag reaches (96, 140).
In locked mode the horizontal route stays retired: the first diagonal
move exceeds the child's tap tolerance, leaving the vertical candidate
to apply its buffered 8 px. The next move reaches (0, 132), just as
without the tap contender. Neither drag delivers a child tap.
The pinned 15-probe pack and all 11 focused native cases passed; the
two new variants are supplemental.

The same tappable-cell comparison also covers `DragStartBehavior.start`,
the constructor default. The first move resolves the drag without moving
content. Only the next sample applies: locked mode reaches (0, 124) and
free mode reaches (32, 124), rather than including the first delta as
`DragStartBehavior.down` does. Seventeen pinned probes and eleven
focused native tests passed.
