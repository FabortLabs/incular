# RawScrollbar descendant notifications

The pinned Flutter 3.50.0 originals at
`packages/flutter/test/widgets/scrollbar_test.dart:2035,2098,3561`
passed. The [native comparison](../../crates/incular-runtime/tests/flutter350_raw_scrollbar_notifications.rs)
uses real nested vertical and horizontal viewports and real pointer events.

- The predicate observes the inner depth-one metrics before the outer
  depth-zero metrics. The normalized initial events are scroll updates
  in the predicate, including for a zero-area inner viewport. Every
  newly attached viewport now publishes its initial snapshot once,
  even when it equals the numeric defaults.
- A vertical bar with an attached vertical controller sees but does not
  use otherwise accepted horizontal notifications for its painter. An
  orthogonal jump to ten pixels leaves the vertical thumb at x=794,
  y=0, width 6, height 360.
- The second scrollbar can accept only depth-one events. With both
  thumbs mounted, moving the vertical thumb does not move the
  horizontal position, and vice versa. The painted thumbs finish
  ten pixels along their own axes.
- An [authored pinned test](reference-probes/test/raw_scrollbar_notification_filter_test.dart)
  and native control verify that the predicate is not observation-only.
  Rejecting an update leaves the previously painted thumb unchanged
  while the actual content moves. Accepting the next update advances
  the thumb to the correct geometry.

The optional predicate uses the existing descendant notification
listener, including its depth calculation. A raw bar without a custom
predicate retains its existing direct controller path.
