# FlutterLogoDecoration and unrelated decoration transitions

Eight original `painting/flutter_logo_test.dart` value and diagnostic
cases and `painting/decoration_test.dart:491` passed on both sides.
Nullable interpolation preserves the source style and color, scales
the margin by the raw factor in either direction, and scales opacity
independently. Concrete values interpolate color, margin, phase and
opacity; the discrete style changes at exactly 0.5. Unrelated box
and logo decorations preserve exact endpoint identity and switch at
the midpoint.

This is a painting implementation, not a value alias. Mounted tests
check the actual path transform after margin, foreground/background
paint order, a retained child across mixed decoration samples, group
opacity, and actual text glyphs with the horizontal clip or stacked
gradient mask. Twenty-one focused widget cases and four mounted
paint cases passed.

The authored Flutter probe and mandatory Mesa Vulkan wgpu readback
also agree at DPR 1 and 2: an opaque beam pixel is [84,197,248,255],
a margin moves it away from the previous sample, surrounding pixels
stay transparent, and the half-opacity beam has alpha 128. These are
targeted pixels, not credit for the separate full logo golden or
cross-platform font and antialiasing equality.

## Full default golden: measured raster mismatch

The unchanged original `painting/flutter_logo_test.dart:85` passed
on pinned Flutter. An authored capture of the same default 800×600
surface then compared every straight-RGBA pixel against the required
Mesa Vulkan wgpu output. Before fixing gradient stop sampling, 5,493
of 480,000 pixels differed. With straight RGBA gradient lookups,
5,457 differ, including 2,410 fully opaque pixels (down from 2,446).
Of the opaque differences, 2,393 differ by one byte in the most
changed channel, 16 by two, and one by three. The 371 differences in
whether a pixel is transparent are unchanged. The full golden remains
a paired mismatch; the exact comparison has not been relaxed.

Reproduce by running
`bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe flutter_logo_full_raster_test.dart`.
It writes `flutter-logo-800x600.rgba` inside the reported scratch
directory. Set `INCULAR_LOGO_REFERENCE_RGBA` to that file and run the
ignored `full_default_logo_golden_matches_pinned_flutter_pixels`
test in `incular-desktop` with a working wgpu backend. Binary
captures are not committed.

## Horizontal path fringes on the current Vulkan capture

On the same SwiftShader Vulkan setup, the two complete renders differ
at 5,024 RGBA pixels before the change and 4,528 after it. Pixels that
disagree on zero versus nonzero alpha drop from 724 to 392. The two
long faint rows just outside the horizontal logo beams disappear
(physical x=532 check: alpha 32 → 0 at y=30 and y=569). The
1,921 differences where both samples are opaque are unchanged. These
numbers are for this backend and do not replace the older Mesa result
above. The full golden remains an exact, failing comparison.

A neutral pinned Canvas fixture tells apart a horizontal edge on a
trapezoid from the same edge on a rectangle. The trapezoid's path fill
snaps the edge to quarter-device-pixel rows, rounding an exact tie
toward increasing Y. The rectangle retains finer fractional coverage.
At a top edge fraction of 0.9 the pinned trapezoid gives alpha 0
outside while the rectangle gives 26; the old native trapezoid gave 32.

For opaque solid path fills with a horizontal device-space coverage
ramp, wgpu now carries the unexpanded device Y of the fringe vertices
and snaps that edge before deriving alpha. Inferring the boundary from
interpolated coverage can instead move a 569.109 edge up to the 569.125
tie and leave a visible row; the vertex coordinate avoids that error.
The ordinary rectangle, gradients, hairline paths and diagonal ramp
keep their own existing coverage rules.

The authored `horizontal_polygon_edge_coverage_test.dart` and native
`flutter350_horizontal_polygon_edge` sample at 1× and 2×. This is distinct
from the complete-logo golden and adds no upstream registration credit.

Both pinned variants and 14 required Vulkan raster checks passed, including
336 sampled alpha values across the trapezoid and rectangle fixture.

## Remaining diagonal coverage

