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

## Exclusive controller ownership

Pinned :581 checks that attaching a controller to a second portal
reports both the failed attachment and the existing owner. Incular
now rejects two retained declarations for one controller in the same
view even when neither has shown its popup. The mount error identifies
the original and attempted portal anchors.

Pinned :1899 queues show before a global-key relocation. The matching
mounted regression confirms the old anchor survives the relocation,
the controller remains showing, and exactly one popup is painted.
All seven focused native tests passed. The three pinned originals
(:581, :1899, :1955) passed.

The :1955 comparison now transfers the same live keyed portal from a
100×100 manual overlay to a separate 160×160 manual overlay. Both hosts
and the ordinary anchor retain identity. Flutter and Incular show a
single popup, route an actual pointer only at its new position, and
preserve controller visibility. Resizing the departed host to 130×130
does not call the popup builder; resizing its current owner to 190×190
calls it once, moves the hit region and leaves no hits at the old point.
The mounted native display records exactly one popup each frame. The
unchanged original, authored Flutter probe and seven native sizing
tests passed.

## Retained ownership across views and lazy mounting

A retained ownership lease rejects a controller already attached in a
different view. Dropping the rejected view does not affect the original
popup. The owner releases the lease on unmount or tree teardown, and its
old show state does not follow the controller to a new portal. A fresh
show queued while detached is used at the next mount. A pinned authored
probe independently verifies Flutter's removal, remount, and detached
show sequence. It does not count as an upstream registration.

The pinned :810 original and the mounted Incular test both verify that a
hidden portal cannot evaluate a builder which would fail if called. The
native test additionally shows the portal, checks its actual paint, and
checks it stops building and painting after hiding. All nine focused native
cases passed. Transfer between distinct overlay hosts remains a separate
case.

## Replacing the controller of one mounted portal

Before the fix, replacing a visible portal's controller with a fresh one
removed its popup. A mount now owns its visible order; a detached controller
owns only its queued show. A replacement keeps the existing order unless it
queued a newer show. The old controller is detached and can no longer change
the mounted popup. Native tests verify retained popup element identity, both
siblings' actual paint and hit ordering, isolation of the old controller, and
dismissal through the replacement. All ten focused portal tests passed.

The authored pinned probe verifies the fresh-controller swap and a swap with
an older pending show, including element identity and the actual pointer hit.
On a swap with a newer pending show, pinned Flutter 3.50.0 instead throws
`cachedLocation._zOrderIndex == zOrderIndex`. Incular intentionally keeps
the popup mounted and raises it in that case. The probe is not an original
test registration and does not change the paired total.

## Positioned content and pointer edges

Pinned :842 and :893 match using the real controller and a view-space
layout builder with a Stack and Positioned child. A 30×30 popup keeps its
origin while resizing to 50×50. Moving a 1×1 detector from (0,0) to (50,50)
keeps its element, clears the old hit region, and accepts the new center.

The additional pinned probe checks all four edges. The native baseline
incorrectly accepted a tap exactly on the right edge. Both retained and
raw pointer traversals now use Flutter's half-open RenderBox check once,
before ordinary hit processing, and leave special transform and Positioned
forwarding rules in place. The top/left corner hits; right, bottom, and the
pixel just outside do not. The sibling absorber regression now uses the
original childless detector: a zero-width shrink child had been masking the
bug. All three original overlay checks, the authored boundary probe, the
original absorber case, and the focused native runtime and widget controls
passed.
