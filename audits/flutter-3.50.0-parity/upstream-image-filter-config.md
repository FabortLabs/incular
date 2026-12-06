# Layout-aware image filter configuration

All nine pinned ImageFilterConfig originals pass. Native checks verify
the context bounds, original direct filter and structured hashes,
exact short and display descriptions, ordered composition, and local
bounds in the resolved blur. The original filter is not rewritten for
different bounds; composed stages resolve in inner-to-outer order.

These are value and resolution contracts, not GPU sampling parity.

The wgpu backdrop renderer now executes unbounded sampled blur. Two
production-shader readbacks verify distinct RGBA samples for all four
tile modes (decal, clamp, repeat, mirror) at a texture edge, including
the downsample input. The run required a real wgpu adapter and used
Mesa's software OpenGL adapter.

Bounded backdrop blur additionally masks source texel centres in
widget-local coordinates before interpolation, preserving rotated
bounds without clipping the output. The final pass divides premultiplied
colour by accumulated alpha (zero alpha stays transparent), following
the pinned engine's Gaussian shader. A production-shader readback
checks exclusion of opaque neighbouring colour, a translucent source,
an empty pixel, and blur reaching beyond the source bounds. This does
not establish exact Flutter kernel, transformed-sigma, large-sigma
resampling, or platform pixel equality. Sampled blur on an isolated child was not part of these backdrop
readbacks; neither readback adds upstream credit.

## A color filter must preserve its blurred child's visual extent

The authored Flutter probe blurs a red 32-pixel square at (32,32) with
sigma 4 and wraps the result in a red/blue channel swap. Flutter's
pixel at (66,48), outside the unblurred rect, is opaque blue over the
black backdrop at [0, 0, 72, 255]. Incular previously returned black:
the outer color filter's source texture stopped at the rect.

The color filter now allocates from the composited visual bounds of
its child. The real Vulkan/wgpu capture sees [0, 0, 68, 255] there,
keeps the opaque blue center, and remains black at (82,48). The
production test accepts a six-level blue-channel tolerance and checks
the other channels exactly. Nine retained layer mutation tests also
passed. This authored probe adds no original registration credit.

## Morphology groundwork: sample the actual texture

The unchanged widget originals 'Image filter - dilate' and 'Image
filter - erode' produced local 800×600 Flutter reference PNGs. Both
previously stopped before the native frame because the subtree filter
rejected those two operators. The two existing blur variants rendered
but still disagreed with the local reference; see the complete
premultiplied comparison below.

