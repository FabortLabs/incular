# Flutter 3.50.0 Canvas vertices reference

Eleven 16 × 16 frames capture the pinned Flutter implementation, not native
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

All five solid frames match exactly on Vulkan and GL.

## Per-vertex colors

Without a Paint shader, native Vulkan and GL match the indexed half-alpha
color mesh, a single RGB triangle, and two overlapping triangles of
different colors (frames 1, 9, and 10). The overlap of red followed by blue
is straight RGBA (85, 0, 170, 192), which also checks painter order.
The shader interpolates premultiplied vertex colors, then applies source
opacity. A colored mesh still accepts a separate uniform-color draw.

## Linear shader, texture coordinates, and blend order

All three original authored shader frames now match on Vulkan and GL.
The gradient is the source and the premultiplied vertex color is the other
input; Modulate applies both at the interpolated texture coordinate. The
opacity follows that blend. The rotated texture coordinates change color
without moving the triangle.

Presence of a shader also enables Flutter's ordered RGB dither even when
Destination chooses only the vertex color. Applying the dither after
source opacity fixes the initial 34 one-byte discrepancies in that case.
Two full-range stops are interpolated directly on the GPU, eliminating the
extra quantization of an intermediate texture ramp. Those cases allocate
no dedicated gradient texture. Four additional full frames exercise
clamp, repeated, mirror, and decal in explicit texture space that extends
before and after the gradient. Both backends match exactly even without
vertex colors. Large transformed fallback edges are outside this comparison.

These authored probes add no original registration credit.

```sh
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
INCULAR_CANVAS_VERTICES_OUTPUT=/existing/output/directory \
  bash "$r" probe canvas_vertices_test.dart
INCULAR_CANVAS_VERTICES_OUTPUT=/existing/output/directory \
  bash "$r" probe canvas_vertices_tile_test.dart
```

## Radial and sweep shading

Four further 16 × 16 Flutter reference frames record a clamped radial
gradient, mirrored radial gradient with remapped texture coordinates,
full sweep, and a decaled 270° sweep with remapped coordinates. All
share the same 55-pixel triangle geometry. The decaled sweep admits
47 colored pixels; the other three fill all 55. All four match pixel for pixel on native Vulkan and GL. Mesh and path
shaders share gradient geometry, with the previous short linear mesh
interpolation preserved. Focal/conical radial gradients do not yet have
independent Flutter mesh fixtures.

```sh
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
INCULAR_CANVAS_VERTICES_OUTPUT=/existing/output/directory \
  bash "$r" probe canvas_vertices_radial_sweep_test.dart
```

## Windows Vulkan recheck

Three vertex readback tests passed. Four comparisons still differ in
linear texture coordinates and tiling, premultiplied per-vertex color,
and radial or sweep shading. The same four failed after restoring the
native vertex interpolation declarations. For example, the first
premultiplied-color mismatch has alpha 116 on both sides and blue 37
on Windows Vulkan versus 40 in the fixture. This remains open.

The premultiplied-color case now passes separately. All six differing
pixels matched a CPU reconstruction that rounded each premultiplied
color channel to the nearest byte, including an exact value of about
17.50018 that the Windows target converted to 17. WGPU now rounds the
premultiplied interpolant in the unshaded colored-mesh shader. Windows
Vulkan and DX12 match all three reference frames for indexed colors,
a single triangle, and overlapping triangles. A fresh Flutter 3.50.0
capture matched those fixture bytes. The three gradient comparisons
remain open.

The remaining shaded cases now match too. Rounding premultiplied
output after ordered dither preserves the gradient and blend order
while making byte conversion consistent. All seven vertex tests pass
on Windows Vulkan and DX12. Fresh Flutter 3.50.0 captures of the
topology, linear tiling, radial, and sweep scenes match the committed
fixtures byte for byte.
