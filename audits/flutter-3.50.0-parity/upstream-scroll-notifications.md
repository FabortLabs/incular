# Scroll notification geometry, depth, and routing

Pinned Flutter 3.50.0 `widgets/scroll_notification_test.dart:10,72,115,172,218`
passed on Linux. Three originals have mounted native counterparts:

- Initial layout and later content resize dispatch exactly one metrics
  notification with the current extent snapshot. Ordinary touch sends
  Start, UserScroll, Update, End, and idle UserScroll, with no metrics
  publication. Identical relayout sends nothing.
- An inner viewport's five notifications reach inner and outer listeners
  with depths 0 and 1 respectively.
- The same five arrive at the home listener when the nested view is
  hosted by a mounted WidgetsApp.

Shrinking the content from 1,000px to 500px after a 10px touch used to
emit an extra Update of -10px. Flutter corrects the attached position's
pixels during layout without reporting user activity. Incular now also
treats this as a metrics change rather than a scroll update, while
retaining direct unattached controller behavior and deferred jumps.
All 34 adjacent focused widget tests and 35 scroll core tests passed.
The wider list target still has 38 older failed assertions, with no
new failures; the former prototype test is green.

## Remaining payload and observer

The basic lifecycle and observer registrations also require drag
details on Start, Update and End. Native updates expose a local
pointer position, but the other lifecycle details and full positions
are missing. The observer descriptor currently does not install a
retained subscription scope. These two cases remain reference-only.

## Observer lookup and listener lifecycle

A mounted ScrollNotificationObserver now publishes its nearest retained
state to descendants. It delivers the same Start, UserScroll, Update,
End, and idle sequence without blocking the next ancestor. Layout
metrics become a zero-delta Update for observer subscribers only, while
outer listeners still see Metrics. The first layout of a viewport
created by a Builder now refreshes its routed subscriptions before
publishing metrics, instead of missing that initial event.

An observer keeps listeners across a compatible child rebuild, and
dropping a registration before its turn removes it from that dispatch.
The 38 focused native tests passed. The original observer registration
is partial until its drag-details assertions can also be paired.
