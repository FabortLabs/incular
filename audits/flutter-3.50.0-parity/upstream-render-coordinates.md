# Flutter render coordinate transforms

Pinned originals `rendering/object_test.dart:188,197,217` and
`rendering/box_test.dart:1281` passed by exact name. Incular now exposes
relative paint transforms from the retained render tree. Addresses carry
their owning tree identity; a different window is rejected even if its
arena slot and generation match. The same-node, sibling, ancestor and
descendant identity cases match. The 50×50 inner box reports (25,25)
relative to the 100×100 ancestor instead of including the outer window's
centering offset.

The scaled sibling fixture matches the planar offset (-216,-192) and a
singular destination returns the zero affine projection or a NaN point.
The algorithm stops at the actual common ancestor rather than multiplying
full window transforms.

The unchanged :217 original now also matches via the full
`element_paint_matrix_to` query. The real mounted branches keep
the scaled translation (−216, −192, −96), including depth, and a
rank-one destination returns the entire homogeneous zero matrix.
The full inverse round-trips a depth/perspective transform and
rejects nonfinite or singular input. Same-node and cross-tree guards
also passed. This does not replace the existing affine and XY hit
test paths. All 39 focused inverse, coordinate, singular-placement
and adjacent texture tests passed.
