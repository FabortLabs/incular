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

There is a remaining delta in **2365**. With no retained cache and
unkeyed replacement of all old observing mounts, Incular can release
both observers of the surviving source before the replacement binds.
The test observes a transient empty paint and a second fetch of that
source. With a keyed surviving mount the same two resources are used
throughout and no request is repeated. The unkeyed case is a compared
mismatch, not a full match.
