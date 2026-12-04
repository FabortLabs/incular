# Flutter 3.50.0 Canvas vertices reference

Nine 16 × 16 frames capture the pinned Flutter implementation, not native
parity. The three solid mesh topologies (indexed triangles, triangle strip,
and triangle fan) cover the same 121 covered pixels. Each visible sample
is straight RGBA (128, 64, 32, 128); the shared diagonal does not double-paint.

The indexed color mesh covers the same 121 pixels but has 121 distinct
visible RGBA values. The Paint RGB does not tint vertex colors in the
no-shader case; its alpha still matters. Three single-triangle frames
separate the Paint gradient (Source) from vertex color (Destination),
then multiply them using deliberately rotated texture coordinates.
All three cover 55 pixels and exclude the diagonal sample (3, 3).

## Solid native meshes

`Vertices` validates positions and indices and normalizes strips and fans
while retaining triangle order. The solid method uses a WGPU triangle-scan
pipeline. The first hardware-raster version included a diagonal edge that
the reference excludes: an isolated triangle differed at the shared-edge
tie even though a square made of two triangles was exact. The shader now
uses fixed-point row crossings within a bounded quad. Identical overlapping
triangles blend twice (alpha 192); shared edges do not. Explicitly empty
indices have the same meaning as unindexed geometry. Reusing a retained
mesh does not reupload its GPU buffers. Unusually large or thin projections
use direct hardware triangle coverage; their edge ties are not verified.

All five solid frames match exactly on Vulkan and GL. Frames 1 and 4–6
with vertex colors or a shader remain open. This probe adds no original
registration credit.

```sh
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
INCULAR_CANVAS_VERTICES_OUTPUT=/existing/output/directory \
  bash "$r" probe canvas_vertices_test.dart
```
