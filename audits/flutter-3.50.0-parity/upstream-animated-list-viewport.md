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

## MediaQuery and zero-area changes

The original :716 and :1282 passed on the pinned Flutter runner.
The native MediaQuery test observes both layout and the row's inherited
data. A 30 px top inset positions the first row at y=30; scrolling to the
true end leaves the last row ending at y=570 in a 600 px viewport. The
row fills horizontally, keeps the horizontal layout inset in its context,
and still sees independent persistent view padding. Explicit zero padding
overrides the ambient layout inset and does not alter the row's media data.

The empty native viewport attaches its explicit scroll position even at
zero width and height. A 250 ms request targeting the current offset
completes without a crash, offset drift, or even one item-builder call.

## Ancestor state lookup

The original at :579 passed. In Incular `AnimatedList::maybe_of` returns
no controller above the list; `AnimatedList::of` reports the missing
ancestor and directs the caller to a descendant builder. The native
fixture also mounts nested lists and mutates the controller returned
by the inner row's context. Only the inner mutation count changes.
The Rust error is a panic with an actionable message, not Flutter's
Dart diagnostics tree.
