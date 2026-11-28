# Cache dry intrinsic dimensions independently

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`, `rendering/cached_intrinsics_test.dart:76`. The original passed.

The retained Incular fixture counts actual dry constraint transform calls. It queries min/max width and height at Flutter's three cross extents (0, 100, 200), rereads them forwards and backwards, and expects exactly 12 calculations rather than relying on the coincidental equality of repeated sizes. Before the fix a repeat read doubled the call count. Updating either the existing box or its child invalidates the cached result without requiring wet layout first.

The cache is sparse and scoped to render identity, query kind, axis, and cross extent. Layout invalidation, child topology changes, and removal invalidate affected entries. Pending application fonts bypass stale entries until the tree refreshes.

Focused native tests passed: the new cache regression, all 7 box-constraint tests, and all 11 flex-intrinsics tests. No full workspace tests were run.
