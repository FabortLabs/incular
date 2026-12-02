# Scroll semantics while a dragged item leaves its original slot

Pinned `widgets/draggable_test.dart:3540` passed unchanged. A separate
instrumented copy measured the exact 84 px target, 680 px spacer and
three 14 px source widths. The horizontal offset stays at zero, and
the range drops from 6 px to zero once the original drag child collapses.
Flutter removes the directional action and the N label in that same
frame but keeps the absolute action for one extra pump. It is absent
on each of the next two pumps while the drag remains active.

The native counterpart reproduces the widths, real pointer move by
(300, 300), zero offset, reduced range, stable viewport/neighbor nodes,
LTR labels and two-pane viewport tags. The N label leaves the published
tree and returns on release. The absolute action is withdrawn in the
same frame as the directional action, so it never advertises a zero
range. This frame-timing difference remains recorded; the native code
does not intentionally recreate the stale action. With a second fixture
that leaves 12 px of overflow, both actions stay available during a drag.

Both new native cases and four adjacent feedback/scroll semantics checks
passed. The authored measurements add no original-registration credit.
