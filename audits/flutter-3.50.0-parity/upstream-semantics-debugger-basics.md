# Retained semantics debugger basics

Seven exact `widgets/semantics_debugger_test.dart` registrations pass
on the pinned Flutter checkout. The native controls inspect the live
semantic tree and flattened paint commands:

- **:24, :79:** Mounting over sparse, mixed semantics is safe. A globally
  keyed child moves into a new semantic branch without remounting and
  the visible labels follow the changed structure.
- **:513:** A custom amber label style reaches the shaped debugger
  glyphs; the native test also checks the explicit glyph font size.
- **:566:** A debugger inside a zero-area box stays zero-area and
  does not throw. Incular no longer emits a floating label for an
  empty node, including an empty child of a nonempty debugger.
- **:18:** Flutter schedules a second identical frame after the initial
  semantic collection. Incular can collect and paint in the same
  frame, so the empty-debugger test leaves no idle frame pending.
- **:57:** The outline colors are stable across rebuilds in both
  frameworks but differ. Incular still uses its translucent depth
  palette over the retained child rather than Flutter's opaque seeded
  white-fill visualization. This is a paired appearance difference.
- **:554:** Native collection already keeps the live graph available
  with the platform listener disabled. Exposing activation through
  the public semantics owner is tracked separately (partial).

All eight focused native checks pass.
