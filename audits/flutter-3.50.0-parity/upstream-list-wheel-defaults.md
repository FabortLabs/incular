# List wheel viewport defaults and construction

Pinned `widgets/list_wheel_scroll_view_test.dart` :18, :59, :76, :192
and :203 passed. The empty native wheel occupies the same 800 × 600
viewport. Checked native constructors reject negative diameter or
magnification and opacity outside [0, 1]; zero opacity remains valid.

The oversized native wheel initially emitted no viewport clip at all.
The retained render now evaluates the reference's untransformed content
overflow and applies its rectangular clip only when needed. The
native paint stream first contains a hard-edge clip for a 2,000 px
row, then antialiasing after an update to the same render object.
Explicit clip opt-out removes it; restoring the default does not emit
a clip for a 50 px row that fits. Returning to the oversized row
restores the hard-edge clip on that same render object. This adds
neither a painted stroke nor a different rendering backend.

Three focused native wheel checks and seven adjacent runtime wheel
checks passed.
