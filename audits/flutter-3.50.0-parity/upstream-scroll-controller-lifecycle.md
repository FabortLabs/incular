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

The pinned no-position read/write and multi-position write tests also
ran, but are not paired here. Incular's current controller stores one
position and its viewport lease, while Flutter also exposes a controller
that can fan writes out to multiple positions. Keep the existing lease
safety separate from a future multi-position controller surface.

## Updating a mounted grid's column count

The two registrations labelled "ScrollController control test" passed
in Flutter. The exact grid case at **132** is paired. Incular verifies
the initial 209-pixel offset, jumps to 105, and changes the same mounted
grid from four columns to two. The same viewport lease stays attached
and actual cell positions show the 105-pixel translation before and
after relayout. This is distinct from the list remount at **14**, which
also asserts that calls to the obsolete controller fail. The pinned
multi-position read case is still open on the native side.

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
