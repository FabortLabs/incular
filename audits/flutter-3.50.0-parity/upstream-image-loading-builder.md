# Image chunk delivery and loading-builder changes

Five exact pinned originals in `widgets/image_test.dart` passed.
The native regressions mount a real Runtime, publish provider progress
and decoded frames, check frame scheduling, and inspect actual retained
placeholder and painter output. On the original baseline, a pending
chunk requested a frame even without a loading builder. Removing the
builder did not stop these unnecessary frames.

The provider widget now observes frame/error completion independently
of progress. It registers a new non-replaying progress listener only
while a loading builder needs it. Installing the builder on the same
mounted image and stream does not replay a past event; an identical
new report still requests a frame. Removing the builder drops its
progress edge without resolving the provider again. The frame builder's
wrapper remains inside the loading builder's wrapper. Real progress at
10 and 30 bytes replaces the pending image with a placeholder, and the
completed decoded handle replaces that placeholder.

The initial check of :2137 used a native one-shot completer, which
rejects a late chunk after the first decoded frame. The later
[frame-sequence comparison](upstream-image-stream-recovery.md#accepted-late-chunks-do-not-wake-a-frame-only-image)
adds an accepted late report and completes this comparison.

Forty-eight focused native tests passed (runtime loading builders,
animated providers, asynchronous decoration images, widget-provider
controls, and stream chunk delivery). No workspace-wide tests ran.
