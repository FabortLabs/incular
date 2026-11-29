# Render parent data and picture-layer lifetime

The pinned originals at `rendering/box_test.dart:390`,
`rendering/object_test.dart:456`, and
`rendering/object_paint_dispose_test.dart:10` all passed by exact name.

Moving a retained render from a 10-pixel padded parent to an ordinary
constraints proxy previously carried the old local offset into the new
branch until its next layout. The native test observes this before layout
and confirms that element and render identities, and the previously
measured 780×580 geometry, are retained where appropriate. The move now
clears its parent-owned offset in both the render tree and the placement
layer. The new parent then lays the child out at 800×600, at its origin.

A native background picture, a nested repaint boundary, and a foreground
picture are recorded in that order. Removing their outer boundary retires
both independent boundary layers, the custom render objects, and every
picture/layer handle in the branch, including internal empty pictures.
Recreating the view produces the same ordered visual output without
bringing back any stale layer handle. Four focused autofill/GlobalKey
controls also passed; no full workspace tests were run.
