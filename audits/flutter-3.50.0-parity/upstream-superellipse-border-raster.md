# Rounded superellipse fills, strokes, and clipping

The authored pinned `superellipse_border_raster_test.dart` captures
the seven original `painting/rounded_superellipse_border_test.dart`
scenes. Six are 120 × 300 with a 4-pixel red stroke and a grey fill.
The cases cover zero, circular, elliptical, uniformly clamped,
asymmetrically clamped and partially sharp corners. The seventh
captures an 800 × 600 ClipRect over a 100,000 × 500 decorated box
with a 1-pixel stroke, padding, and asymmetric right corners.

The focused Vulkan/wgpu replay mounts the actual decorated and
overflow widgets and reads the pixels back from the retained
RepaintBoundary. It verifies solid red, solid grey and transparent
neighborhoods throughout the image. For red along the outer physical
clip only, the backend's alpha must additionally agree with 16 × 16
geometric sampling of the outer path within 30 coverage levels
with the same red color. The normal color comparison applies to
interior stroke placement, the clipped long scene and unexpected
drawing in transparent areas. Aggregate alpha disagreement stays
below 0.2% of a fully covered frame for each scene.

All seven real pixel replays passed, including the extreme
aspect-ratio case, without changing the implementation. All seven
original Flutter cases were selected as well, but Gold comparison is
disabled on this host. They remain partial and add no paired count.
