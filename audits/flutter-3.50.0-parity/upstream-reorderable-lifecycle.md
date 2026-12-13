# Reorderable list lifecycle and degenerate geometry

Six pinned Flutter `widgets/reorderable_list_test.dart` originals passed.
They were paired with mounted Incular input and layout checks:

- :221: Two touches press the same 100-pixel row, both move 100 px, and
  both release. This checks the original's no-crash guarantee plus continued
  hit testing after both contacts finish; it does not claim pointer precedence.
- :294: A zero-count sliver never invokes its item builder. Two neighboring
  50-pixel children stay at y=0 and y=50.
- :1674: A second pointer closes the mounted list while its first row is
  being dragged. The row and proxy disappear, and releasing the original
  pointer later does not publish a drop.
- :2130, :2147, :2160: The list, immediate listener and delayed listener
  each mount under exactly zero width and height without an exception or
  nonzero bounds.

All sixteen focused native reorder tests passed.
