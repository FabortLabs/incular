# RawTooltip touch trigger repetition and idle overlays

Five exact pinned `widgets/raw_tooltip_test.dart` registrations
passed (510, 1782, 1807, 2129, 2155). Native tests observe actual
overlay surfaces after input is dispatched to a mounted runtime.

- A long press opens the tooltip. A subsequent ordinary tap dismisses
  it without incrementing the long-press callback. A second press is
  hidden at 300 ms, opens at the 500 ms threshold, and stays visible
  while held. Tap and long-press modes each call onTriggered for the
  corresponding accepted gesture.
- The two Flutter registrations labeled “empty message” actually
  supply a nonempty semantics tooltip and an overlay builder and
  inspect the first build without triggering either tooltip.
  Their native counterpart checks that the text anchor or zero-size
  anchor is mounted while no overlay surface is registered. As a
  positive control, a programmatic show opens each existing builder.

All ten targeted native tooltip trigger tests passed. The four
native Dismissible pending-confirmation tests also passed again
after the retained-row diagnostic change.

## Hover ownership with and without a pressed mouse button

Five exact pinned registrations passed: 829, 1917, 1973, 2306,
and 2443. Matching native fixtures send actual mouse and touch
events to the mounted tooltip. A zero-delay hover survives a
one-day clock advance, and a touch long press and release while
the mouse remains over the anchor does not start a hide countdown.
An exit schedules the 100 ms hover delay instead of the one-second
touch delay.

The runtime also distinguishes movement from button state: moving
onto the anchor with the primary button held opens the tooltip,
and release without moving leaves it open. A stationary press
at the anchor does not create a hover in either tap or long-press
mode. All 15 focused native trigger cases passed.

## Tap arbitration with an ancestor drag

Pinned case 683 passed. The native fixture mounts a tap-triggered
tooltip beneath a vertical drag recognizer. Its real down and up
events allow the tap to win, do not dispatch a vertical drag, and
start a three-second touch deadline. The tooltip stays present just
before that deadline and is gone after it.
