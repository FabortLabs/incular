# Continuous rectangle border raster

The authored pinned `continuous_border_raster_test.dart` renders the
seven original 800 × 600 fills from
`painting/continuous_rectangle_border_test.dart` (:141, :157, :178,
:194, :210, :226, :242). It checks the original color at a solid pixel
and captures real straight-RGBA alpha into a small reproducible
archive. The original scene includes the 28 px and 50 px uniform
radii, four individual corners, and a mixed case with an elliptical
2,000 × 100 px corner and large radii on the other corners.

The strict native comparison replays the actual widget boundary
through production Vulkan/wgpu. Full-color or transparent samples
agree away from the outer raster row or column. At the physical
image edge, the two AA implementations differ, so any allowed native
difference must also agree with a 16 × 16 per-pixel area estimate
from the continuous path within 30 alpha levels. The total alpha
disagreement remains below 0.02% of a fully opaque frame in the
ordinary cases and 0.14% in the complex case. Neither budget can
override a strict interior or seam failure.

Previously the mixed case produced fully opaque pixels at
x = 454–463 on the bottom row where Flutter's frame is clear. The
continuous path itself does not contain those pixel centers. The
same raster sample was covered by both a fully opaque extruded
triangle and an input-contour AA quad. With the fix, the GPU reads
alpha 1–18 there, consistent with that small subpixel area only.

For intersecting fills and inactive nested contours, wgpu now forms
the AA strip from the resolved triangulated boundary, not every
submitted contour. The filled interior stays fixed on this
path so an inset cannot erase narrow valid wedges. Ordinary outlines
and expanded strokes retain their existing tessellation and symmetric
AA path. No renderer switch, border default change, or cross-platform
bitwise image identity is claimed.


The actual Vulkan/wgpu replay passed all seven cases. Three
topology tests cover overlapping and nested contours under both fill
rules, three clip geometry tests passed, and the existing 40-case
star/polygon raster and stroke mesh tests also passed. The tightened
Dart capture reproduced the alpha archive byte-for-byte.

The seven original registrations ran on Flutter, but their Gold
comparisons were disabled on this host. They remain partial; the
separate reference capture and the wgpu raster checks do not add
paired registration credit.

## Original local goldens

The seven byte-identical original Dart tests were replayed with local
golden generation in an isolated pinned Flutter package. Their PNGs
match the checked-in alpha archive exactly at all 3,360,000 samples,
and all fully opaque RGB samples match the specified colors. The
Vulkan/wgpu readback passed with the same geometry, stroke/seam and
antialiasing requirements above. The seven registrations are now
paired. No hosted Gold comparison was used.

Run `bash audits/flutter-3.50.0-parity/replay-original-shape-border-goldens-linux.sh`
with an offline Flutter pub cache and Python Pillow to reproduce the
PNG and archive comparison. The default mode verifies the fixtures
without modifying them.
