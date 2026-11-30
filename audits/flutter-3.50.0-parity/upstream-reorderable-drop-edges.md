# Reorder animation interruptions and sliver cache edges

The unchanged originals at `widgets/reorderable_list_test.dart:856,1833,1874`
passed. All 33 focused native `reorderable` cases passed.

- **:856:** Six ten-pixel pointer moves start the neighbor gap animation
  in a three-item list. One ten-pixel reverse move during the animation
  changes the actual neighbor's center by no more than the reference's
  five-pixel tolerance. Five further movements and release restore
  the original order.
- **:1833:** Five reverse-axis box rows use the reference's keyboard-free
  drag and 56-pixel tile height, with the index string key on the listener
  itself. A 50-pixel upward drag from the final item's label moves the
  proxy exactly with the pointer and drops back at the tail with no
  exception, no unintended order change, and no displacement.
- **:1874:** Four 380-pixel horizontal rows use zero cache extent in an
  800-pixel viewport. The third is hit-testable at its top-left before the
  drag; the fourth is not. Holding on the first label and applying the
  reference's 20-pixel motion visibly moves the proxy without exposing
  the fourth row to hit testing.
