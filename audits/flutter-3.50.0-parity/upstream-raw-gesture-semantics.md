# Raw gesture detector semantic delegates

## Custom delegate replacement and dispatch

Pinned `gesture_detector_semantics_test.dart:298,334` passed. A custom
delegate now describes a RawGestureDetector's own accessibility actions,
independent of the instantiated pointer recognizers. Replacing tap with
long press updates the existing semantic node without leaving the old
callback or action behind. Tap, long press, left scroll, and up scroll
each call only the active custom callback. Directional requests derive
their deltas and center from the mounted detector: left is -80 on a
100-wide box, up is -64 on an 80-high box. The event has no source
timestamp, like Flutter's synthetic accessibility event.

A native control performs an actual physical pointer press before and
after excluding gesture semantics. It still runs the separate recognizer
and does not call the custom semantic action. All nine focused gesture
semantics, directional, and phase checks passed. Default mapping from
raw recognizer type is tracked separately.

## Default tap and long-press delegates

The nine pinned originals at `gesture_detector_semantics_test.dart:226,262,
393,413,429,472,488,506,833` passed. The default RawGestureDetector now reads
the semantic role of its live, initialized recognizers. An installed tap
or long-press recognizer advertises its action even with no user callbacks;
a missing recognizer does not. A dedicated TapGestureRecognizer uses the
existing pointer state machine. Replacing a recognizer swaps advertised
actions on the retained semantic node, and moving from default to custom
and back restores the default actions without remounting it.

A semantic tap calls primary down, up, and tap in that order with an Unknown
device; it does not call the secondary, tertiary, or cancel callbacks.
A semantic long press calls down, start, hold, end, and up, without a
physical device, movement, cancellation, or release velocity. The callbacks
use the actual mounted local and global center. Both sequences invoke the
configured callbacks without feeding simulated touches to the arena.
All seven raw-gesture semantics cases and two adjacent semantic phase checks
passed. Axis-specific and pan roles are a separate follow-up.

## Default directional drag and pan

The seven pinned originals at `gesture_detector_semantics_test.dart:144,
551,571,615,702,722,747` passed. An installed horizontal or vertical
recognizer advertises both directions on its own axis, even without
callbacks. Pan advertises all four. Without either matching recognizer,
the corresponding pair is absent. The actual callbacks use the mounted
center and signed 0.8× widget extent. Axis-specific down/start/update/end
run before the independent pan phases, regardless of factory order; only
the axis-specific end has a primary velocity, zero.

A stateful LayoutBuilder swaps the live horizontal factory for a tap
factory during layout while preserving the raw detector's semantic
identity. That frame installs the new handler and invalidates the retired
scroll action. The builder revision, factory replacement, and action
dispatch are all part of the real mounted runtime. All 16 focused raw,
directional, and phase checks passed.
