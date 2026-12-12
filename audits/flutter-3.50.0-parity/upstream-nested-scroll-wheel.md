# NestedScrollView pointer scroll

The original :2516 and :2539 passed on the pinned Flutter 3.50.0
runner and in mounted native fixtures. An ordinary wheel sample over
the body now collapses the header first. After 20 px samples from the
original body and header hit locations, its measured height is
180, 160, and 140 px, with the inner position still at zero.

The native bouncing-policy control scrolls +20 to outer offset 20,
then -40 back to exactly zero, without overscroll. After selecting a
different body, a million-pixel wheel delta clamps each position to
its own extent and the tall row still occupies the viewport.

The pinned :2732 also passed. Its native companion verifies each
position emits one Start before either writes its offset, then one
Update and one End. A 300 px signal moves the pair to (250, 50).
The header builder receives false before the wheel sample and true
when the inner body advances. Reversing the inner motion to zero
rebuilds the header with false again, while the outer offset stays
at its collapsed extent.

## Shared direction

In :2567 the outer controller's position listener sees reverse for
the 20 px touch and wheel increments, then forward for both 20 px
decrements. This also holds when the inner viewport owns the touch
drag and only the shared coordinator moves the outer position.
The mounted regression samples direction inside the position callback
and verifies the outer controller reports idle after the final wheel
sample. The native test failed on the first drag before the fix.

The original depth-filtered :92 also passed. A real high-velocity
gesture from item 3 sends reverse once and idle after settling at
the bottom. A subsequent 20 px drag from item 29 sends forward once
and idle when released. Only notifications from the inner viewport
at depth one are recorded; the outer source does not duplicate them.
