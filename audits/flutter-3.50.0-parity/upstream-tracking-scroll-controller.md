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

## Attaching a second view from a scroll-start callback

The authored pinned probe starts with two laid-out lists. The first
controller initially owns only the first position. Its synchronous
ScrollStart callback attaches the second position. A jump still visits
the original snapshot and leaves the second list at zero. A 100 ms
animation starts both lists synchronously and then moves both through
75 px at 50 ms to 150 px at completion.

The native mounted regression uses an independent second runtime
attached to the same tracking controller from the first Start callback.
Before the fix the second view joined the controller but received no
Start because the animation iterated the initial snapshot. Nonzero
animations now visit the live attachment order with no active group
borrow when invoking a position. The returned completion waits for
both positions. Immediate jumps and Incular's zero-duration fallback
still visit only the initial snapshot. A new tracking view may inherit
the last offset, but that does not dispatch a Start for the jump.

Both pinned authored cases and all ten focused native controller and
notification checks passed. There is no original registration credit.
