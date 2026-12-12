# Row and Column placement in mounted trees

## Row

The exact `widgets/row_test.dart` suite covers the 800×600 viewport
in both reading directions. The matched native cases check the row's
size, every child's measured size and horizontal parent-relative offset,
and the actual child paint callbacks. Default start alignment, expanded
allocation, center, end, space-between, space-around, space-evenly, and
shrink wrapping match. RTL reverses placement, not callback order.

Without an explicit or inherited direction, the eight direction-dependent
cases fail before any child paints in debug builds. Flutter asserts on a
missing `textDirection`; Incular returns `MissingDirectionality` with a
direction-specific reason. A single centered child is still legal with
no direction: a zero-sized row constrains its height to zero without
capping its 100px width. The explicit LTR and RTL controls agree.

Default spacing is zero. Changing spacing from 8px to 18px while the
same row is mounted changes its shrink-wrapped width from 316px to
336px, with the height unchanged at 100px.

Native target: `cargo test --locked -p incular-runtime --test flutter350_row_paint_order`.

## Column

Twenty exact registrations in `widgets/column_test.dart` ran in both
vertical directions. The mounted native cases check the 100×600 column,
each child's size and parent-relative vertical offset, and the 400px
expanded share. Reversing the vertical direction changes placement
without changing any measured sizes. The same mounted column switches
from maximum height to a 250px shrink wrap in both directions.

Inside a zero-size box, a column stays at zero while its single child
keeps its 100px height and is constrained to zero width. Default
spacing is zero; the 8px-to-18px update changes height from 316px to
336px with width unchanged.

Native target: `cargo test --locked -p incular-runtime --test flutter350_column_placement`.
All 49 original registrations and all ten native tests passed.
