# AnimatedList insertion and removal

Flutter 3.50.0 `packages/flutter/test/widgets/animated_list_test.dart:50,110`
passed on the pinned Linux runner. The native fixtures use the real
mounted list, its retained controller, and explicit outgoing builders.

- The initial two rows have full height. Single and batch insertion
  produce the expected logical indices. A removed row stops using the
  live builder and is painted by its own outgoing builder until the
  requested duration ends. Bulk removal replaces the live builders
  and the outgoing slots disappear after their independent motions.
- A bulk removal does not replace the earlier long removal's builder or
  duration. An entering row reverses its existing animation, as Flutter
  does, rather than starting with a new duration. At the middle check
  the runtime has two bulk-removal rows and one independently outgoing
  row. It then retains only the long row before eventually becoming empty.
- The explicit-animation builder controls real row height. A fixed-size
  row is not shrunk by an implicit second animation; a quadratic size
  builder at half time produces 25 px, not 50 px. Incular's simpler
  animation-blind constructor keeps automatic extent scaling, which
  explicit-animation callers can also opt into.
