# OverlayPortal controller and in-view ordering

Pinned Flutter `widgets/overlay_portal_test.dart` was used to compare
controlled visibility and real retained paint ordering. An Incular
`OverlayPortalController` can show before mount; the controller-managed
popup builder only mounts when shown. Re-showing an existing popup
updates its chronological sibling order, not its element identity.
Uncontrolled partitions stay in their original places. The in-view hit
test takes the same top sibling as the draw order; neither operation
promotes unrelated focus or changes the anchor layout.

The existing flat display list keeps surface identities and nested
parent partitions. Its lift cache includes the explicit order, so a
re-show can change layering even when the retained paint buffers are
shared. No ordering map is allocated if no live controller supplies
an order.

The mounted regressions check same-frame hide/removal, a pre-mount
show inside a deferred TableRow cell with actual 10×10 popup layout,
and a zero-area viewport. The latter goes one frame beyond the original
to confirm a zero-size show still does not paint ink. These comparisons
cover retained in-view compositing, not OS-native popup window ordering
or duplicate-controller diagnostics.

Pinned :419, :456, :1197, :2914, :2973, and :3476 all passed.
The mounted native reparent preserves the actual global-key anchor
and popup, retains the original sibling paint order, and also moves the
anchor back while hiding without leaving a stale overlay. All five
new runtime tests and the partition/overlay-layout controls passed.
The older tooltip lifecycle suite reports 19 passes and the same
three baseline failures at `a0c101a` (builder call count, placement,
and hover-entry timing); those assertions were not changed.
