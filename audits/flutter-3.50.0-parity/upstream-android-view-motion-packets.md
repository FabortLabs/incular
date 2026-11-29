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
