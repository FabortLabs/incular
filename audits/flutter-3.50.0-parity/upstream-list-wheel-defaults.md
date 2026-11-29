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

## Controller attachment, saved selection, and measured rows

Pinned :86, :122, :186, :496, :514, and :534 passed. Native mounting of
an empty wheel announces its controller once and unmounting detaches
it once, even after three frames. The configured diagnostic label is
retained and appears in the controller's display text.

With a stable ancestor PageStorage key and fresh wheel/controller
instances, native selection starts at 2, moves to 20, restores 20
rather than the second controller's initial 25, and then uses 10
when offset storage is disabled. The actual selected row stays at
(200, 250), and logical offsets are 200, 2,000 and 1,000 px.

The one-row and 100-row wheels both use their full 800 × 600 parent.
A child requesting 200 × 200 is measured at 200 × 50 with an item
extent of 50, and still paints. Seven targeted checks and seven
adjacent wheel checks passed.
