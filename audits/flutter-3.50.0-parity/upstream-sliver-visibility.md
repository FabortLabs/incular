# SliverVisibility retained focus and replacement

Pinned original `widgets/sliver_visibility_test.dart:35` passes. The
first native comparison used fixed-size probes for hidden replacement,
restored visibility, retained child and ticker mode. The full matrix
below adds the original text metrics and state lifecycle.

The three authored reference and Incular runtime comparisons pass:

- Without maintained size, a hidden retained sliver takes no scroll
  space and mutes its subtree. With maintained size and animation it
  keeps a 120px extent and permits ticking. In either mode the retained
  child can keep focus, explicitly unfocus and request focus again.
- SliverVisibility does not introduce a box Visibility.of ancestor.
  Without an enclosing box Visibility, the child reads true regardless
  of the sliver's own paint state.
- An initially hidden, nonretaining lazy list builds no children.
  Showing it invokes the lazy builder; hiding it again does not build
  anything. Before the fix Incular materialized nine hidden items in
  each direction of the hide transition even though none entered the
  retained tree.

## Full matrix and retention topology

The unchanged original passes on pinned Flutter 3.50.0. The native
mounted test replays all 20 transitions with the same embedded
FlutterTest face at 14 px. It checks actual glyph and replacement
draws, 0/14/400 px scroll extents, 800 px cross-axis width, the
published label, live ticker mode, and real taps. Maintaining
interactivity and maintaining semantics are independent even when
the hidden sliver keeps its size.

The original creates new state on steps 0, 3, 4, 10, 11, 17 and 19
(zero-based). Before the fix Incular kept the old state on the two
structural transitions from maintained size to offstage and from
offstage to offstage with a ticker gate. The sliver lowering now
uses those three retained wrapper identities without adding a new
widget or layer. It still retains the child when toggling only
visibility, semantics, or interactivity within the same topology.
The test checks both the actual element and whether the old local
state setter remains live. No Flutter finder implementation or
pixel-identical raster claim is needed to compare this behavior.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/sliver_visibility_test.dart SliverVisibility
INCULAR_FLUTTER_TEST_FONT_PATH=/path/to/FlutterTest.ttf \
  cargo test --locked --offline -j1 -p incular-runtime --test flutter350_sliver_visibility_matrix -- --test-threads=1
```
