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

## Rotated overlap and general convex scanlines

The isolated rotated square in
`reference-probes/test/rotated_logo_overlap_coverage_test.dart` has identical
alpha masks when the pinned Flutter Canvas draws it as a rectangle or as
a straight polygon. At (385,345), Flutter covers 108/255 of the pixel,
while the ordinary Incular affine rectangle covers 124/255. The logo now
uses a cached polygon for this one overlap, without changing the general
Canvas rectangle path.

The wgpu opaque convex triangle/quad fast path now snaps the X crossings
at the top and bottom of each horizontal strip, after intersecting the
edges, rather than snapping each input vertex independently. Quarter-pixel
Y phases remain in physical pixels. Full and empty pixels still use fast
edge tests, and the earlier convexity, size, and overdraw guards are
unchanged. The pinned reference's
[edge setup](https://raw.githubusercontent.com/google/skia/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkAnalyticEdge.cpp)
and
[scanline setup](https://raw.githubusercontent.com/google/skia/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkScan_AAAPath.cpp)
explain the separate phases; Incular applies this with its own wgpu
coverage calculation.

The isolated Rust test can compare the actual GPU mask against the
exported pinned path mask with `INCULAR_ROTATED_OVERLAP_REFERENCE_RGBA`.
Differing alpha pixels fell from 578 in the prior rectangle to 86; the
maximum difference fell from 16 to 4. Three samples on the right edge
match 143 exactly. The opposite edge at (385,345) is still 112 vs 108,
not an exact match.

The full transparent logo is now 3,854 differing pixels, down from 4,193.
Transparent/nontransparent disagreements fell from 33 to 4; differences
where both pixels are opaque fell from 1,882 to 1,800. On white there are
3,581 differences (1,024 by more than one byte, maximum 12). On dark
there are 3,594 differences (980 by more than one byte, maximum 15).
That dark peak is worse than the previous 13 despite fewer differences
overall, and is now near (418,312), not the isolated overlap sample.
The original exact full-logo golden still fails.

## Continuous affine rectangles and hard clip admission

The continuous affine rectangle control failed independently of the
logo path change. For example, rotation at (24,9) gave alpha 87 rather
than the mathematically integrated 82. The rectangle now evaluates the
actual device-pixel center with the submitted inverse transform instead
of reconstructing it from rasterizer interpolants and derivatives.
Rotations, shear with reflection, and downscaled edges are compared
against the independent pixel-intersection calculation.

That change also exposed a separate error in the hard stencil: the
pixel at (37,22) lies inside the rotated clip and used to disappear.
An affine rectangular stencil submits conservative geometry and tests
the actual pixel center against its inverse-mapped bounds. Admitted
fill pixels retain their fractional alpha; clipping does not apply an
extra coverage ramp. The stencil is compared against the exact center
test at 1× and 2× DPR. The logo's direct rectangle control now checks
the unquantized 119/157 edge values; the widget still uses the separate
pinned-compatible polygon and the observed 112/143 edge values above.

## Ordered gradient rounding inside the overlap

The pinned [opaque-gradient probe](reference-probes/test/gradient_opaque_row_phase_test.dart)
samples one horizontal linear ramp over the bottom beam's opaque color.
Although every column samples the same gradient coordinate on every row,
56 columns alternate RGB values by physical pixel position. The solid
control is uniform. An 8 × 8 phase with a sub-byte adjustment to
premultiplied RGB before blending matches all 1,024 pinned gradient
pixels and, independently, all 694 sampled pixels well inside the
full logo's opaque shade triangle. Alpha is unchanged.

The native Vulkan test originally differed at 482 of the gradient
samples. Smooth constant-hue linear path ramps now use the ordered
RGB operation already used for shader masks. The test matches all
2,048 pixels, including the unchanged solid comparison. The existing
alpha and gradient cache tests still pass. Solid fills, other path
gradients, and the rectangle mask behavior were not changed.

The exact full-logo comparison still fails, but differing RGBA pixels
fell from 3,854 to 2,153 of 480,000. Fully opaque differences dropped
from 1,800 to 99; four transparency-coverage differences remain.
Against the same pinned white and dark captures, differing pixels fell
from 3,581 to 1,880 and from 3,594 to 1,885, respectively. Maximum
channel deltas remained 12 on white and 15 on dark. The full golden
keeps its exact assertion. The focused Vulkan shader, mask and gradient
cache checks passed; no Windows GPU run is claimed. The authored
probe adds no upstream registration credit.

## Isolating the three opaque beams

The authored [beam fixture](reference-probes/test/logo_beam_coverage_test.dart)
renders each opaque logo beam separately at the full 800 × 600 golden
size, at its original placement and one fractional translation. The
old Vulkan masks differed at 2,301 alpha samples across these six
captures, including repeatable 17/18 and 207/205 disagreements on
long diagonals. Separating the beams removes the shade and all overlaps
from that comparison.

The pinned [edge setup](https://raw.githubusercontent.com/google/skia/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkAnalyticEdge.cpp)
and [short-edge scan conversion](https://raw.githubusercontent.com/google/skia/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkScan_AAAPath.cpp)
helped isolate the difference. The wgpu convex pipeline now packs the
fixed-precision slopes into the existing draw instance. It rounds the
two small edge contributions independently when a full scanline crosses
two adjacent pixels. Other strips still use area integration; curves,
strokes, concave paths and polygons exceeding the overdraw guard are
not sent through this path. The reused quad stays conservative for
the measured edge displacement.

Vulkan now differs at 16 of the six masks' 2,880,000 alpha samples,
all in rows touching a vertex. Six embedded pinned samples and every
other row match exactly. The strict capture option remains available to
track those remaining 16 samples. The full-logo exact comparison
still fails, but improved from 2,153 to 421 differing RGBA pixels,
with one transparency-coverage disagreement instead of four and the
same 99 opaque-color differences. The white matte improved from
1,880 to 272 differences and the dark matte from 1,885 to 238; the
largest byte delta dropped from 12 to 10 and from 15 to 6, respectively.
No original registration-site credit was added.

The focused Vulkan diagonal, horizontal, clip, rotated overlap,
gradient, conservative-cover and placeholder stroke controls passed.
The overdraw fallback test now uses a thin triangle: its old thin
quadrilateral already selected the bounded oriented quad on the
parent commit, so it no longer exercised the fallback.

## Translucent shade triangle

A separate [pinned shade probe](reference-probes/test/logo_shade_triangle_test.dart)
draws the actual constant-hue triangle over clear pixels and over the
opaque bottom-beam color. The ordinary Vulkan path mismatched 304 alpha
bytes and 483 straight-RGBA pixels over clear, and 233 pixels over the
opaque color. The latter excludes straight-RGBA unpremultiplication
as a source of the deviation.

A convex triangle with a clamped, two-stop, constant-hue linear
gradient now combines the fixed-slope coverage and ordered gradient
rounding in one draw. The gradient's scalar projection occupies lanes
already unused by a triangle, and needs neither an uploaded ramp nor
fill tessellation. Other tile modes, multiple hues, and unsupported
geometries retain their existing path. Eight exact pinned sample pixels,
the two fallback gradients and the existing solid and mask controls
were checked in Vulkan.

The isolated net differences are now 41 alpha bytes and 246
straight-RGBA pixels over clear, and 13 pixels over opaque blue.
The full exact golden remains a mismatch, now at 192 RGBA pixels
instead of 421 of 480,000, including 11 opaque-color differences
and one transparency-coverage disagreement. The white matte fell from
272 to 23 differences (maximum byte delta 8); the dark matte fell from
238 to 21 (maximum byte delta 4). The comparison threshold for the
full golden is still zero, and these authored samples add no upstream
registration-site credit.

## Straight-alpha capture rounding

Of the previous 192 RGBA differences, 170 had the same alpha and
reconstructed premultiplied color. The visible pixels could agree
while the conversion back to straight RGBA differed by one byte.
An authored [readback sweep](reference-probes/test/straight_rgba_rounding_test.dart)
paints 65,024 pixels and compares Flutter's premultiplied and
straight byte formats from the same images. Across 32,639 distinct
premultiplied channel/alpha pairs, simple half-up, half-down, and
half-even rules on the exact byte ratio all differ from the reference.

[Flutter's encoder](https://github.com/flutter/flutter/blob/ab2912035e160d9cad6306df307576da6128ebdb/engine/src/flutter/lib/ui/painting/image_encoding.cc)
requests unassociated RGBA8, and the pinned
[conversion pipeline](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/opts/SkRasterPipeline_opts.h)
performs the intermediate single-precision operations. The encoded
UNORM readback now matches the observed sequence: scale bytes by a
single-precision constant, multiply RGB by one shared alpha
reciprocal, then round the resulting single-precision byte value to
even on a tie. All 65,024 Vulkan-side conversion results match the
pinned sweep. For example, premultiplied (20, 46, 58, 60) is
(85, 195, 246, 60) in straight RGBA. Opaque inputs, already-straight
bytes, and the linear-light sRGB conversion retain their existing
paths.

This changes readback, not rendering or screen blending. The exact
logo comparison falls from 192 to 22 of 480,000 RGBA differences;
11 opaque differences and one transparency-coverage disagreement
remain. The rendered opaque mattes are byte-identical to the prior
native captures, still 23 white and 21 dark differences versus
Flutter. Twelve surface tests and seventeen focused blend, capture,
filter and gradient tests passed. No original registration credit
was added, and the full logo assertion still requires zero errors.

## Fractional vertex rows

The prior beam comparison left 16 alpha differences at vertices.
The pinned [fractional-tip probe](reference-probes/test/convex_vertex_row_coverage_test.dart)
holds the tip and first rows constant while changing the path's
extent. In one pair, a small mask retains an alpha-4 fringe at the tip;
the wider path suppresses it. Another pair is below the width cutoff
on both sides but crosses the aligned mask-byte budget, changing
an alpha-2 fringe to zero. The neighboring full row still retains
faint coverage.

The [pinned rasterizer's bounds](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkScan_AntiPath.cpp)
select the small-mask or wide-row path. Its
[scanline resolve](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkScan_AAAPath.cpp)
accounts for the different rounding near vertices. Incular retains
the short-edge inverse correction and the partial row policy in the
same wgpu draw instance. Short fractional strips are rounded before
they are added; near-transparent and near-opaque bytes are snapped only
when resolving partial rows of a path outside the small-mask limits.
Regular rows, short masks, and strokes keep their coverage behavior.

Vulkan matches all 216 tip-case samples, and the strict six-beam
comparison now matches all 2,880,000 alpha samples, including every
vertex row. Thirteen targeted geometry, time-independent clip, shader
and stroke checks passed. The full logo still differs at 13 of 480,000
pixels, down from 22, with no disagreements on transparent versus visible
pixels. White and dark opaque mattes each differ at 13 pixels, with a
maximum channel delta of four. These authored comparisons do not add
original-registration credit or relax the full-logo golden.

## Shade edges crossing several columns

The shade probe now also draws the triangle as a solid mask. With the
vertex-row change above, 108 mask alpha values still differed; the
long, shallow edge can cross three or more columns in one physical row.
The pinned [wide-strip calculation](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkScan_AAAPath.cpp)
rounds the first and last triangles separately from the intervening
coverage ramp. Vulkan now uses the fixed-precision inverse for those
wider cases. Two-column edges and the bounded quad retain their prior
paths.

Only three pixels in the shade's last vertex row differ in each
isolated capture (solid mask, shade over clear, shade over opaque).
Every other row and the eight existing color controls match, alongside
four added exact mask samples. The full logo differs in two pixels
instead of 13; the white and dark matte comparisons each do as well.
No transparent-versus-visible pixels differ. The complete 480,000-pixel
golden still has its strict zero-difference assertion; no original
registration-site credit was added.

## Complete default golden now matches

The last two differing composite pixels were on the final row of the
translucent shade triangle. Its two fixed-precision edges reached that
row's end in reverse order. The pinned
[trapezoid resolve](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkScan_AAAPath.cpp)
joins rounded crossings before computing coverage. The wgpu triangle
path now closes the crossing at the shared horizontal interval, only
on its trailing row. The axis-aligned cover already contains the result;
ordinary rows and oriented quadrilateral covers are unchanged.

The unchanged `painting/flutter_logo_test.dart:85` registration passed
again on the pinned Flutter checkout. A fresh mounted 800 × 600 raw
capture was byte-identical to the previously saved pinned capture.
Incular's Vulkan renderer now matches all 480,000 pixels in that
capture exactly, including RGB, transparency and alpha. The full white
and dark matte captures also match exactly. The six isolated beam
masks and all three isolated shade captures still match exactly.

This changes the existing registration from paired mismatch to paired
match, without adding an original registration. It does not establish
exactness for other scales, GPU drivers, or the text wordmark, which
are outside this golden.
