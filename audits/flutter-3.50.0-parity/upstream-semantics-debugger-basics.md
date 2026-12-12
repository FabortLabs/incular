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
- **:554:** Mounting the debugger keeps the live graph and public
  semantics owner available with the platform listener disabled.
  Unmounting releases that owner when nothing else is using it.

All eight focused native checks pass.

## Accessibility action routing

The unchanged upstream interaction, negative interaction, scroll,
long-press, and slider registrations (:165, :201, :239, :296, :318)
pass. Mounted native tests prove that a debugger tap invokes the
semantic callback at the point instead of its background raw tap.
An excluded child receives neither callback. An isolated 650ms press
invokes only the long-press semantic action.

A 200px vertical pan at 200px/s advances or returns one 480px semantic
page in the 600px viewport; the same horizontal movement does not
change a vertical list's offset. A horizontal fling on an adjustable
node decreases its value from 0.5 to 0.4 once. All pointers use the
existing retained gesture recognizers rather than a separate debugger
gesture timer. Thirteen debugger checks and 28 neighboring acquisition,
tap-region, and custom semantics action tests pass.

## Checkbox behavior and label formatting

The unchanged :357, :392, :466, :488 and :534 registrations passed,
including all six target-platform variants of :466. Native mounted
tests tap the enabled checkbox and verify that the same debugger
gesture over the disabled checkbox does not change the enabled one's
reset value. They compare the actual debugger message for all four
checked/enabled combinations, the active editor's textfield annotation,
and the exact RTL label with its U+2067/U+2069 isolates. The same
mounted label and tooltip collapse to one line only on Android; the
other five platforms retain both copies separated by a newline.
A supplementary native control verifies the missing-direction warning
and the annotation order for a mixed checkable node supporting long
press, scroll, and decrease. The formatter is shared with the painter.

## Outline and action target after a paint-only move

An authored native control moves a 20 × 20 semantic Flow child from
(10, 20) to (50, 20) in one frame. Previously the border stayed at the
old location while the accessibility graph routed taps to the new one.
The debugger now drains pending semantics after its child's paint and
before drawing its outline. The returned display list uses the new
bounds, the old center no longer fires, and the new center dispatches
exactly one semantic Tap. No extra frame is needed. This extends the
same-frame native accessibility behavior without claiming an additional
Flutter registration.
