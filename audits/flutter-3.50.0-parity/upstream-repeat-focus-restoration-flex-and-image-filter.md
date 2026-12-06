# Animation repeats, traversal, restoration, flex, and image sampling

Pinned Flutter 3.50.0 `ab2912035e`; unchanged Incular production `c647cb85`.

- Five exact AnimationController repeat cases match bounded and
  reversing values, status switch at 1000 ms, and finite counts
  (:873, :920, :1126, :1289, :1324). Count zero (:1267) diverges:
  Flutter debug rejects it; Incular keeps reversing through 425 ms
  and its future stays pending. Count one completes at 100 ms.
  The later signed-entry comparison at :1278 now rejects -1 before
  changing value, ticker or an existing run. An ongoing one-cycle
  control remains pending at 25 ms and completes at 100 ms after
  the rejected call. Rust keeps the existing unsigned options
  and validates host-supplied signed counts explicitly. Missing
  duration has its own later comparison. See
  `flutter350_upstream_animation_repeat`, `flutter350_upstream_repeat_invalid_count`,
  and `flutter350_signed_repeat`.
- Focus traversal matches numerical order, lexical order, and skip
  under ExcludeFocusTraversal (:1279, :1331, :3691). Rust uses
  equivalent normalized Tab/Shift+Tab because the original Dart
  FocusNode methods have no public attached-node counterpart.
  A separate pinned, verified explicit-request comparison observes
  that Flutter does let the excluded child take focus directly.
  Incular leaves the previous host target in place and both nodes
  report primary focus. The direct-adoption path wrongly searches
  the traversal-filtered list. See `flutter_focus_traversal_upstream_parity`
  and `focus_exclude_traversal_reference_test.dart`.
- Restoration reads an existing bucket without dirtying it
  (:147); writing still persists. Claiming an empty new bucket
  (:172) does not request an early save in Incular, and flushData
  (:238) starts a write immediately even with a pending visual
  frame. Flutter schedules the empty claim and waits for that
  frame before flushing. Both paths retain the values after
  writes. These compare the injected storage request timing,
  not the engine channel/serialization. See
  `flutter350_restoration_dirty_flush_parity`.
- RenderFlex spaceBetween with spacing matches exact geometry
  in both axes (:494). The explicit alphabetic Flex selector now
  pairs :914: two baseline-less children stay at y=0 in both vertical
  directions and the renderer reports no baseline. The Baseline
  physical-view fixture (:115) now supplies explicit alphabetic
  placement, processes actual 0×0 platform metrics, and checks the
  same retained element at 0×0, 800×180, and 0×0. The child uses the
  bottom edge when it reports no baseline. Negative spacing
  (:1256) asserts on Flutter's debug constructor and becomes
  zero gap in Incular's widget adapter. See
  `flutter_flex_baseline_geometry_parity`.
- The original ImageFiltered matrix and enabled/disabled cases
  report passes (:104, :158). A different authored pinned fixture
  proves actual matrix sampling: scaling a red-blue tiled child
  2× gives Flutter default blended pixels [191,0,64] and
  [64,0,191] at its seam; actual Windows wgpu keeps [255,0,0]
  and [0,0,255], like Flutter's explicit nearest control.
  Identity, disabling and scaled extent agree. Rust lowers the
  filter to a paint-space transform rather than a filtered
  intermediate raster. No original golden or native layer
  equivalence claim. See `flutter350_image_filter_matrix_sampling`
  and `image_filter_matrix_sampling_test.dart`.

### Matrix image filter sampling recheck

The default matrix ImageFiltered now selects the retained resampling
path at Flutter's Medium quality, mapped to Incular's linear sampler.
Windows wgpu now matches the two pinned 2× seam samples within one byte
per channel. Identity, disabling and the unpainted exterior still pass.
The retained test also checks the untransformed source, scaled output
bounds, linear sampling, and removal of the filter when disabled. This
does not establish mipmap behavior for minification or high-quality
sampling, and it does not upgrade the original golden coverage.

### Matrix image filter minification

