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
