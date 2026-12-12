# A selection region preserves its child's layout constraints

* `widgets/selectable_region_test.dart:5512`: a selectable text row
  and its plain sibling have the same x origin and size in a
  cross-axis-stretched column, including with a context-menu builder.
* `widgets/selectable_region_test.dart:5540`: a centered region preserves
  the outer 300×400 minimums through its toolbar host; they override
  both 200-pixel maxima of the inner constrained child.

Both pinned registrations passed in all six platform variants. Real
retained bounds were checked in the native test; the focused target
passed all 34 tests.
