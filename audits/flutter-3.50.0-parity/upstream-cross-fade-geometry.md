# AnimatedCrossFade geometry and retained child state

Nine selected originals in the pinned Flutter 3.50.0
`packages/flutter/test/widgets/animated_cross_fade_test.dart` passed.
The [native runtime tests](../../crates/incular-runtime/tests/flutter350_cross_fade_geometry.rs)
compare real mounted geometry, opacity, semantics, and ticker policy.

- Two fade branches are mounted at rest, including when initially
  showing the second child. Changing from a 100 px square to 200 px
  yields a 150 px square and two 0.5 fade values at 100 ms.
- At that midpoint, both children start at (275, 175) for physical
  bottom-right and LTR bottom-end, versus (325, 175) for RTL bottom-end.
  Directional alignment now resolves through the ambient direction.
- Keyed slots retain the same wrapper types when the visible order
  flips. The outgoing child's element survives the forward and
  reverse transitions. Its semantics go away immediately; its ticker
  remains enabled through the endpoint and is muted when settled.
- The custom layout can return only the current top branch, which
  actually removes the lower branch. A tight zero-size allocation
  stays zero without crashing.

The five new runtime tests and seven adjacent focus, tap, and
completion regressions passed.
