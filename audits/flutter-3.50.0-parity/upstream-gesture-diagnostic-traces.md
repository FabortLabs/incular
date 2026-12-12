# Gesture arena and tap callback diagnostics

Pinned Flutter `gestures/debug_test.dart` lines 10, 68 and 127 were
replayed against Incular's real managed arena, pointer recognizer
and deferred tap dispatch. Arena diagnostics and callback tracing
are independent and opt-in. Opening, adding, closing, routing
down/up, sweeping, publishing the winner, and invoking
TapDown/TapUp/Tap were compared in order. When both channels are
enabled the winner is visible before the callback trace. Turning a
channel off does not suppress the actual input callbacks.

The native fixture checks actual down and up positions, no
notification during the pending input route, no duplicate result
after draining deferred resolution, and no output on disposal.
All three originals and 20 targeted native arena/callback tests
passed. The ledger marks these three partial rather than pairing
them: Dart's runtime-type/hash formatting, recognizer-state text
and indentation are not duplicated by the native typed trace API.

## Pointer descriptions and tap-down state

A raw pointer sample now has brief and full single-line descriptions.
They use the recorded event phase, global position, and (when distinct)
local position; full output includes the real device, button mask,
contact, and synthesized marker rather than manufacturing defaults.

The tap diagnostic snapshot reads the real recognizer state and does not
change gesture arbitration. A raw primary-button press makes it possible
but does not report tap-down early. At the press timeout it reports
“sent tap down” exactly once; cancellation restores the ready state.
The formatted preview leaves out Dart object address hashes.

The pinned `gestures/events_test.dart:14` and
`gestures/debug_test.dart:207` originals passed, as did seven focused
native tests covering these descriptions and neighboring callbacks.

## Callback detail properties

The callback detail types now expose ordered inspector properties generated
from their actual positions, device, movement, velocity, force, and count.
Scale details now have Flutter-style identity defaults with zero contacts;
the explicit two-contact native constructor still behaves as before.
Seven focused native scenarios verify the property order, null values,
one-decimal diagnostic rounding, and real nonzero fields. Four adjacent
scale and pointer regressions also passed.

The pinned `gestures/debug_test.dart:223` and the complete native detail
matrix now match. Serial tap up and tap-drag down/start/update store an
optional device, using `None` for omitted constructor metadata and
`Some(PointerDeviceKind::Unknown)` for an actual reported unknown device.
Serial tap up defaults to one tap at the origin, like Flutter. Live raw
pointer sequences verify the real tap and pan recognizers retain
`Some(Unknown)`; they do not switch to omitted metadata. The other
callback types still require a device or omit the field as specified by
their existing contracts. All 76 targeted gesture checks passed.

## The pending release is no longer a tracked press

After the actual pointer-up is routed, the recognizer reports `ready`
while its final global/local position and original button remain
available to the arena's winner diagnostics. It does not invoke the tap
until dispatch; afterwards the final position is cleared. That snapshot
is compared with the pinned winner stage in `debug_test.dart:10`. The
complete formatted arena and callback traces still remain partial.

## Arena console lines use live contender state

The unchanged pinned `debugPrintGestureArenaDiagnostics` at :10 passes.
A native real tap routes the same press and release through the managed
arena. Its independently enabled console reports the exact opening,
adding, closing, sweeping, and winning lines, including the initial
button and final position from the recognizer. Pending contact and
release routing emit no premature lines, and disposal after resolution
is silent. Incular replaces Dart's object hash with a stable registration
token in the five-character field that the original test ignores.
The `describe_for_trace` hook allows the contestant to format its own live
state; it is not called on the ordinary input path with the console off.
Twelve focused native tests passed. The two callback-console originals
remain separate from this result.

## Callback console runs at invocation, independently of arena output

The unchanged pinned callback-only and combined registrations :68 and
:127 passed. Native `dispatch_in_arena` reports the same three lines using
the winning registration and the real pending button/position data.
The trace reaches the observer before each actual callback; TapDown
has the pre-win snapshot, then TapUp and Tap record the won arena and
completed down check. The combined output places the sweep and winner
first and indents the three callbacks by the reference amount. The
callback-only version prints no arena lines and has no indentation.
Neither variant emits on routing the pending event, deferred drain, or
disposal. Checked exact content at every stage, with a native token in
the original's ignored object-hash field. The five focused targets
passed all 60 native tests, including forced and ordinary cancellation.
