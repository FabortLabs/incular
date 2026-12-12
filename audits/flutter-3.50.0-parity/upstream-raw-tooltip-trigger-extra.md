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

## Removal, rebuild boundaries, and diagnostics

The five exact pinned registrations at 731, 1704, 1728, 2267,
and 2537 passed. On the native runtime a stationary mouse continues
hovering while the owning widget is removed. The next frame frees
both the keyed overlay and the tooltip annotation; the disposed
controller cannot reopen it. Connecting and disconnecting a mouse
does not rebuild the anchor. Explicit show and global dismissal
also leave the counted anchor untouched, and intermediate opacity
frames do not invoke the popup builder again.

Rust's Debug output uses Rust's formatting rather than Dart's
DiagnosticsNode strings. The matching fields expose the semantic
tooltip, trigger mode, enableFeedback, and the three configured
timers. Default hover and touch delays are 0 and 1.5 seconds, and a
configured 1/2 second pair does not change the 100 ms exit delay.
All five focused native lifecycle and diagnostics tests passed.

## Platform touch feedback

The exact pinned Android-default haptic registration at 1507
passed. A mounted native tooltip's accepted long press now sends
one default vibration through the existing window haptic sink.
The test decodes the actual Flutter-compatible platform method
and verifies its null argument. It also checks that disabling
feedback suppresses the request, that iOS long press selects a
click and heavy impact, that Android tap selects a click, and
that desktop long press produces neither. Hover-opening does not
play feedback or cause a subsequent press to repeat it while
already open. These tests verify requests sent to a host adapter,
not haptic output on physical devices.

All 26 focused native tooltip, platform haptic codec, and long-press
drag feedback tests passed.

## Explicitly empty and absent labels are different

The upstream idle-overlay cases do not actually supply an empty
label. The additional pinned probe `raw_tooltip_empty_semantics_test.dart`
passes both active long-press scenarios: empty text leaves the anchor
unchanged and never opens a visual tooltip; a null label still allows
the builder to appear without an annotation.

The native paired probe first failed because both labels opened the
visual tooltip. The corrected descriptor treats an explicitly empty
label as passthrough. Clearing the annotation instead retains the
visual behavior. The change also leaves the existing controller's
programmatic state intact if content is temporarily absent.
The paired reference and native tests passed. This is added probe
coverage, not a new upstream registration.