The authored pinned `image_filter_matrix_minification_test.dart`
reads actual Flutter RGBA. At a 4:1 horizontal reduction, nearest and
Low leave a three-red/one-blue stripe solid red. Medium (also the
default) returns `[191, 0, 63, 255]` instead of aliasing away the blue.

Incular preserves the Medium matrix policy instead of collapsing it to
Low. On wgpu, a minifying transform builds only the needed mip levels
from the isolated source and linearly samples between levels. Odd-sized
source texels contribute by area; nearest and Low do not allocate mip
levels, and neither does magnification. The retained final filter cache
keeps the result when source, matrix, and geometry are unchanged.
The optional D3D11 renderer's single-level fallback is unchanged.

The focused GL/llvmpipe test builds and reads the production shader's
mip chain, verifies the Flutter sample to one byte per channel, tests
fractional levels, and checks pixels outside the filtered shape remain
transparent. The widget tests also check the retained default mode.
This is not full original golden equality or a different GPU backend
comparison.

### High-quality matrix transforms

Pinned Flutter's High setting uses the Mitchell-Netravali kernel
with B=C=1/3. The authored probe reads red/blue edge pixels: the two
inner samples change from `[191,0,64]` and `[64,0,191]` at Low to
`[193,0,62]` and `[62,0,193]` at High. Opaque interiors and pixels
outside the filtered bounds retain their original values.

The production wgpu resample shader now applies that separable cubic
kernel for High. Its output remains premultiplied and bounded; negative
lobes cannot produce negative alpha or paint beyond finite source
coverage. The GL readback and retained Transform tests verify that High
does not lower to Low. Ordinary image draws keep their existing path.
This comparison adds no original golden registration.

### Focus traversal from a directly focused skipped node

Hosted focus now adopts the explicit focus request in the earlier
fixture, and the excluded ancestor retains focus-within without
becoming primary. A follow-up found that the first Tab from that
middle node incorrectly jumped to the first candidate. A focused
node now participates as the ordering anchor, without making any
other excluded node a stop. Tab moves to the next sibling and
Shift+Tab to the preceding one, matching the pinned probe. A
node-level skipTraversal flag likewise skips normal traversal
while allowing direct focus and preserving the reverse anchor.
Both pinned probes and all 18 focused Incular traversal, hosted
focus and editor checks pass. The :3691 API comparison is still
partial: Incular drives the equivalent Tab intent, not Flutter's
attached FocusNode.nextFocus method.

### Nested and all-skipped focus groups

The pinned original group cases :3505, :3539, :3572, and :3622
all pass. Incular's retained checks verify that Tab does not move
an explicitly focused node when the group or all nodes are skipped,
that a nested unfocusable group never takes focus through either Tab
or a direct request, and that an empty RTL group leaves the only
focused sibling unchanged. All eight Rust tests in the traversal
target pass. These are partial ports: Tab does not expose the
original programmatic nextFocus return value, and the nested
test checks node focus rather than Focus.of and onFocusChange.

### Focus owns a node by default

A plain Focus previously collapsed to its child when no node was
supplied, so Tab skipped it altogether. Each mounted Focus now owns
a node unless one is supplied, and the node survives compatible
rebuilds. A pinned behavioral probe and the Rust counterpart verify
entering the middle Focus, preserving it across a child height change,
and then continuing to the following control. Initial autofocus and
supplied-node behavior still pass. All 29 focused Rust checks passed;
this authored verification does not add an original registration.

### Explicit restoration flush follows scheduled frames

The :238 timing mismatch is repaired. Application flushes wait for
a scheduled framework frame or a native redraw, include changes made
by post-frame callbacks, and bypass the debounce when no frame is
scheduled. Unscheduled headless layout does not stall a save, and
suspend and shutdown can still force persistence without a frame.
All 26 selected Rust tests passed. The separate empty-bucket dirty
case (:172) is not part of this fix; the engine channel and snapshot
format are not claimed equivalent.

### Empty restoration buckets survive a save

