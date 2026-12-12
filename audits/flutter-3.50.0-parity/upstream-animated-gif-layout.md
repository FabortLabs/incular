# Animated GIF image layout

The unchanged `widgets/image_test.dart:2965` exercises a 1 × 1 GIF
through Flutter's codec and a controlled image stream. The exact 114-byte
`kAnimatedGif` fixture is from `packages/flutter/test/image_data.dart` at
the pinned Flutter revision.

Incular drives the same fixture through the public memory image, real
background decoder and mounted raster, rather than substituting the
frames. Before completion the widget has zero size and no image paint.
The red first frame lays it out at 1 × 1; green and blue update the
actual image paint without increasing the layout counter. The frame
builder sees `None`, then indices 0, 1 and 2. Separate decoder controls
check the three frame delays and an actual loop, and a partial-frame
fixture exercises transparency, keep, clear, and restore-previous
disposal without writing outside each encoded rectangle.

Memory providers now dispatch GIFs into the same bounded streaming
playback path as animated WebP. Incular's single-frame provider resize
and shared source cache still apply. This evidence does not cover
animated GIF playback from external file, asset, or network providers.

This comparison also caught a separate retained-tree issue: the image
leaf already classified equal-sized frames as repaint-only, but the
playback builder forced a layout of its own render proxy each time it
advanced. Playback now reconciles the already-built, constraint-independent
child before layout and only invalidates geometry if reconciliation requires
it. A control verifies that an application frame builder which changes the
widget's size still causes a real layout.
