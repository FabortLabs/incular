# Scrollable semantics traversal

The six unchanged tests in
`packages/flutter/test/widgets/scrollable_semantics_traversal_order_test.dart`
passed in the pinned Flutter VM. Their mounted Incular counterparts
record the semantic forest after a real layout, compositor update and
semantic traversal. They compare the app's direction boundary,
one- or two-pane scroll structure, ordered branches and labels,
text direction, hidden state, and the three Flutter scroll actions.
Scroll count and first visible index are checked when the exact
pinned fixture supplies them. Incular's separate host accessibility
aliases for forwards/backwards scrolling are retained and asserted
separately, not counted as additional Flutter actions.

## Exact fixtures

- The variable list has 30 rows of 200 logical pixels in a 800×600
  viewport at offset 3,000. It retains rows 13 through 19 in order
  and exposes only 15 through 17. Each pair of independent labels
  is held by one indexed branch, with first visible index 15 and a
  total count of 30.
- The fixed-extent list opts out of semantic indexing, and the
  individual box slivers do not supply it. Both retain the same
  rows and visibility but place their labels directly under the pane.
- The two-column grid has 400 pixels of cross-axis spacing, 200-pixel
  square tiles and offset 1,600. Tiles 12 through 25 are kept in
  row-major order; 16 through 21 are not hidden.
- The single-child viewport retains all 60 labels rather than
  applying a sliver cache; only the labels of rows 15 through 17
  are not hidden.
- The keyed center case starts at offset zero, retains negative
  rows −2 and −1 and following rows 0 through 4 in document order,
  and exposes only 0 through 2.

## One index for a row with independent semantic children

Before the fix, the variable list exposed 14 labelled nodes in
place of seven indexed row branches. Both independent labels
inherited the same index. `IndexedSemantics` now owns that index
when multiple explicit semantic boundaries need a parent; a single
boundary still receives the index directly. The retained traversal
looks through layout-only wrappers and stops at each explicit
boundary. Geometry-only updates of an existing owner reuse the
retained node. The additional mutation test switches one row
between one and two boundaries, and verifies that the index is
never duplicated or left on an obsolete node.

All six mounted comparisons and the additional mutation test passed,
along with 56 focused sliver visibility, delegate, semantics and
scroll-scaling controls. This work does not assert native screen-reader speech
on each OS or cover every kind of semantic merge conflict.