The authored `diagonal_polygon_edge_coverage_test.dart` reads both
45-degree edges of a solid triangle at twelve vertical phases. Pinned
Flutter repeats the same coverage over each quarter-row phase and
matches the area cut out of a square pixel at that phase. For example,
at a 0.125 translation, the last outer sample and neighboring inner
sample are 72 and 247 on both sides. Current wgpu gives 104 and 255.
At phase 0.75 Flutter still has an alpha-8 edge sample where wgpu is
transparent. Snapping alpha alone cannot restore that omitted pixel.

The exact Vulkan regression initially failed in 11 of the 12 phases.
It now passes at both 1× and 2×. For a small opaque convex triangle or
quadrilateral, wgpu snaps the device-space Y coordinates and computes
the intersection of a pixel square with the polygon, instead of
interpolating across a one-pixel fringe. Both 45-degree slopes and
reversed winding agree. Fully inside and outside pixels bypass
intersection work. The new pipeline is deferred and both captures reuse
one unit-quad mesh with zero fill tessellations. Concave paths, curves,
strokes, gradients, and high-overdraw boxes keep their existing path.

Three pinned cases and 27 focused native raster, clip, shader and
pipeline cases passed. The native triangle matches all 192 pinned edge
samples and the hard/antialiased clip controls. The full logo still
fails its exact comparison: 4,232 RGBA differences, 33 transparency
coverage differences, and the same 1,921 opaque-color differences on
this Vulkan setup. No additional upstream registration credit is added.

## Gradient position independent of the antialias mesh

The standalone constant-hue gradient uses the logo shade's RGB and
alpha endpoints. The pinned transparent row matches the analytic alpha
at each pixel center. On the previous wgpu path, 20 of the 60 alpha
samples differed by one level: alpha arrived late on the left and early
on the right. A two-texel table alone did not fix that drift. The path
mesh insets its filled interior for antialiasing while still supplying
its original local coordinates, stretching the interpolated gradient.

The path shader now obtains its gradient coordinates from the physical
sample and inverse affine transform; existing hard-stop sampling keeps
its specialized path. An endpoint-only constant-hue ramp now also
retains just eight texel bytes rather than a 1,024-byte intermediate
ramp. The native test checks 360 alpha samples at 1× and 2× with both
identity and quarter-turn transforms. All four pinned variants and
22 focused native raster, gradient, cache, and shader cases passed.

On the full logo, there are now 4,193 differing pixels, including 33
transparency differences and 1,882 with both alphas opaque. The color
disagreement inside the shaded overlap still exists. The standalone
opaque control also shows one-level color differences after compositing;
it does not certify full straight-RGBA equality. No original-registry
count changes.

## Horizontal phase of translated convex edges

The pinned probe translates an integer-spaced triangle through 23
horizontal phases at each of four vertical phases. The recovered mask
uses 1/16 physical pixel steps in X and 1/4-pixel steps in Y, followed
by the same area calculation on either diagonal edge. At x=0.03125,
for example, the two edge pixels already have alpha 112 and 143 rather
than the unshifted 128 and 128.

The native analytic path now preserves that finer horizontal grid on
translated device-lattice polygons. All four pinned variants and the
828 corresponding wgpu alpha samples match. Quantizing independent X
endpoints of general affine polygons was tested but not adopted: it
added 49 mismatches to the full logo and did not improve its
transparency count. Other affine polygons keep their existing X path.

## Opaque backdrops

Captures of the same mounted default logo on white and on dark
`#161C27` give a better picture of the visible remaining differences
than the straight-RGBA image over transparency. On the same pinned
Flutter and SwiftShader Vulkan fixtures:

| Backdrop | Pixels differing | More than one byte in any channel | Maximum byte difference |
| --- | ---: | ---: | ---: |
| White | 3,985 | 1,426 | 13 |
| Dark | 4,125 | 1,442 | 13 |

Both renderers keep the untouched background at (532,30) and
(532,569), the old stray horizontal fringe rows, and use the same
opaque beam color at (532,31). The largest remaining difference in
both matte captures is at (385,345), not an exterior horizontal row.
These captures do not replace the exact full golden.

`reference-probes/test/flutter_logo_matte_raster_test.dart` saves the
pinned frames beside its test project. The native
`mounted_logo_over_light_and_dark_mattes` writes its two RGBA frames
when `INCULAR_LOGO_MATTE_OUTPUT_DIR` points to a writable folder.
The test asserts the actual background and beam pixels; it does not
accept a new tolerance for the entire frame.
