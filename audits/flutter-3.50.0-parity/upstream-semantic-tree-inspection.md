# Mounted semantics tree inspection

All eight `widgets/semantics_tester_test.dart` originals passed.
The native checks look at the real retained graph rather than use
a second Dart-style test matcher.

- **:15:** The traversal includes both literal children. The final
  `world` child keeps its label, direction, and Activate action
  instead of testing positive with an empty final node.
- **:154:** The control relationship contains `actual`, not a detached
  string or a missing `expected` relationship.
- **:175:** The same spoken label with an English attribute compares
  equal; the Spanish pronunciation attribute does not.
- **:230:** A node with value 5 preserves the lower and upper bounds
  independently as exact strings and as numeric values.
- **:249:** Attributed label, value, and hint retain their independent
  strings even when all three annotation ranges are empty.
- **:53/:86/:121:** Partial. The mounted native label has full view
  bounds and differentiates selected, explicitly not selected, and
  omitted selection state. Incular exposes typed retained fields
  beneath the container rather than Flutter's integer, list, and
  SemanticsFlags matcher overloads or its compressed matcher tree.

Fourteen focused native semantics checks passed.
