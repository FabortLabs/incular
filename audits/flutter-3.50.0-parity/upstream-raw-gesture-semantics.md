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
