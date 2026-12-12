# Live image stream ownership in mounted widgets

The unchanged widget tests at `widgets/image_test.dart:434,883,917,
2365,2756,2772` passed on Flutter 3.50.0.

A provider image now registers a live use for each mounted observing
element, including separate mounts of a cloned widget descriptor. That
registration is released on replacement or disposal, independently of
the descriptor's lifetime. With two pending bundle sources and five
mounted images, there are two live cache entries, no pending LRU
entries when retention is zero, and one actual fetch per source.
The five mounted paints share the two real decoded resources.
Removing the first source and then the last widget leaves one live
cache entry and then none.

TickerMode and reduced-motion scopes still listen for the first
frame. Once the first image is available, a muted mount holds the
stream and its currently displayed pixels but does not observe later
frame notifications. Re-enabling paints the source's current image
without a fresh resolution; intervening frames are not replayed.
Controls also exercise a completed source going from active to muted
and back. Regular and animated providers use the same scope policy.

The three private listener-inspection tests have a diagnostic difference:
Flutter observes its cache and widget as two separate registrations
before completion; Incular tracks one active widget listener group and
the bundle cache tracks pending work independently. Flutter also exposes
private state-string formatting that does not apply to Incular. These
three cases are compared mismatches for those details, even though the
external detach and pause behavior is covered.

## Same-frame handoff without cache retention

The original **2365** unkeyed replacement now reuses the surviving
source and paints its existing resource immediately, matching the
unchanged Flutter reference. When an old mount is removed, only its live
stream lease survives until this tree finishes layout, while its chunk
callback and deferred resolution context detach right away. A mounted
replacement can acquire the same source during that transaction.

An additional pinned Flutter probe and native control replace an entire
root, then remove all observers and finish an empty frame. The same-frame
replacement keeps the old source; mounting again after the empty frame
starts a new decode. This scopes the handoff to a single frame and leaves
cache admission and retention limits unchanged.
