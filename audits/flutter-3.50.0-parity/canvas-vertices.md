# Flutter 3.50.0 Canvas vertices reference

Seven 16 × 16 frames capture the pinned Flutter implementation, not native
parity. The three solid mesh topologies (indexed triangles, triangle strip,
and triangle fan) cover the same 121 opaque-area pixels. Each visible sample
is straight RGBA (128, 64, 32, 128); the shared diagonal does not double-paint.

The indexed color mesh covers the same 121 pixels but has 121 distinct
visible RGBA values. The Paint RGB does not tint vertex colors in the
no-shader case; its alpha still matters. Three single-triangle frames
separate the Paint gradient (Source) from vertex color (Destination),
then multiply them using deliberately rotated texture coordinates.
All three cover 55 pixels and exclude the diagonal sample (3, 3).

Native Canvas does not yet expose these mesh draws. This probe adds no
original registration credit.

```sh
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
INCULAR_CANVAS_VERTICES_OUTPUT=/existing/output/directory \
  bash "$r" probe canvas_vertices_test.dart
```
