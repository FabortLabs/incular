# Android embedded-view motion packets

Pinned originals `services/platform_views_test.dart:444,501` passed.
The portable Android embedding converter reproduces the payloads at
the motion-event boundary. Ten framework move samples tagged as one
native change send one ACTION_MOVE with all ten contacts. A lifted
pointer releases its Android ID. When the next pointer reuses ID 0,
its coordinates come before those for the older ID 1, and the pressed
pointer index packed in ACTION_POINTER_DOWN is 0. The subsequent
split move sends x coordinates [31,21] in exactly that same order.

The native controls also check batched synthetic coordinates, contact
areas, eraser tool type, source ID, capture time, native event ID and
the release/cancel lifetime. Three focused adapter tests passed.
This is the portable MotionEvent payload; the stock Android shell
does not yet supply a real embedded-view renderer or run these packets
through a physical native view.

## Pointer and motion event diagnostic strings

The unchanged `services/platform_views_test.dart:681` passed. The
three native diagnostic values now emit the same field names,
field order, empty-list spelling and decimal zeros. The motion
packet still has one combined storage slot per pointer; its
properties/coordinates accessors and diagnostic lists derive
from those slots in the same order. A real two-pointer packet
covers this order, and a separate native control covers
fractional values, signed zero and non-finite spellings without
a global debug precision setting. Native coordinates retain f32
precision; arbitrary Dart f64 rounding is not claimed.
All nine focused motion and gesture-transport checks passed.
