# Raw scrollbar notification depth and pointer hit regions

Three original registrations in Flutter 3.50.0
`packages/flutter/test/widgets/scrollbar_test.dart` passed on the pinned
Linux runner. The paired Incular runtime tests in
`crates/incular-runtime/tests/flutter350_raw_scrollbar_input.rs`
exercise real pointer dispatch, retained paint, and controller offsets:

- Line 1098: two independent vertical scroll positions start without
  scrollbar ink. A 25 px inner drag (split at Flutter's 20 px test drag
  slop) leaves the outer position at zero. At full fade-in only the
  inner thumb's distinct color is painted.
- Line 1159: touch at x=790 can move the thumb from y=0 to y=10 even
  though its painted bounds start at x=794. Reversing restores both
  the thumb rectangle and the offset. A primary-button mouse drag
  at the same coordinates cannot move it.
- Line 1238: taps on the displayed track do not invoke the underlying
  content handler. Resetting the position also verifies interception
  by the actual thumb; a center tap still reaches content.

Flutter includes fully transparent track draws in its paint recorder.
Incular's display list omits transparent draws; the native tests check
visible ink and resulting input behavior rather than counting those
no-op commands.