The :172 behavioral mismatch is repaired: claiming a new empty scope
requests a save before its first value write. The optional, backward-
compatible snapshot field records bucket paths separately from values.
Reopening an empty persisted bucket is clean; releasing a live lease
does not delete data. Removing an empty subtree updates persistence
without deleting similarly prefixed siblings. The pinned originals
:147, :172 and :238 pass, and the five Rust timing/bucket tests plus
23 restoration regressions pass. The separate same-turn handoff
port still reports the existing strict duplicate-lease mismatch.
The Flutter engine binary format is outside these behavioral matches.

### Multi-window restoration redraw isolation

A separately reproduced Incular integration bug let an unrelated
primary-window frame satisfy a deferred save before the scheduled
secondary window rendered. The save now waits for the redraw owners
captured at the request, includes the secondary frame's updated value
in the first snapshot, and does not wait for later unrelated redraws.
Closing, hiding, or making the awaited window zero-size releases its
wait; idle and headless retry still pass. This is an Incular host
check, not an extra Flutter registration.

## Current repeat count validation

Pinned :1267 and the native regression now reject zero in debug builds before
changing the controller or canceling an existing ticker. The extended native
test checks both the next-frame and timestamped entry points and shows an
already-running controller progressing from .25 to .5 after rejection.
`None`, not zero, is the unbounded repeat request. The five native finite
and indefinite repeat controls also passed.


## Restoration disposition recheck

On Nov 26 both original pinned cases, `restoration_bucket_test.dart:172`
and `restoration_test.dart:238`, passed again, along with the seven
`flutter350_restoration_dirty_flush_parity` cases. :238 is a full
behavioral pair: the boundary is the start of observable persistence,
with zero saves before a queued frame, exactly one at its end, and an
immediate save while idle. The format and engine IPC are not compared.
:172 matches the original empty-bucket dirty and value-save assertions;
it stays partial because Incular does not expose Flutter's debug-owner
metadata. At the time of this check the separate live-lease handoff
failed; [the later ownership audit](upstream-restoration-scope-ownership.md)
records the explicit staged replacement that now passes.

### Programmatic focus group parity

Eight pinned originals now have matched native fixtures:
`focus_traversal_test.dart:3364, :3374, :3505, :3539, :3572,
:3622, :3691, :3733`. Mounted traversal groups and
ExcludeFocusTraversal introduce no accessibility node on an empty
scene. A plain or nested unfocusable group denies explicit requests
from both focus nodes found through their mounted contexts, without
calling onFocusChange. Its eligible sibling keeps primary focus.

The runtime now exposes programmatic next/previous traversal and
reports whether primary focus moved. All-excluded groups and an
empty RTL group do not move focus; an exclusion between eligible
targets is bypassed. The native API uses the window's current
primary focus (the initiating node in these originals), not every
possible FocusNode-relative traversal policy. Forty-four related
native tests passed, including keyboard input and editor selection.

## Owned restoration manager memory events

The pinned `services/restoration_test.dart:16` registration passed.
The native fixture starts a real application with an in-memory
restoration store. The runtime-owned manager reports one creation;
cloning the restoration capability neither creates another manager
nor drops the first early when the app is released. The final handle
releases that same allocation and produces one disposal. All 15
focused persistence, bucket ownership, and dirty-flush checks passed.

### Explicit matrix quality for backdrops

A pinned Flutter widget probe puts 32×16 red/blue stripes behind a
clipped BackdropFilter at DPR 1. Quarter-scale Low returns solid red;
explicit Medium and the unchanged default return `[191, 0, 63, 255]`.

`ImageFilter::matrix_with_quality` carries all four policies through
subtree and backdrop filters. A direct or composed backdrop uses the
same production matrix sampler as an isolated subtree. Only Medium
minification adds mip work, and its source copy, mip passes, and final
sample share the effect encoder. An explicit quality change keeps the
layer ID, but invalidates that layer's filtered-result signature.

The wgpu offscreen test uses the backdrop affine mapping and actual
readback of the striped capture, matching the pinned bytes to one
channel level. The retained widget tests compare all four modes and
the generation change inside a composed backdrop, with the color
stage still in order. This compares an isolated offscreen capture,
not the full original golden or the optional D3D11 fallback.

### Full original matrix captures and transparent edges

