# Stack parent data across mounted updates

All six original registrations in
`packages/flutter/test/widgets/parent_data_test.dart` passed on
pinned Flutter 3.50.0. This batch implements native pairs for
two of them in `crates/incular-widgets/tests/flutter350_stack_parent_data.rs`.

- **:51, control:** the same Stack goes through the original red, green and
  blue decorations, unpositioned and individually positioned. Right/bottom
  updates remove old edges; opposing edges really constrain layout. A
  no-op Container and an ordinary Builder transparently pass the data to
  the correct decoration. Two independently triggered stateful flips
  repaint the real box while keeping its positioning. The final empty Stack
  has no surviving child. Native assertions read resolved layout offsets
  as well as all six actual parent-data fields.
- **:373, global key:** the same colored decoration moves from a direct
  Positioned child into an outer DecoratedBox and back. The positioned
  data belongs to the outer decoration when wrapped, never to the
  nested one. The keyed decoration keeps both its element and render IDs
  and its final on-screen position.

The dedicated Stack diagnostic in `stack_test.dart:726` also passed on
Flutter. Unlike Flutter, Incular deliberately permits a bare Stack and
uses left-to-right for default alignment when no direction is given.
The old native test expected the opposite of this documented behavior.
Its replacement checks the empty case, the actual default x/y of a child,
and an explicit physical-center control. That registration is a confirmed
behavior difference, not missing evidence.

All 17 focused Incular Stack layout, parent data, and retirement tests
passed. The standard and custom parent-data rejection/lowering cases
in the Flutter file are separate.
