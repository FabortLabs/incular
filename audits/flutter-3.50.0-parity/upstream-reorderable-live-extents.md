# Live layout dimensions for reorderable lists

The pinned Flutter original `widgets/reorderable_list_test.dart:1341` and
its native counterpart mount five intrinsic text rows constrained to 10,
20, 30, 40, and 50 logical pixels. Incular also verifies that the callback
first runs in layout, receives the 800×600 viewport dimensions, and never
runs past the declared item count.

Flutter's additional pinned probe and the native pointer test drag the first
row past the last. The new order re-evaluates the extents at the same scroll
and cross-axis dimensions, rather than reusing the previous visual slots.
The final row begins at 140. After a width change from 100 to 200, the
penultimate row starts at 120 and has a 60-pixel extent. The extra reference
probe pumps the lift before release; it does not imply parity for releasing
before any Flutter animation frame.

Both box and raw reorderable descriptors share the varied-list prefix
and derive drop slots from the same offsets used in layout. Retained
logical IDs still identify children, but callback sizes belong to the
current visual slots. Resolved extents are not overwritten by child
measurement. The indexed and explicitly fixed APIs retain their prior
behavior.

Verification: one pinned original, one authored Flutter pointer probe,
ten native reorder tests, nineteen neighboring scroll/page/reorder tests,
and all five live-varied-list tests.

## Measure rows rather than prototype wrappers

The older `scroll_pages_reorder` target reported one extra child in
the prototype case. It was counting a viewport child that belongs to
the prototype measurement subtree, not a fourth rendered row. Locate
the three actual keyed rows and assert their exact top offsets and
heights for fixed, variable, and prototype extents. The controller
handoff checks that the replacement's two rows remain mounted after
the old controller changes its count.

All 19 focused native checks now pass. The three unchanged Flutter
extent registrations at :1341, :1444 and :2000 also passed on recheck.
The earlier coverage entries stand; this is a native test correction,
not a production layout change.