The two unchanged pinned originals (:104 and :121) regenerated
800×600 Linux reference PNGs. Incular rendered their scaled and
translated/rotated scenes through its retained widget tree and
headless Vulkan wgpu, using the pinned Ahem font. This supersedes
the older nearest-sampling mismatch, not the full original goldens:
scale matches 477,037 of 480,000 RGBA pixels exactly; rotation
matches 477,571. The counts of visible samples differing by more
than one level are 2,857 and 2,300. The original cases remain
partial for the remaining minification and scene raster differences.

The authored 24×24 probe isolates a blue rectangle. Before the fix
the native Low edge alphas were [0, 255, 0, 255, 255, 255, 255];
pinned Low reports [24, 231, 113, 157, 182, 255, 255]. Native
matrix bilinear sampling now uses transparent taps outside the
captured surface rather than extending the edge texel as opaque
or cutting it off outright. This applies to base-level bilinear reconstruction. Minifying
mip filters retain their existing coverage policy; the four focused
Vulkan shader controls for minification, cubic sampling, mip area and
backdrop mapping still pass. The mounted Vulkan test checks the pinned Low and Medium
samples within their observed rounding ranges and unchanged solid
blue interiors. Nearest and cubic are not changed by this fix.

Use [the local matrix replay](replay-original-matrix-filter-linux.sh)
to regenerate the exact references, capture the native output and
report pixel differences. No remote Skia Gold match is claimed.

### Axis-aligned mip coverage control

Pinned Flutter and actual Vulkan wgpu agree exactly for a solid
32×16 blue input minified horizontally to 8×16 or on both axes
to 16×8. Samples on the retained outer rows and columns stay
opaque, and the immediately neighboring pixels outside the
scaled extent are transparent. This positive control explains
why the rotated/base-level decal change is not applied to the
existing minifying mip footprint. It does not claim the full
half-scale scene's source border or font samples match.

### Cropped-origin minification

A plain scale test did not expose the remaining seam. The paired
authored probe puts a tiny extra rectangle just outside the blue
band to make the captured source odd-sized and shift its origin.
Before the fix the outer column's pinned alpha 48 was clipped to
zero in Incular, and an upper blue sample was 192 instead of 235.

