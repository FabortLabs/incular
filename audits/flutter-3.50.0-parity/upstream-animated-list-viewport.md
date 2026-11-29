# AnimatedList viewport options

The pinned Flutter 3.50.0 originals at
`packages/flutter/test/widgets/animated_list_test.dart:624,648,673,697`
passed. The companion runtime tests in `flutter350_animated_list_viewport.rs`
exercise the rendered viewport rather than just inspecting option names:

- The default hard edge clips overflowing rows; explicit `Clip::None`
  does not add a viewport clip.
- In an unbounded-height column, two 100 px rows take 200 px, and the
  next child begins at y=200. The former 48 px list estimate is not
  a fixed constraint on stable rows. Builders may determine their
  real main-axis size and fill the viewport across the other axis.
- An absent cache override inherits native viewport defaults, matching
  an explicit 250 px cache. At 300 px and 100 px per row, that keeps six
  rows; a two-viewport cache keeps nine. The layout consumes the signed
  cache origin and total cache span once, including the paint extent,
  instead of treating that span as extra space on both sides.

This batch does not change the legacy insertion/removal extent policy.
Animation-dependent sizing, ambient padding, and separated lists are
independent audit cases.
