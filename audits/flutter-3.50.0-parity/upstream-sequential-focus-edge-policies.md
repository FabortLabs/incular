# Sequential focus scope and route edges

Flutter 3.50.0, `ab2912035e160d9cad6306df307576da6128ebdb`:
`packages/flutter/test/widgets/focus_traversal_test.dart:3817` passed.
It changes an existing FocusScopeNode from its default closed loop to leave
the view, then stop and wrap in reverse. The mounted Incular runtime runs the
same transitions. It compares each leaf's primary focus and checks whether
the operation reports movement. It also checks that a Tab that leaves focus
is not consumed by the framework.

The native default route case uses a real RouteOutlet and passes both
wrap directions, matching the Linux branch of the pinned original
`Default route edge traversal behavior` (line 3749). The original's web
branch also passed in pinned Chromium. In the actual mounted Incular WASM
route, the equivalent next/previous focus actions return true within
the route, then return false and leave neither target focused at either
edge. A Tab also remains unhandled at the runtime dispatcher. This
pairs the original's framework action contract.

## Real browser traversal beyond the route

Winit used to cancel the browser's DOM event before Incular returned
the route's unhandled Tab. The browser-specific gate now preserves
the original Tab or Shift+Tab when the retained route explicitly
releases it. Normal in-route and stopped traversal still cancels the
browser default. A forwarded editor or semantic key can release its
original DOM event too, with the canvas providing the actual position
in the surrounding page's Tab order.

The focused `native-probes/browser-tab-handoff/run.sh` drives the
production WGPU/Winit web host and a mounted route with both a canvas
focus target and a real editor textarea. Chromium confirms all five
keydowns are trusted. Tab and Shift+Tab stay inside the route when
appropriate, then land on the preceding and following HTML controls
at the two edges. A later frame does not retake DOM focus. The native
host test distinguishes Stop, ClosedLoop, and an actual LeaveView
keydown; its keyup does not repeat the handoff. This authored fixture
adds no extra Flutter registration.

An authored pinned and native comparison also drives Tab across an inner
ParentScope in both directions. After crossing the boundary, returning
enters from the approached edge rather than restoring a stale child as
if the previous traversal never escaped. Focus history is retained for
scopes that were not exited via this edge policy.

All 54 focused native tests passed in `flutter350_focus_edge_policies`,
`flutter350_focus_key_routing`, `flutter350_focus_scope_nodes`, and
`flutter_focus_traversal_upstream_parity`. The authored probe passed in
the pinned reference and adds no original-registration credit.
