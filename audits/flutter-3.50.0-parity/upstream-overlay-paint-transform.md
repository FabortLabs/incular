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

The low-level regression and 15 adjacent render/overlay controls
passed. This batch protects the source matrix but does not yet
compare the full layout-built overlay registration.
