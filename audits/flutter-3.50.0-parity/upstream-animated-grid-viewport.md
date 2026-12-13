# AnimatedGrid viewport options

The pinned Flutter 3.50.0 originals at
`packages/flutter/test/widgets/animated_grid_test.dart:604,633,662,686,721`
check clipping, the viewport-relative cache override and its unset
default, main-axis MediaQuery padding, and a zero-area viewport.

[Native viewport tests](../../crates/incular-runtime/tests/flutter350_animated_grid_viewport.rs)
exercise retained paint, tile materialization, inherited media data,
layout, and actual scroll position attachment:

- The hard-edge default adds a viewport clip when tile content overflows;
  `Clip::None` does not add that clip.
- The [Flutter cache probe](reference-probes/test/animated_grid_viewport_test.dart)
  and native runtime both build tiles 0 to 11 in a 300 px viewport
  with 100 px rows and two columns, both with the cache unset and at
  explicit 250 px. An extent of two viewports builds tiles 0 to 17.
  The previous native grid built 18 by default because it added the
  paint extent a second time; it also treated the total cache length
  as extra space before the visible region instead of using the signed
  cache origin.
- The shared grid delegate now resolves tile size, spacing and ambient
  cross-axis direction; the animated sliver retains its own item
  lifecycle and feeds those exact tile constraints into layout.
- With 30 px ambient insets, the first tile starts at (0, 30). The last
  tile ends at (800, 570) at the true end of an 800 by 600 px viewport.
  Descendants still see 30 px left/right media padding and no top/bottom
  media padding. Explicit insets opt out of the ambient padding policy.
- An empty grid attaches its external controller at zero area.
  Animating to zero with a 250 ms ease-in request completes and the
  layout remains zero-sized. Primary-controller opt-in and opt-out
  are verified separately from the mutation controller.

## Ancestor state lookup

The pinned :559 original passed. Native `maybe_of` returns no
controller above the grid, and `of` reports that a descendant Builder
is required. In a nested real grid, the lookup mutates the inner grid
rather than its outer neighbor. This is recorded as a paired mismatch
because native uses a Rust panic with a specific hint, not Flutter's
four-part Dart diagnostics tree.