The wgpu matrix mip pipeline now selects its level with the reference's
half-level sharpening bias, uses a triangular footprint on odd source
axes, and reconstructs transparent taps per level without dimming the
interior of an unscaled axis. The bias agrees with the independently
published [Skia level computation](https://skia.googlesource.com/skia/+/main/src/core/SkMipmap.cpp#198);
the edge and crop behavior was measured against the pinned Flutter build.
The mounted Vulkan test checks all four crops, preserving exact zero
and full-alpha samples. The positive right-edge sample is now 48; the
upper sample is within the pinned renderer's rounding range. The ordinary
even/odd area tap and the new triangular tap have separate GPU controls.

In the full original :104 replay the number of visible samples differing
by more than one decreased from 2,857 to 1,497 out of 480,000.
The rotation count is unchanged at 2,300. Both originals are still
partial. The authored reference, four mounted Vulkan tests, and four
focused effect shader controls passed.

### Separating matrix sampling from differences already in the source

The two unchanged originals were replayed again. Flutter's automated
golden binding removes the debug banner's shadow blur but keeps its
ink. The native fixture had instead supplied a blurred shadow and
replaced the banner's complete text style. It now preserves the
default style except for the test font family and removes only the
fixture's shadow blur. Production rendering is unchanged.

On the same branch the corrected fixture reduces visible differences
above one premultiplied 8-bit level from 1,500 to 1,215 for the scale
and from 2,311 to 1,721 for the rotation. The two exact-pixel totals
are now 478,278 and 478,201 out of 480,000. These are better fixture
comparisons, not a change to matrix sampling and not exact matches.

Set `INCULAR_MATRIX_CAPTURE_SOURCE=1` on the replay command to also
capture the unfiltered widget through each renderer. The script
still executes the two unchanged original registrations separately.
The unfiltered source already has 1,354 different samples, including
the header glyph edge rows, the center glyph edge rows, and circle
antialiasing. This separates them from any changes introduced by the
image-filter sampling itself. All four focused wgpu checks passed;
the original capture rows remain partial.

The replay now uses the exact embedded FlutterTest face rather than
the tooling copy of Ahem. The pinned engine's `GetTestFontData`
registers FlutterTest first, and `TestFontManager::onMatchFamily`
selects the first face for an unspecified or unrecognized family.
The unchanged originals do not set a font family. With that input,
477,858 scale pixels and 478,189 rotation pixels match exactly out of
480,000; respectively 1,620 and 1,745 differ by more than one
premultiplied 8-bit level. In the unfiltered capture, 478,585 match
exactly and 1,383 differ by more than one level. The filtered edges
also extend one extra native row at the bottom in each scene. Both
unchanged Flutter registrations and all four focused Vulkan checks
pass; neither full-scene comparison is exact.

The optional replay also feeds the same captured Flutter PNG back to
both renderers as a nearest-sampled bitmap. All 480,000 unfiltered
pixels match, so this control isolates the filter from text and shape
rasterization. At half scale the visible bounds are identical and no
sample differs by more than one premultiplied 8-bit level (479,344
exact). With ten-degree rotation and the same (50, 50) translation,
the bounds agree and 479,236 pixels match exactly. Of the remaining
pixels, 385 differ by more than one level, almost all in alpha. The
bitmap does not reproduce the original display-list crop: it checks
sampling with the same input and bounds, not full-scene equivalence.

### Byte-identical aligned half-scale sampling

An authored pinned probe reduces four 2×2 blocks containing opaque,
transparent and mixed-color pixels. The reference adds the four
premultiplied byte values and truncates their mean. For example,
two opaque blues and two clear pixels give alpha 127, not 128.
The native test compares every pixel, including transparent pixels
around the reduced image.

An even-sized byte surface sampled at exactly 2:1 on both axes with
a mip-aligned origin now uses one four-texel wgpu box instead of copying
the source and rendering a mip level just to sample the same footprint
twice. The shader widens the sum before integer division and keeps
transparent output outside the source. Odd sizes, other ratios,
misaligned origins, rotation, and sRGB targets keep their existing
sampling paths.

The shared-bitmap half-scale replay now matches all 480,000 pixels
(479,344 before); the comparator enforces exact RGBA. Both unchanged
originals still have source-scene differences, including text and
shape rasterization, and remain partial. The rotated shared-bitmap
case is unchanged. This authored comparison adds no registration.

The adjacent magnification test already failed on the parent: its
top-row bilinear expectation omitted the vertical transparent tap.
The fixture now checks all RGBA channels across the whole 8×8 result,
including the transparent borders and unchanged nearest duplication.
The five mounted matrix tests and all 14 effect-sampling tests passed.

### Rotated Medium filters cover the visible quad

The pinned 152×88 solid-blue probe separates geometry from sampling.
Its 10° Medium result is byte-identical to drawing the rotated path
directly in all 30,720 pixels. Low uses a different edge profile:
its alpha at (174,45) is 44 instead of the Medium result's 15.
The old native Medium output used the same reconstruction as Low
and differed in 493 pixels. The native direct quad and Low control
already matched their respective pinned captures exactly.

A rigid subtree rotation at Medium quality now samples the source
through an antialiased convex quad in the existing resample pass.
The quad is intersected with the effect target before the scanline
endpoints are quantized. This matters when an edge extends beyond
the frame: rounding that invisible endpoint first changes the
coverage slope inside the frame. The bounded interior still uses
one hardware bilinear read. Only the rim evaluates the shared
convex coverage, and it clamps the source taps so outside alpha
does not apply that coverage twice. Other qualities, non-rigid
transforms, the backdrop path and the aligned half-scale path are
unchanged. The six mounted Vulkan tests passed; all three authored
frames now match the corresponding pinned captures byte for byte.

With the clipped quad on the full shared bitmap, differences drop
from 764 to five out of 480,000. All five are one channel level
inside the quad, not at the rim. The replay now checks the exact
rim, the coverage bounds, and the interior one-level limit. The
actual mounted original :121 changes from 478,196 to 478,259 exact
pixels; samples differing by more than one visible level fall from
1,726 to 1,676. That source still differs before filtering, and the
native original still extends one extra bottom row. Both original
matrix registrations remain partial.

The clipping unit case retains all eight vertices of a centered
diamond. Shader assembly, convex clip readbacks, all 14 effect
samples, and the strict 480,000-pixel logo golden passed unchanged.

### Separating the two remaining bottom fringes

The two unchanged originals were replayed alongside a new mounted
control: a half-scale blue rectangle with and without a red sibling
above the viewport. The pinned Flutter case and required Vulkan
readback both give alpha [255, 255, 0, 0] across the two solid and
two transparent rows below the blue rectangle. A sibling at a negative
origin alone does not reproduce the original's blue fringe.

In the original half-scale scene, the unfiltered circle paints through
row 583 in both renderers, but only Incular paints nine blue pixels
(x374–382, peak alpha 31) at output row 292. The shared-bitmap scale
still matches all 480,000 pixels. The original rotation's four extra
pixels at row 415 are white, not from the circle. Inverse mapping
puts those samples at source x446–449 near y292, at the right edge
of the center text. In that region the unfiltered native text has
alpha 188 on row 291 where the pinned capture is transparent. The
shared-bitmap rotation has no extra row. These are two distinct
source-scene findings, not a change to filter sampling or proof
of the circle fringe's cause.

All seven focused Vulkan checks passed. The full mounted originals
match 477,860 (half-scale) and 478,259 (rotation) of 480,000 pixels
exactly and both registrations remain partial.

### Bound nearest matrix input to the visible request

The authored pinned `matrix_nearest_remote_ink_test.dart` paints
a bar 32,768 logical pixels past a 20 × 16 capture. Two opposing
nearest translations produce the expected complete visible pixels
at 1× and 2×. Before the fix the native test failed to allocate a
32,788 × 16 texture, even though all the relevant samples fit in
the tiny output.

Nearest matrix sources now inverse-map the output pixel rectangle
before allocating the source, as in the pinned
[matrix input request](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/effects/imagefilters/SkMatrixTransformImageFilter.cpp#L144-L168).
The source keeps pixels that move into view and discards remote
ones; the resampled result tracks the actual source revision so a
same-size new crop cannot reuse stale pixels. Linear and mip
footprints are unchanged. All eight focused Vulkan matrix tests
passed. The authored control adds no original registration credit.

### Half-scale mip input uses the painted extent

The pinned `matrix_half_scale_ink_extent_test.dart` paints an upper
red bar and a separate lower blue bar in a 20 × 16 box. A second
case draws the red bar past the box's right edge. Flutter keeps
that right overflow. In both captures, the lower blue rows
(output y=4 through 7) have alpha `[16, 226, 255, 0]`. Incular
previously produced `[18, 227, 247, 32]`, adding a blue row in
transparent space and dimming the last solid row.

For a half-scale source made of known rectangles, wgpu intersects
its actual ink with the inverse output request plus one input pixel
on each side. The mip grid and result bounds follow that cropped
ink instead of the nominal layout box. The original reference
[matrix input request](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/effects/imagefilters/SkMatrixTransformImageFilter.cpp#L144-L168)
includes this extra sample reach. Richer command streams retain
their existing source bounds. Byte mip levels also truncate the
widened premultiplied sum, rather than rounding the average on
store, as in the pinned
[integer downsampler](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkMipmapHQDownSampler.cpp#L145-L205).
This fixes the red fringe from alpha 27 to 26.

The pinned probe and all nine focused Vulkan tests passed. Both
authored 320-pixel frames match in full RGBA. The actual original
half-scale frame improves from 477,860 to 478,265 exact pixels
out of 480,000, but its extra blue row remains; the original
rotated frame remains at 478,259. No original disposition changed.

### Use the exact pinned rotation coefficients

The replay used to round the angle before evaluating its sine and
cosine. Flutter constructs its Matrix4 in double precision and
then narrows the individual coefficients in
`engine/src/flutter/lib/ui/painting/matrix.cc::ToDlMatrix`.
The native fixtures now supply that same narrowed transform.

On Vulkan, the shared rotated bitmap moves from 479,995 to 479,998
exact pixels out of 480,000. The mounted original reaches 478,261;
its bounds and visible-difference count are unchanged. The two
shared-bitmap differences are still at most one level and inside the
covered image. This is an input-fixture correction, not a new
sampling path or an original registration match.

### Fractional byte samples on the half-scale mip path

The pinned painted-extent probe also moves the overflow rectangle by
±0.25, ±0.5 and ±0.75 pixels. At three fringe pixels the interpolated
premultiplied alpha is half a byte step: 2.5 or 17.5. Flutter stores
3 or 18; the native Vulkan capture previously stored 2 or 17.
Deliberately rounding after interpolation on byte-unorm targets now
matches all six 320-pixel RGBA frames. This does not change mip-level
construction, add texture reads, or quantize floating-point or sRGB
targets. The aligned integer box still truncates its four source bytes.

Both pinned painted-extent tests and all ten focused Vulkan matrix
tests passed. The aligned shared bitmap still matches all 480,000
pixels. The mounted scale original has 478,264 exact pixels and
1,617 visible differences above one premultiplied level; its extra
bottom row remains. The rotated original and shared bitmap have
unchanged results. No original registration changed disposition.

### A rounded source must not add an empty row to the mip grid

The pinned `matrix_half_scale_oval_extent_test.dart` uses circles with
radii 2, 3 and 4, all ending at physical y=14, and a red rectangle
overflowing the top. It checks both a circle and an equivalent solid
rounded rectangle. Every half-scale result is transparent from y=7.
Before the fix, both native drawing paths added blue at y=7; alpha
reached 27. The odd-width input with radius 3 also changed distant
red pixels, for example returning alpha 255 instead of 223.

The same tight-source path used for simple half-scale rectangle groups
now accepts solid rounded rectangles and recognized closed ovals whose
translated bounds align to the active device pixel grid. It uses the
actual source bounds for mip allocation and limits the filtered result
to the transformed occupied extent. Fractional bounds and nontranslation
placements keep the general path. An arbitrary path is not inferred
from its bounding box.

Both native lowering paths now match the complete transparent tail
and the overflow rectangle in all six checks. The circle interior
still paints, and its antialiased fringe is not a byte-exact match.
All eleven focused Vulkan tests passed; the original text-containing
frames and shared bitmap controls have unchanged outcomes.

### Nested hard clips bound the half-scale source

The painted-extent probe also draws oversized blue and red rectangles
through pixel-aligned hard clips, with one nested disjoint branch that
must contribute no ink. Flutter's clipped and explicit-shape frames
match exactly for both red widths. Before the native fix, even a red
pixel away from the blue shape changed from the pinned alpha 233 to
230 when the equivalent rectangular clips were introduced.

The half-scale source scan now intersects the retained hard clips,
then restores their previous bounds when each clip is popped.
It can bound translated rectangular ink exactly, but never treats
the bounding box of a partially clipped oval or transformed contour
as its ink. Fractional and nontranslation clip operations retain the
general path. The four integral control frames compare every RGBA byte;
no original registration changes disposition.

### Text wholly inside the shape hull does not expand the filter input

In the original half-scale scene the header, body, button label and
rotated banner all place their glyph quads inside the combined shape
bounds. Previously the presence of text kept the entire 600-pixel
layout height in the input mip, even though the painted circle ends
at y=584. The result incorrectly colored output row 292.

For a small supported mixed picture, the renderer now checks the
actual atlas glyph quads with a physical-pixel guard. It crops only
when all of them stay inside the shape hull. Reusing the same
retained source also reuses the proof or rejection. Text outside
the shape hull continues to paint, as checked by a separate Flutter
and native control. Clipped text and large glyph collections retain
the ordinary lowering path.

The original half-scale frame now has the same occupied bounds as
Flutter, with no blue on row 292. The replay enforces those bounds.
Exact pixels improve from 478,264 to 478,289 of 480,000; 1,605 still
differ by more than one premultiplied byte level. The rotated original
and shared bitmap results are unchanged. This closes the half-scale
extent difference, not the full-scene raster comparison.
