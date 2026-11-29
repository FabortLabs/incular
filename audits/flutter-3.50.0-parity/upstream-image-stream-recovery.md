# An image can recover from a stream error

The pinned Flutter original `widgets/image_test.dart:2806` passed.
It leaves a provider mounted through progress, a recoverable error,
and a good image. The frame wrapper is visible initially; the error
builder replaces it only while the stream is failed; the later good
frame brings the wrapper and actual image back. The same retained
native provider also resolves just once and receives the exact error.

The opt-in frame publisher now supports recoverable errors and
subsequent frames on that same stream. First-outcome listeners remain
one-shot: a subscriber that publishes a recovery frame from inside its
error callback cannot replace the error for the other subscribers in
that dispatch. The ordinary one-shot completer and explicit terminal
failure still prohibit recovery.

## Accepted late chunks do not wake a frame-only image

The same frame publisher can dispatch a progress packet after the
first ready frame without replacing its pixels. The runtime fixture
for :2137 sends the original 10 / 100-byte packet before completion,
publishes the image, then sends the same packet again. A separate
stream listener proves that the late packet actually arrives;
the image still paints the same loaded frame and the runtime schedules
no redraw without a loading builder. This upgrades the previously
partial comparison, which only exercised a one-shot publisher that
rejected the late packet.

Thirty-one focused native runtime, decoration and stream tests passed.
The selected Flutter failure-on-key, failure-on-load and unhandled
failure cases (:2579, :2599, :2619) passed but were not included in
this native comparison; key acquisition and framework error reporting
remain separate from stream recovery.
