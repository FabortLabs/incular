# Scroll controller lifetime at viewport teardown

The pinned `widgets/scroll_controller_test.dart:176` registration
passes. A mounted list starts a one-second linear driven scroll; the
same later frame that reaches the target replaces its viewport. An
authored Flutter control confirms the transient tick reports offset
1000 while attached, then the scroll future completes once, the client
detaches, and no later tick escapes.

The native mounted test verifies the same last update and order, and
checks that the retired driver completes and cannot publish into the
next frame. It does not reinterpret a valid transient tick preceding
disposal as a stale callback.

## Rejecting commands without a position

The pinned :195 and :242 originals pass. Incular's checked controller
operations return `NoAttachedPosition` with the same diagnostic rather
than relying on a debug-only assertion. The mounted native control
rejects a jump and a driven scroll before the first frame, attaches
at offset zero (neither rejected request leaked), performs both motions
successfully, then rejects the same operations again after removal.
The existing lower-level offset and motion methods still support
headless position state.

A single Incular position still holds one viewport lease. The shared
[tracking controller comparison](#checked-commands-across-multiple-positions)
verifies ambiguous reads and fan-out writes separately.

## Updating a mounted grid's column count

The two registrations labelled "ScrollController control test" passed
in Flutter. The exact grid case at **132** is paired. Incular verifies
the initial 209-pixel offset, jumps to 105, and changes the same mounted
grid from four columns to two. The same viewport lease stays attached
and actual cell positions show the 105-pixel translation before and
after relayout. The distinct multi-position case is reported below.

## Keyed list remount versus controller replacement

Both same-named pinned cases ran with exact duplicate-name selection.
For :14, the old native code mounted a new ListView lease but retained
326 px from the old lease. The native control now checks live controller
pixels and the actual row positions at 0, 653, and 326 px; then it changes
the list key and sees a new lease at 0. Replacing only the controller
hands 653 px to the new handle and rejects reads and writes on the old
one. Changing to bouncing physics keeps the live 653 px, and a final
jump moves to 432 px. A separate nonzero-initial control resets from
420 to its configured 91 px on remount. Page storage, retained initial
window materialization, and tracking-controller controls still pass.

## Transient tick ordering does not depend on a layout builder

The native control now removes the list from an ordinary constrained
parent during build. A layout-deferred wrapper had previously hidden
the runtime's ordering mismatch. Scroll drivers are now ticked with
other transient animation work, before building the replacement, so
the final notification still sees the attached client and listeners
can invalidate the current build. The targeted scroll activity,
scheduler phase and warm-up controls all pass. This strengthens the
already paired disposal case rather than adding another count.


## Position listeners after controller disposal

Pinned :293 passed. The mounted Incular ListView uses real touch events.
Mounting alone dispatches nothing; a 250-pixel drag publishes the same
two listener offsets, 20 and 250. Disposing any controller clone
releases the listener even if its subscription token is still held.
A second 130-pixel drag leaves the listener silent while the mounted
list moves to 380 and independent scroll notifications still bubble.
Nine selected runtime position and reentrant jump tests passed.

The explicit disposal closes the position-listener facade rather than
detaching the viewport or mutating its metrics. Adding a position
listener after disposal is rejected by the underlying ChangeNotifier.

## Swapping the controller during a drive

An authored Flutter comparison and mounted native control start a
one-second drive to 400 px. At 250 ms the first controller is at 100 px.
Replacing only its handle keeps the same scrolling state and the
original completion. Both detach and attach callbacks see an active
position at 100 px. The new handle reports 200 px at 500 ms and 400 px
at the end. There is one Start, updates at 100, 200, and 400, and one
End at 400. The pinned tester is advanced 1 ms past the terminal
sample before asserting the original future has completed.

Before the fix, the new position stayed at 100 px at 500 ms. Incular
now transfers the owned ticker to the replacement lease without
opening another notification bracket or restarting elapsed time.
The transfer checks both live leases and their drive state; a stale
lease cannot move the live ticker. This comparison concerns an
ordinary retained ListView with the same direction and physics. It
does not cover changed physics, nested drive delegates, independent
ballistics, or a restored position. It adds no upstream registration.

The authored Flutter probe and all 64 focused native checks passed.

## Zero-height list and saved startup pixels

The authored reference saves 420 px under one PageStorage key, mounts
that list at zero height, then mounts a different keyed list using
the same controller. The new list must start at its configured 91 px.
Incular previously carried the first list's unmeasured 420 px into the
new key. The pending startup value now retires with its viewport lease,
rather than replacing the controller's configured initial position.

Mounting the saved key at zero height again and expanding it retains
the same lease and still restores 420 px. The storage entry was not
lost or overwritten. A low-level control rejects stale lease cleanup
while a newer viewport has its own pending startup. This authored
comparison adds no original registration.

The authored pinned probe and 53 focused native checks passed.

## Checked commands across multiple positions

Both unchanged pinned originals, `widgets/scroll_controller_test.dart:204`
and `:254`, passed. A shared native tracking controller oversees two
independently mounted and leased lists. Reads of a single position or
offset report the same ambiguity reason with two positions and succeed
when one detaches. A group jump to 1 px and immediate animation at that
same target succeed on both positions. A further driven control moves
both through 51 px to 101 px, with exact painted row translations.

The native group explicitly creates one position handle per viewport;
Flutter can supply the same ScrollController object to multiple views.
The checked Rust result also replaces Flutter's debug assertion. The
two originals are paired architectural differences, not claims that
one native position handle accepts multiple metric writers.

An authored reentrant control replaces a later position's attachment
while an earlier position publishes its jump. The current command skips
the newly attached generation; a later command reaches both. Thirty-nine
focused native tests passed across the shared group, single position
lifecycle, tracking and attachment ownership.
