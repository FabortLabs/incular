# Flutter 3.50.0 Canvas: rectangular difference clips

Supplementary behavior probe against framework `ab2912035e`, not an original
upstream registration. The reference records pictures, converts them to images,
and saves complete 16 × 16 straight-RGBA frames. The Incular regression
captures through the retained layer API with the production wgpu shaders.

Cases: integral and hard fractional holes; a fractional hole followed by two
different overdraws; translated/rotated holes with and without AA; restoring
the surrounding clip; two overlapping holes; an out-of-bounds hole; a hole
covering the target; a zero-width hole; a hole crossing the target origin;
and nearly integral edges. Empty and out-of-target holes leave the surrounding
paint unchanged. Draw order and restoration are part of the comparison.

An axis-aligned AA hole quantizes each partial cell's covered area to an alpha
byte before taking its complement. Transformed AA holes use the compact convex
scan when it can represent the projected edges. Both operate inside the
retained parent's scissor and need no separate mask texture. A hard transformed
hole resolves fixed-point scanline crossings, including a boundary pixel where
an unquantized center test places the edge in the wrong column. Unsupported
transforms and clips with destination-reading effects retain a hard stencil
fallback. Large or strongly skewed AA clips, multipass effects, browser runtime,
and Windows native rendering are not established by these captures.

Reference:
[pinned AA clip operation](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkAAClip.cpp#L560-L568)
[hard edge preparation](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkEdge.cpp#L110-L156),
and [rectangle scan conversion](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkScan_AAAPath.cpp#L1027-L1082).

All 12 pinned frames (3,072 pixels) match byte for byte on native wgpu
Vulkan and GL. The Vulkan shader validation and 17 neighboring polygon
clip cases and 11 mounted CustomPaint checks also passed. The tight-edge and transform checks use the
software adapters for those backends; these are not performance benchmarks.

```sh
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
INCULAR_CLIP_DIFFERENCE_OUTPUT=/existing/output/directory \
  bash "$r" probe canvas_clip_difference_test.dart
cargo test --locked --offline -j1 -p incular-wgpu \
  --test flutter350_canvas_clip_difference --test built_in_shaders \
  --test convex_clip_coverage -- --test-threads=1
```
