# TrackingScrollController

Pinned Flutter passed the two original registrations in
`tracking_scroll_controller_test.dart` and `nested_scroll_view_test.dart:786`.
The native tests use one tracker with a distinct metric position for
each viewport, preserving the single-writer invariant on individual
scroll positions while letting one tracker drive the group.

- Moving the first vertical body to 110 px gives the incoming pages
  the same offset, with the second row at y=-10 and the first row
  out of the viewport. After the last position detaches the tracker
  returns to its configured baseline, not the stale offset.
- The normal mounted attach and detach callbacks fire exactly once
  each.
- Three nested views keep their own attachments. A 50 px tracked
  jump leaves the incoming header at 150 px; a jump to zero restores
  200 px for the next view.
- An authored completion check holds one attached body at its
  target and verifies the group future still waits for the other
  body to finish its 100 ms drive. It earns no registration credit.

In Rust, `tracker.create_position()` hands a distinct controller
position to each viewport. Initial offset is sampled when that
position attaches, even if its widget descriptor was built earlier.
