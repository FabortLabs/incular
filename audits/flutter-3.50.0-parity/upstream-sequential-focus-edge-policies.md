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
pairs the original's framework action contract. The trusted browser
key's default behavior outside the runtime is tracked separately:
Winit cancels the DOM event by default before dispatch.

An authored pinned and native comparison also drives Tab across an inner
ParentScope in both directions. After crossing the boundary, returning
enters from the approached edge rather than restoring a stale child as
if the previous traversal never escaped. Focus history is retained for
scopes that were not exited via this edge policy.

All 54 focused native tests passed in `flutter350_focus_edge_policies`,
`flutter350_focus_key_routing`, `flutter350_focus_scope_nodes`, and
`flutter_focus_traversal_upstream_parity`. The authored probe passed in
the pinned reference and adds no original-registration credit.
