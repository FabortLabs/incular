# Full paint transforms for overlay anchors

The unchanged `widgets/overlay_portal_test.dart:3401` passed.
The pinned overlay receives the anchor's full Matrix4 after its
parent finishes layout. It observes translations (10, 0, 123) and
(0, 20, 321) after padding and depth change.

The first native test queries the actual mounted transform and
its directly laid-out child. The old path silently projected a
pure Z translation to the identity. The widget now keeps the
original Matrix4 for paint-transform queries when it differs
from the affine projection. Its pivot and layout offsets still
apply. WGPU drawing and pointer coordinates still use the
existing XY projection; variable perspective has not been
enabled by this change.

The opt-in `overlay_child_paint_transform_builder` publishes the full
anchor-to-view paint matrix after regular child layout. The mounted runtime
regression matches the two exact matrices, confirms the anchor is retained,
and further checks that a Z-only change to −45 updates the callback without
moving the XY anchor. An unchanged frame does not call the builder again.
Ordinary layout-built overlays do not walk the full matrix chain.

Validation: the unchanged Flutter original, 18 runtime overlay tests,
15 render-proxy tests and one existing layout-builder control passed.
This compares the owning view's overlay; it does not verify a bounded
nested OverlayHost or perspective rendering.

The public API has since consolidated this callback into
`overlay_child_layout_builder`; it now reads the full matrix from
`info.child_paint_transform`. The core geometry and Z-only
invalidation checks are the same. Internal bounds-only callbacks
still do not walk the full matrix chain.

## Moving the measured overlay as a whole

The pinned authored manual-overlay probe changes the host translation
from (10,20) to (70,90) while the public anchor size, matrix and overlay
size stay fixed in overlay coordinates. Flutter does not call the
layout builder again. The same popup moves from (40,60) to (100,130);
only the new location accepts the pointer.

The native baseline rebuilt the popup once for a private host transform
that the public builder cannot observe. It also rejected the new hit
outside a transparent component builder's synthetic bounds. Now the
placement data always follows the host, but the public layout call is
invalidated only by its own input; private builders retain their broader
geometry dependencies. Context-free component builders forward hits
outside their synthetic box to the transformed child. Actual tight
layout and pointer boundaries are still respected.

The native test checks unchanged builder count and popup identity,
actual first-frame paint at the new rect, and old/new hit positions.
Four pinned authored and 30 focused native tests passed, including the
tight-ancestor and transformHitTests controls. No original registration
credit is added by this authored case.

## An overlay can have local layout while its view transform is singular

The same pinned probe scales the entire overlay host to zero and then
restores its translation. The popup remains laid out at 12×10 and the
public child-to-overlay geometry never changes. The collapsed host
cannot receive pointer hits; input returns when its scale is restored.

Native used to replace the anchor rectangle with empty geometry when
the host-to-view inverse was unavailable, calling the builder again.
For public layout info, a direct child-to-overlay matrix now supplies
the local affine projection without requiring a view-space inverse.
The test retains the original popup element and layout through scale
zero, rejects the hit while collapsed, and verifies the restored bounds
and hit. Four pinned authored tests and the same 30 focused native
tests passed. No original registration was added.

## The moved popup re-evaluates a stationary mouse

With a mouse resting two pixels inside the visible popup, both pinned
Flutter and Incular report one local (2,2) enter. Moving only the host
away reports one exit in the previous local space; moving it back
reports one enter, without moving the mouse or invoking the popup
builder. The earlier taps explicitly use touch devices so they do not
leave a second hover device active. Four pinned authored cases and
29 focused native overlay and mouse tracker tests passed.
