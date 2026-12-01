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