The authored `image_filter_morphology_texels_test.dart` probe isolates
the footprint from widget geometry. The pinned Linux engine expands
or shrinks a solid rectangle independently in X and Y. Radii
(1.49, 0.51) select (1, 1) physical taps per side at scale 1, while
(1.5, 0.5) selects (2, 1). Every retained pixel has the original RGBA.
The pinned engine's `DlDilateImageFilter::Make` and
`DlErodeImageFilter::Make` reject the whole filter when either logical
radius is nonfinite or at most
[1/4096](https://skia.googlesource.com/skia/+/db40be0b572395989547bb9ee3b61b1b267419b7/include/core/SkScalar.h),
before any rounding. That is distinct from a valid 0.24-unit radius
that rounds to zero device taps on only one axis. Both are pixel-tested.

The production wgpu resampling shader now includes one directional
extremum pass. A Vulkan readback checks max and min independently in
both axes against a scalar pixel oracle, with shifted texture origins,
transparent exterior, and differing premultiplied channel extrema.
This commit validates the pass, not a mounted filter: stage wiring and
the full original frame comparisons are still pending. No original
case credit is added.


## Original subtree filter captures

`replay-original-subtree-filter-linux.sh` replays the four unchanged
registrations at lines 20, 32, 49, and 61 of
`packages/flutter/test/widgets/image_filter_test.dart` in the pinned
checkout, then runs the mounted Incular counterparts on Vulkan.
It records native RGBA and compares every pixel against the locally
generated Flutter PNG. This is not a comparison against remote
Skia Gold images.

| Original | Identical pixels of 480,000 | Visible pixels off by >1 channel level | Max alpha delta |
| --- | ---: | ---: | ---: |
| Blur | 348,606 | 57,579 | 4 |
| Blur with offset | 433,027 | 36,538 | 16 |
| Dilate | 475,652 | 4,348 | 109 |
| Erode | 475,230 | 4,719 | 98 |

Dilation and erosion now execute over the retained subtree. The
mounted rectangle regression checks every output pixel, then updates
the same mounted widget through both operations, fractional radii,
zero and single-axis radii, a kernel larger than the source, and
disabled pass-through. The parent clip applies to the result, not to
the captured source; source pixels just outside the clip can still
contribute. These rectangular controls do not establish rotated or
skewed morphology parity. Backdrop morphology was not part of those
subtree checks.

All four originals are partial. Their extents match, but differences
remain, especially along the antialiased Placeholder diagonals.
The captures establish where to investigate next, not whether a
particular discrepancy first arose in the stroke or in sampling.

### After fixing antialiasing on intersecting strokes

The mounted Placeholder diagonal probe isolated an opaque-fringe error
in the source path, before the filters run. Fixing the resolved wgpu
stroke boundary changed these complete original comparisons:

| Original | Identical pixels of 480,000 | Visible pixels off by >1 channel level | Max alpha delta |
| --- | ---: | ---: | ---: |
| Blur | 378,171 | 21,100 | 2 |
| Blur with offset | 430,133 | 39,939 | 10 |
| Dilate | 475,652 | 4,348 | 24 |
| Erode | 475,229 | 4,770 | 18 |

The severe edge discrepancies dropped, but the count over one level
increased for the offset blur and slightly for erosion. None of these
four originals earns full match credit yet.

### Transform the footprint, not its bounding rectangle

The pinned transformed morphology probe first rotates a 10×6
rectangle by 45° and dilates by 5 along its long axis. It verifies
opaque extensions at (25,25), (26,26), and (13,13), and transparent
pixels at (25,15), (20,26), and (26,20). An axis-aligned screen-space
bounding kernel bleeds into those last locations. A second control
scales the source by 2 and checks every output pixel for dilation and
erosion: local radii (1.26, 0.24) resolve to (3, 0) after scaling,
rather than rounding before the transform.

Incular records the child's pixels in the filter's oriented raster
grid when the transform mixes axes. It applies the extrema in that
grid, then reprojects the result through the original placement.
An axis-aligned transform still needs no reprojection. The mounted
Vulkan fixtures check the opaque extensions, excluded corners, and
the two exact axis-scaled rectangles. The 45° control does not claim
pixel equality on every antialiased edge or arbitrary skew. These are
authored probes, not extra original case credit.

### Morphology on an existing backdrop

The authored `backdrop_morphology_pixels_test.dart` scene paints an
opaque black background and red 8×6 rectangle, then applies dilation
or erosion in a 7×10 clipped panel. The pinned engine reads pixels
outside the panel when forming the filter footprint, but only writes
the filtered color inside it. Both operations now match all 224
pixels of the corresponding Vulkan widget frame. The native fixture
previously failed before painting because BackdropFilter rejected
dilation. The backdrop chain now uses the same channel-extrema passes
as an isolated subtree; mapped backdrops are sampled in a filter grid.
In the 45° backdrop control the original Incular pass lost the
filter's stage transform, incorrectly painting one excluded pixel
fully red and leaving a point on the extended axis black. The retained
stage now passes its transform into the renderer. The new Vulkan
samples match pinned Flutter exactly at zero and full red; the
intermediate red samples differ by at most nine levels. That checks
the orientation but not pixel-identical rotated backdrop edges.
Neither authored probe adds original case credit.

### Explicit edge modes on an isolated child

`ImageFilter::blur_with_tile_mode` now lowers an unbounded sampled
blur into the retained wgpu subtree stage. The pinned
`subtree_blur_tile_mode_test.dart` probe paints a two-color 8×6 strip
and checks 17 straight-RGBA samples through the halo and both source
edges for clamp, repeat, mirror, and decal. In the transposed scene,
the same samples exercise the vertical pass. All 136 values match the
mounted Vulkan counterparts exactly at sigma 1. The horizontal pass
retains the original source rows when it precedes a full-resolution
tiled vertical pass; repeating the already expanded halo instead
would change the tile period.

Changing the edge mode invalidates downstream isolation while
retaining the generation of the unfiltered source. This is authored
coverage; no additional original registration is counted. That test does not establish large-sigma
behavior over an entire output frame.

### A clip must not remove a source whose blur reaches inside

The pinned `subtree_blur_parent_clip_test.dart` puts a 2-pixel red
child entirely to the left of an ancestor clip. Only its filtered
halo crosses the clip. Flutter produces alpha 75, 15, and 1 in the
first three in-clip columns for decal, and 255 in those same columns
for clamp. Pixels outside the clip and after the halo remain clear.
Incular previously returned transparent for all samples: picture
bounds triggered effect-layer culling before the blur.

The compositor now keeps blur subtrees eligible even when their
unfiltered pictures miss the ancestor clip. It records the source
without that clip for a nonzero filter; the renderer still applies
the clip to the filtered composite. Both alpha rows match Flutter
exactly on mounted Vulkan. The six focused filter tests passed.

### Large blur keeps detail on the other axis

At sigma 16, a vertical blur previously collapsed alternating
one-pixel red and blue columns into opaque purple because both
dimensions were downsampled. The pinned Flutter capture keeps the
columns exact. The new wgpu downsample and reconstruction choose a
resolution per axis; a unit-scale axis loads only its own texels.
There is still downsampling along the active axis.

The mounted test checks both image orientations, clamp and decal,
and the zero, 1, and 16 sigma controls. All 384 stripe pixels and
24 adjacent transparent pixels match pinned Flutter exactly, and
the native counter confirms that the sigma-16 path was exercised.
Both focused production-shader downsampling tests also passed.
This does not evaluate large kernels' entire active-axis response.

### A sampling rectangle on an isolated blur

The pinned engine has distinct bounded-blur paths. Its
`display_list/skia/dl_sk_conversions.cc` does not pass the sampling
rectangle into its blur. Also, the pinned `ImageFilter::filter` in
`lib/ui/painting/image_filter.cc` reconstructs dynamic tile-mode
filters without their rectangle when it substitutes a different tile
mode. The bounded probe therefore supplies explicit decal and checks
both Flutter tester modes (`--enable-impeller` for the bounded path;
the normal software tester records the fallback). Incular continues
to render with wgpu only.

`ImageFilter::bounded_blur` now executes the sampled restriction
before the Gaussian convolutions and normalizes by the contributing
alpha. With a half-alpha red strip next to opaque blue, zero sigma
leaves both original colors and alpha unchanged. At sigma 1 the
bounded wgpu filter excludes all blue and makes every nonempty pixel
opaque red. It matches the pinned bounded core at x=7 through 13.
The wgpu halo occupies x=5 through 14 in this scene, so edge support
is still partial. The seven mounted filter tests, retained slot size
checks and production bounded-mask shader readback passed.

The [placement probe](reference-probes/test/placed_image_filter_blur_test.dart)
also pins the complete 64-pixel alpha scanline for centered opaque
sources. At sigma 0.5, 1, 1.5, 2, 3, and 4, Impeller extends the
four-pixel source by 0, 1, 2, 3, 5, and 6 pixels on each side.
Changing only the Vulkan kernel radius to the rounded Impeller formula
left the sigma-3 halo one pixel short on both sides. It also removed a
right-edge pixel that the neighboring-color scene currently matches at
sigma 1. The result pointed to source snapshot and sample alignment in
addition to kernel radius.

The pixel-aligned full-resolution path now reproduces the Impeller prefilter.
It averages the four diagonal neighbors, masks each sample in local
coordinates and applies the calibrated Gaussian on a padded snapshot. Four
exact centered scanlines match with sigma 1 and 3, a sampling width of 4
and a source width of 4 or 8. The offset sampling rectangle also matches
the exact scanline where it excludes the adjacent blue source. Translating
each source by 0.25, 0.5, 0.75, and 1 device pixel also matches exactly.
Impeller keeps the fractional source origin in its filter snapshot and the
finished layer shifts by one pixel at the half-pixel origin. Fractional
source sizes remain open.

The full-resolution path now selects its resolution using the calibrated
sigma, matching four more centered scanlines at sigma 5 and 5.75 and their
fractional placements. At sigma 6 with a four-pixel source and mask,
Incular previously drew nonzero alpha from x13 through x50. Both renderers
now draw from x20 through x43.

The half- and quarter-resolution paths apply the four-tap mask at the
downsample rate on the padded snapshot, run both Gaussian axes at that
resolution, and linearly expand the normalized result. With an
eight-pixel source and four-pixel mask, both renderers end sigma-6 and
sigma-8 scanlines with alpha 191 and 64. At sigma 12 both finish with
223, 159, 96, and 32. The integral and half-pixel snapshots are covered.
The 1/8 and 1/16 resolutions use larger reference neighborhoods and
remain open.

### Isolating filter kernels from the source raster

The authored `image_filter_identical_input_test.dart` probe captures a
64 × 48 pixel-aligned alpha pattern before and after six filters. The
native comparison uses a mounted image filter and WGPU Vulkan, not
a CPU implementation in place of rendering. All 3,072 pixels of the
unfiltered pattern are byte-identical, so the following remaining
deltas cannot be attributed to Placeholder stroke antialiasing.

| Control | Exact RGBA pixels of 3,072 | Max alpha delta | Nonzero-alpha support differs |
| --- | ---: | ---: | ---: |
| Source | 3,072 | 0 | 0 |
| Sigma 1 | 3,072 | 0 | 0 |
| Sigma 3 | 2,576 | 12 | 15 |
| Sigma 10 | 2,573 | 1 | 92 |
| Sigma 3, offset by (5, 6) | 2,571 | 12 | 20 |
| Dilate (3, 2) | 3,072 | 0 | 0 |
| Erode (1, 1) | 3,072 | 0 | 0 |

At the same source location sigma 3 has alpha 89 in Flutter and 101 in
Incular, both before and after the translation. The morphology kernels
are exact for this input; that does not establish complete transformed
or antialiased source parity.

Flutter's pinned CPU reference has a different algorithm from the
current WGPU full-resolution Gaussian. The
[pinned Skia raster blur](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkBlurEngine.cpp#L245-L447)
uses a Gaussian for low sigma and three combined box kernels in the
moderate regime. A separate integer convolution of this same alpha
pattern, with window widths 6/6/7, agrees on 3,070 of 3,072 sigma-3
samples, with the two differences one level each. This is diagnostic
evidence about the kernel, not a native rendering result.

Run `bash audits/flutter-3.50.0-parity/replay-identical-filter-input-linux.sh`
with the native Vulkan adapter configured. If the shallow pinned
checkout cannot resolve packages from scratch, pass an already-resolved
test project through `INCULAR_FILTER_REFERENCE_PROJECT`; the runner
checks both Flutter package roots against the pinned checkout before
running it. No authored scene adds registration-site credit.

### Matching the full-resolution subtree blur kernel

An ordinary unbounded ImageFiltered blur now selects the existing
WGPU three-box coverage weights at moderate, full-resolution sigma.
The explicit unbounded decal option and the basic ImageFiltered blur
constructors use the same choice. This changes kernel weights, not
the renderer or pass count. Low sigma, downsampled large blur, bounded
alpha normalization, and explicit non-decal edge modes retain their
existing paths.

In the identical-source comparison, the untranslated and translated
sigma-3 scenes each go from a maximum alpha delta of 12 to 1.
Both now have 3,070 of 3,072 exact RGBA pixels and identical alpha
support. The two remaining differences in each are one alpha level.
Source, sigma 1, dilation and erosion remain byte-identical; the
downsampled sigma-10 control still differs by at most one alpha level.
The focused capture regression now checks those bounds. A separate
fixed-point reconstruction of the reference's integer divider also
matches the last two sigma-3 samples, isolating that error from
the shape of the kernel; the GPU still uses its float sampling pass.

Replaying all four unchanged Flutter original goldens with native
captures from before and after the change improved the offset blur
at :32 from 430,133 to 465,493 exact pixels out of 480,000. Visible
pixels differing by more than one level fell from 39,939 to 6,114;
maximum alpha delta fell from 10 to 3. The three other original
captures were unchanged. The four full originals remain partial,
not pixel-identical matches. All eight focused WGPU image-filter
checks passed with the actual Vulkan adapter.

A follow-up WGPU byte-alpha experiment eliminated both rounding ties
in the white identical-source fixture. It rounded each aligned 8-bit
pass explicitly and rescaled premultiplied RGB. That change was not
adopted: the actual original offset capture fell from 465,493 to
461,151 exact pixels, and visible differences over one level rose
from 6,114 to 7,326, even though the alpha-only error count improved.
The selected implementation keeps the better full-color result.

### An active narrow axis keeps its weights

A uniform 176-pixel-long stripe isolates the center profile of a
sigma-3 blur. In pinned Flutter the entire 64-sample profile stays
unchanged when the other axis is also blurred at sigma 16. This
holds for the horizontal and vertical transposes.

The native narrow-only control matched, but adding the large axis
replaced its full-resolution kernel with Gaussian weights. Center
alpha changed from the reference 199 to 208. The renderer now
preserves the selected profile for an axis whose own factor is
one, leaving downsampled axes on their existing path. All 256
center-profile alpha values match in WGPU, and the counters confirm
that the broad cases still downsample once. The comparison establishes
the center profile, not all pixels near the long stripe's ends.
All ten focused Vulkan filter tests passed. This authored control
adds no registration-site credit.

### The original Placeholder's source draw is already different

`replay-placeholder-raster-linux.sh` renders the same 800 × 600
Placeholder, stroke widths, clip and translation as the original
scenes, but removes the filter. It compares every raw straight-RGBA
pixel. The border region excludes diagonal endpoints; the isolated
diagonal region excludes the border and central crossing.

| Source | Isolated border exact | Diagonal differs / nonzero union | Diagonal support differs | Max diagonal alpha delta |
| --- | ---: | ---: | ---: | ---: |
| Width 2 | 2,772 / 2,772 | 4,724 / 6,304 | 788 | 18 |
| Width 4 | 5,512 / 5,512 | 4,695 / 10,184 | 454 | 16 |
| Width 2 at (50, 50) | 2,588 / 2,588 | 4,197 / 5,619 | 699 | 27 |

The center crossing adds separate errors, but is not their main
source. For width 2 and a pixel center 1.5 px from the diagonal,
Flutter produces alpha 8–11 in the unshifted scene and wgpu produces
zero. The current wgpu fringe ends 0.5 px outside an isolated edge,
while a unit pixel's projection onto this diagonal spans 1.4 px.
An ideal area-integrated strip predicts alpha about 11 there. This
explains the missing support and suggests where to investigate; it
does not model the remaining variation in Flutter's measured alpha.

Both engines use the same Placeholder dimensions, path, and default
color; the axis-aligned rails match byte for byte. Do not tune the
filter or the widget's border defaults to compensate for this
diagonal raster differential. The replay requires actual Vulkan
capture and leaves the original four registrations partial. To use
an existing package configuration, point
`INCULAR_REFERENCE_PROBE_PROJECT` to a resolved project using the
pinned checkout for both Flutter packages.

A trial widened the centered stroke mesh by the maximum projected
pixel radius, then integrated the pixel area in the path shader
from the fragment's coverage derivatives. On the three unfiltered
sources, mismatched support in the isolated diagonals fell from
788/454/699 to 0/0/2, and the axis-aligned rails still matched.
However, the original unshifted and shifted blur captures got
worse: visible errors above one level rose from 21,100 to 22,711
and from 6,114 to 6,479, respectively. Dilation changed from 4,348
to 4,344 and erosion improved from 4,770 to 3,394. Ideal area
integration does not reproduce the pinned path edge raster and
does not improve all the mounted originals. The trial was not
adopted or counted as a parity fix.

### Isolating one diagonal without the stroker

A fresh replay reproduced all four original filter captures, with
exact-pixel counts of 378,171, 465,493, 475,652 and 475,229 out of
480,000 respectively. The unfiltered Placeholder's axis-aligned
borders still match exactly.

The authored isolation captures the same 3:4 diagonal segment as a
stroked path, reversed stroked path, direct line, and filled
quadrilateral in pinned Flutter, separately from any filter or path
intersection. All four Flutter forms are byte-identical between the
caps at every quarter-pixel phase. Reversing the WGPU stroke also
changes no pixels there. However, even sending the equivalent filled
quadrilateral to WGPU leaves 20–40 pixels with different coverage
support and a maximum alpha difference of 18–23 levels, depending on
phase. The WGPU stroke and fill agree on support and differ by at most
four alpha levels. This isolates the main difference to how the
diagonal outline covers pixels, not to stroke direction, joins,
filter sampling, or the Placeholder's border settings.

For a repeatable Vulkan capture, set `INCULAR_DIAGONAL_STROKE_DIR`
to an existing absolute output directory and run:

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe diagonal_stroke_isolation_test.dart
cargo test --locked --offline -j1 -p incular --no-default-features --features vulkan \
  --test flutter350_placeholder_stroke_pixels -- capture_isolated_diagonal_stroke_at_four_subpixel_phases --exact --test-threads=1
python3 audits/flutter-3.50.0-parity/compare-isolated-diagonal.py "$INCULAR_DIAGONAL_STROKE_DIR"
```

This is isolation evidence, not a pixel-parity fix or additional
registration credit.

### Bound the analytic cover of a thin convex outline

The [reference edge setup](https://raw.githubusercontent.com/google/skia/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkAnalyticEdge.cpp)
uses quarter-pixel endpoint Y positions, and its
[trapezoid walk](https://raw.githubusercontent.com/google/skia/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkScan_AAAPath.cpp)
rounds horizontal crossings to a sixteenth of a pixel. Applying those
phases in a separate geometric area calculation predicts complete
support for the pinned diagonal fringe. The WGPU convex shader already
uses those phases, but an elongated polygon fell back to the mesh
because its axis-aligned draw box would shade too much empty space.

The WGPU cover can now follow the major edge of an opaque convex
quadrilateral. Its draw quad is conservatively padded for a whole pixel
and scan crossing rounding, and is subject to the same area budget.
The filter kernel and path geometry are unchanged. A unit test checks
the device footprint (less than one-eighth the axis-aligned box for
the sample) and rejects an extremely thin shape that would exceed the
budget. This bounds the shading area, not hardware timing.

Across the four Vulkan phases, filled-outline support now matches the
reference exactly: the previous 20–40 wrongly uncovered pixels are
gone and the maximum alpha delta is 2, 3, 5 and 3 respectively. The
GPU regression asserts the pinned alpha at four faint pixels that the
old mesh omitted. This first step does not change compound strokes or
claim the four original image-filter goldens match.

### Separate stroke contours are not separate convex draws

The authored `compound_diagonal_stroke_test.dart` draws two opaque
butt-capped diagonals as a single path and as two calls. Even with
empty device rows between the contours, pinned Flutter gives 273
different alpha samples. A parallel pair that shares rows differs
at 443 samples. Rendering the convex strokes independently is not
an equivalent way to paint a compound path.

The pinned [general scan walker](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkScan_AAAPath.cpp#L1311)
retains the finer horizontal phase and visits a three-quarter strip
in two steps. Its [two-cell triangle calculation](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkScan_AAAPath.cpp#L495-L511)
also drops low bits before squaring. These rules matter away from
path crossings as well as at the caps.

Incular now reuses its analytic quad pipeline for up to four
wide-band diagonal stroke contours that share no device row.
The quads keep the generic scan's phase and strip subdivision but
are submitted together in one batched draw, without tessellating
the strokes. The separated control improves from 390 alpha
differences (18 with wrong pixel support) to an exact full mask.
Shared rows or overlapping contours stay on the union mesh.
The Placeholder and its four original filter frames therefore
remain open.

To regenerate `flutter_compound_diagonals_160x144.alpha8`, run
the probe with `INCULAR_COMPOUND_STROKE_DIR` set and concatenate
the alpha channels of the complete 160 × 144 compound captures
in order: separated, parallel, crossing. This authored comparison
adds no credit to the original-registration tally.

A follow-up admits two parallel contours whose padded covers are
clearly apart even when they share device rows. The generic walk
still splits a strip at the other contour's fractional endpoint.
If the projected cap edges reverse order at the final integer
boundary, the walk schedules quarter-row checks there, also on
the other contour. Omitting that shared terminal row left nine
different alpha samples in the parallel control.

The native test compares complete masks for the original
row-disjoint case, the parallel case, and an antiparallel
endpoint-order control. Near-parallel strokes with overlapping
coverage and actual crossings still use the union mesh.
For the expanded fixture, concatenate separated, parallel,
parallel-reversed, near-parallel, and crossing. No original
registration changed disposition.

All three disjoint coverage masks are exact and use one batched draw
each on Vulkan and GL. All five focused native tests passed on each.

### The morphology input clip changes coverage before filtering

The source-only diagnostic `measure-compound-stroke-scan.py` walks
the straight stroked outlines in fixed point and compares actual
reference captures, without changing WGPU. Against the unfiltered
thin, thick and translated Placeholder frames it misses only
1, 40 and 1 alpha samples of 480,000 respectively, with identical
ink support. The simple two-stroke crossing still differs at nine
samples. This is a diagnostic model, not a runtime renderer fix.

The pinned `subtree_morphology_frozen_source_test.dart` then filters a
frozen copy of the exact unfiltered Flutter pixels and compares it
with the live Flutter widget. The interior still differs at 4,348
alpha samples for dilation and 2,198 for erosion. The difference
does not require Incular or a different extrema kernel.

Reapplying the same extrema footprint to pinned source captured
with a one-pixel margin reproduces all 452,400 interior dilation
alpha samples and all 477,204 interior erosion samples. A two-pixel
source margin also matches dilation but changes 4,780 erosion
samples. These are alpha-only results with kernel-radius borders
excluded; no original goldens are claimed fixed. This identifies
the source raster clip as part of the behavior to reproduce, not a
reason to compensate in the filter weights.

Run the compound probe with `INCULAR_COMPOUND_STROKE_DIR` and the
morphology probe with `INCULAR_FROZEN_MORPHOLOGY_DIR` to collect
the captures. Then run
`python3 measure-compound-stroke-scan.py --compound-dir COMPOUND --frozen-dir FROZEN`
from this audit directory. The optional `--placeholder-dir` and
`--filter-dir` arguments accept the output directories from the
two original-source replay helpers.

The native retained-source trace puts the untransformed dilation
at (-4, -4) with an 808 × 608 input, and erosion at (-8, -8)
with an 816 × 616 input, versus the 800 × 600 output. Those
inputs use conservative stroke bounds rather than the extent
requested by the filter or the tight outline of the stroke.

The Vulkan test
`frozen_padded_flutter_source_matches_live_morphology_pixels`
also takes the one-pixel padded files from that Flutter probe,
uploads them as real unfiltered image textures, applies the two
mounted Incular filters, and reads the results back. Set
`INCULAR_FROZEN_MORPHOLOGY_DIR` to the same probe output directory
when running the focused `flutter350_image_filter_original_pixels`
target. With the uploaded Flutter source both filtered outputs
match every straight RGBA channel of all 480,000 pixels per
frame, including the outer rows, directly against the live
pinned captures. This
checks the native filter with identical source pixels, not the
native vector raster or the original full frame.

The padded straight-edge scan model exactly reproduces all
482,804 alpha samples per source and all 480,000 output alpha
samples per frame for both operations. The erosion model had
1,140 source alpha differences when clipping double-precision
outline coordinates as complete polygons. Converting endpoints
to single precision before clipping removed all but three.
Preserving the Y events where individual edges meet the clip
removed the last three, consistent with the pinned
[line clipping](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkLineClipper.cpp#L166-L259)
and [analytic edge setup](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkAnalyticEdge.cpp#L151-L198).
The model is not on the rendering path.

### Bound axis-aligned morphology input to its sampling reach

The pinned `subtree_morphology_remote_ink_test.dart` paints a long
bar with its left end 32,768 logical pixels outside a 20 × 16 capture.
Pinned Flutter emits the expected left edge and right cutoff at
both 1× and 2×: dilation grows the visible bar, and erosion does not
mistake the capture edge for the start of the bar. A bar more than
the kernel radius outside the output stays transparent. Before
this fix, Incular tried to allocate a 32,788 × 16 source and failed
on a device with an 8,192-pixel texture limit.

Axis-aligned morphology now intersects the retained source bounds
with the target expanded by the kernel radius on each axis. It
retains outside texels that can contribute without storing remote
ink. The projected and backdrop paths are unchanged. A same-size
crop can change the child's texture-local placement, so the
retained source tracks that placement and the morphology result
tracks the source texture's revision. The three authored scenes
do not change the original registration count.

All ten focused Vulkan capture tests passed. Replaying the four
original frames left the exact pixel counts unchanged: 378,755
for blur, 466,119 for offset blur, 475,652 for dilation, and
475,229 for erosion out of 480,000 pixels each. The input bound
fix is not a fix for the original Placeholder raster differences.

### Original dilation and erosion raster matches

For a sole opaque straight compound stroke in an axis-aligned
morphology source, wgpu now uses the actual stroke outline bounds
and emits coverage spans from clipped fixed-point edges. The scan
runs only on a retained source miss. Opaque span interiors use
intervals, not a device-sized CPU image; wgpu batches the emitted
spans into the source texture and runs the same extrema pipeline.
Curved, translucent and unsupported or over-budget strokes keep
the normal mesh path. Backdrop, blur and projected morphology do
not change here.

The unchanged Flutter 3.50.0 originals at
`widgets/image_filter_test.dart:49` and `:61` now match all
480,000 straight RGBA pixels each in the Linux Vulkan capture.
The replay fails if either image changes by even one channel.
Together with the separate identical-texture check, this covers
the first and last pixels, the clipped outer rails, and crossing
diagonals without adjusting the filter weights. The two original
blur frames remain partial; their previous pixel counts are
unchanged. This runtime comparison has not been repeated on GL.

### Original centered blur and clipped translated source

The pinned Flutter reference blurs a one-pixel-padded frozen
Placeholder bitmap with exactly the same centered sigma-10 alpha
as the live widget. Doing the same under a (50, 50) translation
with sigma 3 differs at 17,218 alpha samples, by at most three
levels, even in Flutter. The two live captures match their original
goldens. The translated blur's required input clip changes how the
stroke is rasterized; a complete frozen bitmap can't reproduce it.

For a sole opaque straight compound stroke and an ordinary decal
coverage blur, wgpu uses the tight stroke outline intersected with
the filter's conservative three-sigma input request. For moderate
supported sigmas on byte-format targets, it evaluates the
[three-box integer impulse](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkBlurEngine.cpp#L386-L445)
and rounds premultiplied RGBA at the end of each separable axis,
using the [pinned fixed reciprocal](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkVx.h#L790-L825).
This is a bounded two-pass shader path. Ordinary Gaussian,
bounded and tiled blurs, backdrops, drop shadows, higher sigma
and other input shapes keep their existing routes.

On Vulkan, the centered original at `widgets/image_filter_test.dart:20`
matches every channel of all 480,000 pixels and is gated by the
original replay. The translated original at `:32` improved from
466,119 to 479,993 exact pixels and still has seven differing pixels
(maximum alpha delta one); it remains partial. Dilation and erosion
remain exact. No GL run is claimed.

### Original translated blur raster match

The pinned `offset_blur_source_clip_test.dart` rasterizes the
translated stroke with a right and bottom clip nine pixels beyond
the 800 × 600 output. Drawing it with a tighter origin, the full
device origin or the halo origin yields the same 760 × 560 source.
Five antialias samples on the clipped scan rows explained all seven
remaining filtered pixel differences.

When an entire edge is to the right of the clip, the scan now
excludes its Y events instead of projecting them to the clip. An
open winding interval at the right boundary closes at the viewport.
Once edges are active, equal X no longer reorders them by slope.
This retains the fractional crossing step where the clipped
diagonal enters the source and corrects the opposing diagonal on
those same rows. The pinned
[edge setup](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkEdgeBuilder.cpp#L324-L336)
and [scan walk](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkScan_AAAPath.cpp#L1448-L1481)
separate these conditions. Kernel and readback are unchanged here.

All 480,000 straight RGBA pixels now match the unchanged
`widgets/image_filter_test.dart:32` fixture on Vulkan. The replay
requires full pixel identity for all four original blur and
morphology images. The two original matrix-filter captures are
separate cases and remain partial.
