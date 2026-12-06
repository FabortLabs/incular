# Rotated clips and sibling isolation

Flutter `ab2912035e160d9cad6306df307576da6128ebdb` rendered all five
selected `widgets/clip_test.dart` originals in an isolated copy of the
test package using `flutter test --update-goldens`. The four standalone
images were 300×300; the overlap image was 800×600. These are fresh
reference renders, not a claim that the local pixels matched a downloaded
golden. The target names were ClipRect painting, ClipRect save, overlay,
and antialiasing, ClipRRect painting, ClipOval painting, and ClipPath
painting.

## Rect clip does not leak to the overlay

The counterpart of `widgets/clip_test.dart:409` builds the original
0–100 blue box and the later red 100×100 box at (50,50), rotated
one radian around (100,100). The flattened retained scene draws only
those two boxes, closes the blue clip before the red draw, and keeps
the red pivot fixed. The reference pixels at (50,50) and (100,100)
are solid blue and red, respectively. This verifies paint order and
clip isolation, not native raster edges.

## Rounded corners retain independent axes

The original `widgets/clip_test.dart:439` rotates four different
elliptical corner radii one radian. Before the fix, Incular dropped
every vertical radius. Its retained path included local (3,3) when
the 10×20 top-left ellipse should exclude it. Changing only the
vertical radius on a mounted clip also produced no new geometry.

Incular retains both dimensions through physical and directional corner
resolution. Circular radii still use the existing analytic rounded
clip. Elliptical radii use the normalized quarter-conic path, switch
representations without replacing the layer or its child, and keep
the path identity when only coverage changes. The direction control
checks matching horizontal radii with different vertical radii and
verifies that both axes move to the correct side. The authored pinned
`elliptical_rotated_clip_test.dart` checks actual blue/white raster
samples at the same transform and geometry away from the edge; the
native test checks the retained path against those points.

All 44 focused native clip, hit-test, and layer-reuse tests passed.
These registrations remain partial. This Dot host could not start a
local display to capture an Incular presentation. The wgpu path-clip
lowering still uses stencil coverage for transformed paths, so default
antialiasing and save-layer edges need separate verification and work.

## Rect, oval and beveled path geometry under rotation

Native counterparts now also cover the output structure of
`widgets/clip_test.dart:376,478,511`: the same 100×100 child inside
100 logical pixels of padding and rotated by one radian. Every scene
paints the white background before the clip, then the red and white
fills and the centered black repaint-boundary child inside it, with
one matching clip exit and no decoration border. Sampled world-space
path containment distinguishes the hard-edged rotated square from
its bounding box, preserves the oval's center and cuts off its
corners, and measures the bevel against the specified 20-pixel
cutoff. Rect requests hard-edge coverage; oval and bevel request
antialiasing. All seven transformed clip tests passed. The three
originals remain partial pending native pixel comparison.

## Affine oval antialiasing on wgpu

A rotated `ClipOval` previously became a generic path before GPU
lowering. The backend ignored path coverage and applied a binary
stencil even though the widget requested antialiasing. Ordinary
affine oval clips now retain the primitive and its transform, and
wgpu evaluates its analytic edge in physical pixels. The full
inverse matrix accounts for rotation, nonuniform scale, or shear.
This adds no new framebuffer, draw pass, or storage footprint per
soft clip. The hard-edge, destination-reading and compatibility
fallbacks retain stencil clipping, and this change does not claim
rotated save-layer coverage.

The authored pinned `transformed_oval_coverage_test.dart` uses a
rotated, nonuniformly scaled oval at 1.25×. Flutter produces the
interior/exterior samples [255,255,0], at least 30 partially covered
edge pixels under antialiasing, and no partials under hard coverage.
The native wgpu GL surfaceless readback exercises the shared
production clip shader and exact uniform packing at the same
geometry; the three samples and partial-coverage bound match, and
the result is symmetric about the center within one byte. The
widget fixture proves that the transform reaches the renderer
without changing paint order, and hard stencil geometry still
passes its separate test. All 53 focused checks passed.

This is real GPU edge evidence for the production coverage function,
not a native swap-chain readback or equality with the full rotated
oval golden. Generic path and elliptical rounded-rectangle coverage,
rotated save-layer compositing, and complete golden pixels remain open.

## Linear convex path edge coverage

WGPU previously handled every path clip with a binary stencil, even
for explicit anti-aliasing. Short, single-contour convex polygons now
use bounded analytic half-plane coverage in the existing clip buffer.
A pixel crossing one edge uses the intersection area of a unit pixel
square and the half-plane. When several edges meet a pixel, their
coverages multiply; arbitrarily complex or curved paths, exact hard
edges, and destination-reading groups keep the stencil fallback.
Real Vulkan readback checks the fully covered, half-covered and
excluded pixels on a diagonal in both windings and verifies that
a concave contour still follows the stencil. Adjacent affine oval
coverage passed. This improvement does not yet certify a Flutter
golden or add paired registrations.

For a retained convex path in save-layer mode, the shape now masks
the isolated subtree once at composition. The real Vulkan comparison
draws an opaque red backing and opaque white foreground at the same
pixel: ordinary anti-aliasing shows red and approximately 75% alpha
on the diagonal; save-layer mode is neutral and approximately 50%
alpha. The same fixture checks full coverage and zero coverage next
door. Layer mutation checks verify the retained identity is present
only in save-layer mode and survives geometry changes. Repeated
circuits retain the winding-rule stencil fallback.

## Physical surface backing and save-layer fringes

Pinned `widgets/clip_test.dart:579,587,597,607,676,684,692,702`
registered and ran, but Goldctl explicitly skipped the canonical
golden comparisons. The authored `physical_clip_layer_pixels_test.dart`
and the native Vulkan boundary capture instead compare the same
300×300 fixture: physical rounded rectangle or beveled path, default
or explicit paint clip, white backing child, black 10×10 center, white
padding, and both 0 and 1 radian rotation. All center and outer sample
pixels match exactly. The save-layer variant has fewer red pixels than
ordinary anti-aliasing at both angles, with zero red pixels in the
unrotated case. This does not claim identical antialias coverage for
every pixel or certify the Goldctl originals.

The native baseline had 120 red pixels with either AA mode on the
unrotated rounded model, and 292 with either mode on the rotated path.
The zero-elevation physical backing now fills inside the isolated clip
instead of drawing a separate antialiased silhouette behind it.
Short convex Bézier contours also use the existing per-edge clip path
when the adaptive flattening fits within 64 planes and 1/8 physical
pixel tolerance. A conservative fully covered interior skips per-edge
work; complex geometry retains the stencil path. Positive elevation
still uses the existing approximation to Flutter's ambient/spot shadow
and is not certified by these zero-elevation pixel fixtures.

### Positive elevation and retained editor focus

The authored pinned Flutter probe
`reference-probes/test/physical_shape_elevated_isolation_test.dart` and WGPU
Vulkan readback also cover elevated beveled paths, ovals, and rounded
rectangles. At elevation 8 with a red backing beneath a white child,
ordinary anti-aliasing shows red along fractional edges. An isolated clip
shows no red, leaves the center and distant background white, and still
renders a neutral shadow below the silhouette. A transparent shadow color
leaves that outside region white.

The physical model now casts from its shape, not an intermediate texture
containing its child. The backing of an isolated clip is painted inside
the clip in both physical widget types. A mounted text input keeps the
same focused element through clip and elevation changes, accepts real
text input at each step, and needs no focus request to recover. Verified
with the pinned probe, 13 focused native widget/runtime checks, and two
Vulkan readback tests. The blur kernel remains a WGPU approximation and
the original skipped golden comparisons remain partial.

### PhysicalModel shape changes keep the mounted editor

The pinned authored `physical_model_shape_focus_test.dart` changes a
120×40 antialiased physical model from rounded rectangle to oval and
back, with an active text input. Flutter keeps the same editor state and
render object, maintains primary focus and accepts text without reopening
the keyboard.

Before the Incular fix the first shape change replaced the editor
element even when it could restore focus through the same FocusNode.
Both shapes now use the same retained clip node and the compositor
switches between its analytic rounded-rect and oval geometries in place.
Both the Incular element and render IDs stay the same and the original
editor accepts input on each transition. The default model still
leaves hit testing rectangular. Explicit custom path clippers preserve
oval or rounded-rectangle contours rather than clipping their bounds.

The pinned authored probe, both focused editor scenarios, the adjacent
physical and clip tests, and actual Vulkan-backed pixel checks passed.
This extra authored regression does not add an upstream registration.

## Complete original wgpu captures

The exact five original Flutter fixtures were copied unchanged to an
isolated package and rendered locally. Their mounted Incular twins
were captured offscreen with the production wgpu GL renderer. Both
copies preserve the original repaint boundaries, backdrop colors,
transforms, padding, corner radii, paint order, and viewport sizes.
The overlay stays blue at (50,50), red at (100,100) and (102,100),
and transparent far away. The four standalone scenes place opaque
black at the center and opaque white in the far corner.

| Fixture | Identical RGBA pixels | Visible errors over one byte | Max alpha difference |
| --- | ---: | ---: | ---: |
| ClipRectOverlay | 479,514 / 480,000 | 455 | 35 |
| ClipRect | 89,723 / 90,000 | 230 | 0 |
| ClipRRect | 89,552 / 90,000 | 415 | 0 |
| ClipOval | 89,641 / 90,000 | 320 | 0 |
| ClipPath | 89,617 / 90,000 | 288 | 0 |

All five are now fully compared **mismatches**, not matches. Overlay
differences are confined to the rotated rectangle and not the
100-pixel blue clip boundary elsewhere. The other captures also
retain edge differences, rather than a whole lost draw. The comparison
uses premultiplied channel differences as a second metric so that
transparent RGB does not count as a visible border. No downloaded
Skia Gold screenshots were used.

`replay-original-clip-goldens-linux.sh` regenerates both captures,
and `compare-original-clip-pixels.py` can require any selected scene
to match every RGBA byte when the remaining edge work is complete.

### Affine solid rectangle coverage

Unmasked affine rectangles now integrate the inverse image of a
device pixel, instead of linearly interpolating a tessellated path
fringe. Fully inside and outside pixels are fast paths. Single-edge
pixels use the analytical projection integral, while pixels touching
two edges clip a small convex polygon and compute its area. The
shader grows the raster quad using the actual inverse footprint.
Explicit hard edges, unsuitable transforms, and stencil-clipped
subtrees retain their previous paths.

The required production GL readback compares rotation, shear with
reflection, and a small downscaled rectangle against an independent
CPU polygon integral, within one alpha byte across all 9,408 pixels.
Zero-width and zero-height transforms still draw nothing. The same
target run passed eight affine, clip, alpha, and projected-layer
controls, and the five original full captures reran.

The rotated overlay's worst alpha difference fell from 35 to 28,
and its total visible byte error from 5,054 to 4,254. One more
visible pixel crosses the one-byte threshold (455 to 456); exact
counts do not improve. The oval and beveled-path totals decreased
from 3,389 to 3,343 and from 1,651 to 1,495, respectively. The
stencil-backed ClipRect and ClipRRect images are byte-for-byte
unchanged relative to Incular's previous captures.

This improves coverage without asserting byte equality with the
pinned reference's [fixed-point scanline rasterizer](https://raw.githubusercontent.com/google/skia/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkScan_AAAPath.cpp).
All five original goldens remain compared mismatches.

### Elliptical rounded clips retain their antialias fringe

The original rotated `ClipRRect painting` uses independent x/y
radii. Incular preserved the contour at layout and hit test but
passed an untyped curve to the renderer, which fell back to a hard
stencil. The rounded-rectangle path now retains its four normalized
corner pairs and local placement beside the unchanged Bézier
geometry. This form survives path transforms; arbitrary paths and
boolean combinations are not inferred from their bounds.

Ordinary `AntiAlias` uses a bounded WGPU soft clip. It maps the device
pixel to local space and the ellipse's boundary normal back to
physical pixels, so asymmetric corners survive a reflection, shear,
and fractional device scale. It uses two existing clip records,
without a separate texture or render pass. Hard-edge clips,
destination-dependent effects, and clips requesting a save layer
keep their prior handling. Tangent coverage is an approximation,
not a reimplementation of Skia's per-scanline rules.

A required production GL readback checks every pixel of a 100×75
fixture against independent 32×32 ellipse supersampling, including
faint fringe, opaque interior, and empty exterior. It also verifies
that baked and recorded transforms agree exactly, a hard edge
retains binary alpha, and a later sibling is unaffected. The
companion geometry test checks normalized radii, affine composition,
and that a path with a hole has no rounded-rectangle hint.

For the unchanged original `ClipRRect painting` capture, the total
visible byte error dropped from 7,210 to 1,866, the peak color
difference from 64 to 29, and pixels differing by more than one
visible byte from 415 to 333. 89,557 of 90,000 pixels now match
exactly. The other four originals are byte-for-byte unchanged from
the previous Incular capture. All five remain compared mismatches.

### A hard affine stencil does not change surviving fill coverage

A rotated solid rectangle previously fell back to a path fringe whenever
a stencil was live. Even pixels admitted by the hard clip could lose the
rectangle's analytic fractional coverage. The solid fill now integrates
the inverse device pixel the same way under a hard stencil as outside
one. Stencil containment itself stays binary.

A production GL readback first reproduced the old error, including a
stencil-admitted pixel drawn at alpha 255 when the CPU polygon integral
was 253. The updated test checks the complete 56×56 readback against an
independent polygon-area integral and hard-clip pixel-center decision
within one alpha byte. It includes admitted fractional edges and
nonempty fill pixels rejected by the clip. Eight focused affine,
convex, elliptical and hard-clip controls passed.

In the original `ClipRect painting` capture, visible error fell from
1,762 to 1,514 byte levels (14%), while pixels over one visible byte
fell from 230 to 210. Exact pixels went from 89,723 to 89,718 out of
90,000. The other four full captures are byte-for-byte unchanged on
the Incular side. All five upstream goldens remain compared mismatches.

### Original 300×300 physical clip goldens

The eight unchanged `widgets/clip_test.dart` originals were rerun locally
with a comparator, after regenerating the named PNGs from the pinned
Flutter checkout. This avoids the earlier Goldctl skip and keeps the
authored zero-rotation controls separate. The original frames use one
radian of rotation, a red zero-elevation backing, a white child, and a
10×10 black center. All eight original replay tests passed.

The [original PNGs](reference-probes/fixtures/physical-clips/) are
compared pixel by pixel with the corresponding Vulkan renders:

| Shape | Clip | Differing pixels (of 90,000) | Max channel delta | Absolute channel sum | Red fringe pixels Flutter / WGPU |
| --- | --- | ---: | ---: | ---: | ---: |
| Rounded model | Default | 370 | 28 | 6,455 | 338 / 324 |
| Rounded model | Hard edge | 410 | 109 | 11,203 | 386 / 376 |
| Rounded model | Anti-alias | 488 | 68 | 15,673 | 431 / 432 |
| Rounded model | Save layer | 334 | 60 | 11,365 | 307 / 176 |
| Beveled shape | Default | 329 | 29 | 5,013 | 306 / 276 |
| Beveled shape | Hard edge | 374 | 120 | 6,999 | 347 / 320 |
| Beveled shape | Anti-alias | 440 | 32 | 5,973 | 426 / 396 |
| Beveled shape | Save layer | 323 | 64 | 9,803 | 301 / 156 |

Of 720,000 compared pixels, 716,932 are exact. The remaining differences
stay within 0.73 device pixels of the rotated square edges or the physical
outline. Exactly 40 differing samples in each frame are on the black
center's edge; all other changes are on the physical surface. The save
layer reduces red bleed in both implementations but not to the same
pixel count. These are eight paired raster mismatches, not accepted
canonical golden matches. The native regression rejects any new
differences in solid regions and bounds each mode's remaining edge
difference. Both focused Vulkan tests passed, including elevated
isolated shadow controls.

### Replay after exact affine fills and stencil admission

The five unchanged pinned Flutter fixtures passed again. Required production
wgpu Vulkan renders were compared before and after the affine fill and
rectangular-stencil correction, using the same pinned PNGs:

| Fixture | Pixels differing by more than one premultiplied channel byte | Total visible byte error |
| --- | ---: | ---: |
| Overlay | 470 → 456 | 6,036 → 4,254 |
| ClipRect | 262 → 216 | 1,904 → 1,515 |
| ClipRRect | 305 → 336 | 1,698 → 1,863 |
| ClipOval | 317 → 324 | 3,309 → 3,349 |
| ClipPath | 267 → 289 | 1,475 → 1,485 |

The new path is more accurate for the original rotated square and rectangular
clip. The other fixtures' underlying transformed fills changed as well, and
their exact original comparisons did not improve. The rotated overlay's maximum
alpha delta fell from 33 to 28. The fixtures still verify unchanged
dimensions, clip order, expected solid colors, and the clear far corner. The independent mathematical affine test passes with both wgpu
Vulkan and wgpu GL, including hard-clip admission at 1× and 2× DPR. The
five original images are still compared mismatches on both backends.

### Current required Vulkan rerun

The five original scene captures reproduce the latest visible mismatch
and error totals exactly. No new solid-region difference was observed.
The original physical clip test, however, no longer meets all its
historical per-mode edge budgets. The test now reports every exceeded
mode together rather than stopping after the first; neither the
one-pixel edge check nor any numeric allowance was relaxed.

| Beveled shape mode | Changed pixels | Changed by more than one channel level | Peak channel difference | Total absolute channel error |
| --- | ---: | ---: | ---: | ---: |
| Default | 349 | 292 | 27 | 4,745 |
| Hard edge | 403 | 340 | 120 | 7,595 |
| Anti-alias | 454 | 374 | 32 | 6,259 |
| Save layer | 329 | 280 | 64 | 10,343 |

The four rounded physical modes still meet their old bounds. The
elevated save-layer control independently passes with the backing
masked once and a nonempty shadow. The beveled differences all remain
in the pre-existing edge region, but this does not establish exact
parity. In particular, the default mode has fewer accumulated channel
differences than the older recorded comparison while differing at more
pixels. Do not count that as a successful regression test or loosen
its bounds without isolating the coverage change.

#### Isolating the affine sampling change

A local Vulkan experiment varied only how the square-fill shader gets
the sample center and its pixel footprint. It left the clip shaders,
geometry, and historical edge checks intact. Keeping the exact device
pixel center but using interpolated derivatives still exceeded all
four beveled budgets. Using the raster-interpolated center with the
exact inverse footprint passed those budgets; restoring both old
interpolated inputs reproduced the older metrics. The main difference
therefore comes from where the rectangular fill samples, rather than
how it computes the area around that sample or from a changed bevel
boundary.

Neither experimental shader was kept. The exact device center fixes
earlier triangle-edge sampling artifacts and remains the production
path. The results point to investigating the reference's sampling
phase, not weakening edge budgets or introducing a shape-specific
offset. These tests use the same required wgpu Vulkan renderer as the
replay above.
After restoring production, all three focused rectangle and oval
coverage controls passed. The original beveled edge budgets remain
open.

### Opaque Canvas rectangles use the same scan as their path

A pinned transparent-surface probe draws the same red 100 px square
as a rectangle and as an explicit four-point path. Flutter's complete
RGBA output agrees across the original one-radian angle, a subpixel
translation, a reversed angle and a shallower angle. WGPU's convex
path already reproduced every pixel of those four captures; the
continuous-area rectangle differed by 347–456 visible pixels.

Eligible opaque `Canvas.draw_rect` fills now use that existing
convex scan under an affine transform. The rectangle is supplied as
four device-space points; no temporary path mesh is constructed.
Adjacent convex fills with the same clip and mesh remain batched in
painter order. Axis-aligned, translucent, and ineligible contours
retain their existing paths.

An experiment applying this more broadly to retained widget rectangles
made the original overlay byte-exact and improved the other standalone
captures. It also pushed additional physical-surface edge measurements
outside their old budgets. That broader change was not adopted.
The retained widget rectangle path is unchanged, and the five original
captures are byte-for-byte identical to the previous production
captures. This is a scoped Canvas parity fix, with no additional
upstream registration credit or revised bevel budget.

The native regression checks all 294,912 RGBA pixels for the two APIs
across the four pinned scenes. It passes on required wgpu Vulkan and
GL, as does the adjacent-draw check: three overlapping fills occupy
one indexed draw without changing which color is on top. The original
continuous-area renderer control still passes independently.

### Isolating the backing, child and clip

The new hard-stencil control renders both Canvas rectangle routes with
a transformed clip. Their full RGBA frames are identical. Away from
binary clip ties, every admitted pixel equals the unmasked pinned
Flutter fixture, including fractional fill coverage, and rejected
pixels are transparent. This tests the Canvas route, not equality with
Flutter's binary path clip at the bevel boundary.

The physical scene was then split into a red eight-vertex bevel alone,
a white rectangular child alone, and both draws over white. The
Flutter probe follows the ordering in `RenderPhysicalShape.paint`: the
red bevel is painted before clipping, except in saved mode where a
solid backing is painted inside the isolated layer. The corresponding
Vulkan probe renders the child with either the retained rectangle or
the existing Canvas contour scan. On the opaque composite, absolute
channel error over the full 192 × 192 cropped frame was:

| Mode | Retained child | Canvas-scan child |
| --- | ---: | ---: |
| None | 3,740 | 3,520 |
| Hard edge | 6,590 | 8,032 |
| Anti-alias | 5,254 | 5,416 |
| Save layer | 3,114 | 5,020 |

The unclipped Canvas-scan child matches Flutter exactly on transparent
pixels, but the red bevel alone already differs at 422 pixels before
the clip is applied (3,529 total alpha levels of error). In saved mode
the uniformly painted red backing measures the clip in isolation:
its alpha differs by 3,047 total levels. The white child therefore
cannot account for the remaining differences on its own. These are
isolated measurements without the original fixture's inner repaint
boundary, not replacement budgets or original-case promotions.

To repeat this component comparison, use a writable output directory
shared by the two serial probes, set
`INCULAR_BEVEL_COMPONENT_CAPTURE` to its absolute path, run
`run-reference-linux.sh probe rotated_bevel_coverage_components_test.dart`
against the pinned reference, run the
`flutter350_rotated_bevel_coverage_components` target with required
wgpu Vulkan, then run
`python3 audits/flutter-3.50.0-parity/compare-rotated-bevel-components.py "$INCULAR_BEVEL_COMPONENT_CAPTURE"`.

#### Hard clips can change alpha inside the admitted region

The pinned engine paints fully opaque masks for the hard bevel, a
larger enclosing bevel, and an axis-aligned device scissor. Applying
these masks to the rotated square reveals 115 and 121 changes to
*admitted* alpha with the intersecting bevel and scissor respectively.
The enclosing bevel changes none; in all cases rejected pixels remain
transparent. Therefore a hard clip is not always equivalent to masking
an already scan-converted child, even away from the clip edge.

The scissor control clips the square's contour at device x = 98 before
rounding the newly shortened edges. WGPU's preclipped polygon matches
all 36,864 pinned pixels; scissoring the original contour differed on
121 interior pixels. Eligible opaque rectangle and explicit-path draws
now use that geometry clipping automatically for exact device-pixel
rectangular scissors. The hardware scissor remains active and the
process shares the polygon intersection already used by matrix filters.
The conservative bounds of stencil and soft clips do not qualify, and
the compact solid-fill path retains its previous fallback whenever the
clipped polygon needs more than four vertices. The original physical
bevels remain open.

#### Small straight bevel clips use the quantized edge scan

For a validated convex contour with five through eight straight
segments, Vulkan and GL now evaluate the analytic clip with the
existing fixed-phase edge scan instead of multiplying independent
half-plane areas. The renderer stores one record per edge in the
existing soft-clip buffer, uses a conservative interior fast path,
and allocates no extra offscreen mask. Curved, larger, collapsed,
and otherwise ineligible shapes retain their established paths.
A saved layer still applies its clip once to the composed contents.

The isolated saved backing now matches 36,860 of 36,864 reference
pixels. The four remaining alpha differences are individually
guarded in the regression; exact improvement at any of the four
locations is allowed. For the original full standalone ClipPath
capture, differences dropped from 387 to 240 pixels and total
channel error from 3,305 to 1,727. The other four original clip
captures were byte-for-byte unchanged. The original ClipPath remains
paired-mismatch, not an exact match.

In the physical widget suite, original beveled anti-alias now passes
its existing edge budget (416 changed pixels, peak 35, sum 6,025).
Saved bevel is closer in total error (10,157 vs. 10,343), but still
exceeds its 10,100 limit. Default and hard-edge remain exactly at the
previous values and still exceed their budgets; all four rounded
modes and the elevated physical control retain their previous result.
No original-case disposition was promoted and no original budget was
changed.

#### Continuing one straight edge through the current row

The pinned [convex strip walker][pinned-bevel-strip] can continue the
preceding straight edge to the next integer row at a sufficiently
gentle join. The implementation applies that rule to an isolated join
on the wide bevel route; simultaneous changes, extrema, and the
existing compact and matrix-filter routes retain their prior scan.
The isolated backing is now drawn with the same scan as the saved
clip, using an aligned cover quad and no path mesh or additional
mask pass.

Both wgpu Vulkan and GL match all 36,864 pixels of the pinned red
backing alone and the saved bevel mask, with no per-pixel exceptions.
In the original complete physical widget captures, default, hard-edge,
and ordinary anti-alias bevels now meet their unchanged budgets:
301/23/3,241, 188/120/2,985, and 217/23/1,863 respectively (changed
pixels / peak channel difference / total absolute channel error).
The saved-layer composite still fails at 336/64/10,157, so the complete
physical test is not green. All four rounded measurements and the
elevated-shadow control are unchanged. The standalone ClipPath capture
has 239 changed pixels, down from 240; the four other original clip
captures are byte-for-byte unchanged. No paired-mismatch was promoted.

[pinned-bevel-strip]: https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkScan_AAAPath.cpp#L923-L1022

#### The saved path backing is a solid field, not a hard-edged shape

The isolated clip mask was already exact, but the complete saved
bevel still exceeded its budget. In a Vulkan capture, 147 pixel
centers just outside the rotated child square accounted for 8,172
of the remaining 10,157 channel levels. The reference can show red
there: `RenderPhysicalShape.paint` paints a solid field inside the
saved clip, not a second hard rectangle that ends at the local box.

The retained saved path now records a backing field. Its local
bounds identify the clip geometry for culling. WGPU paints an
outward-aligned device-space cover around those bounds; the path
clip alone controls the final coverage. The child still paints on top
within the same isolation group. This adds no offscreen pass and
does not change ordinary hard rectangles or the rounded model's
backing path.

The saved bevel is down to 272 changed pixels, a peak delta of 23,
and 2,319 total channel levels (previously 336 / 64 / 10,157).
The original physical controls pass all eight historical coverage
budgets without changing any allowance; the four rounded comparisons
and the elevated shadow control keep their previous results. The
isolated bevel backing and mask still match Flutter exactly. The
full physical captures still differ at some edges, so the original
paired-mismatch dispositions are unchanged.

A separate native Vulkan and GL control compares the bounded backing
to a solid field under both an isolated beveled path and an enclosing
hard scissor. It checks all pixels at 1×, 1.25× and 2×, with
different rotations and fractional translations. The frames match
and pixels to the right of the outer scissor stay transparent. This
tests the backing construction independently of remaining Flutter
versus WGPU edge differences at those device scales.

## A small simple concave path retains antialiased coverage

Previously the concavity alone sent both ordinary AA and saved-layer
clips through a hard stencil. A verified simple contour of at most
eight straight edges now uses the shared soft-clip buffer. The
fragment integrates the signed area between the pixel boundary and
each crossing; subtracting the left crossings leaves the interior,
including partially covered pixels around the notch. A saved layer
applies the result once to the composed contents. This requires
no mask texture, and the existing hard stencil is unchanged for
hard coverage, crossings, repeated vertices, unsupported curves or
larger contours. The restriction on destination-reading draws in an
ordinary soft clip is unchanged.

The pinned `concave_clip_coverage_test.dart` and the native counterpart
draw red, then white. They both leave the notch transparent, distinguish
binary coverage from ordinary AA, and show a white-only fractional
edge after isolation. At the tested half-square edge, Flutter reports
straight RGBA `[255,175,175,202]` without isolation and
`[255,255,255,139]` with isolation; WGPU reports
`[255,170,170,192]` and `[255,255,255,128]`, respectively.
The mode behavior now agrees, but the exact fractional raster values
do not. Native readback also compares the full rotated, fractional
contour against an independent clipped-polygon area calculation under
both fill rules. These are authored comparisons, not original
registration credit.

#### Two disjoint or nested straight contours

The same bounded scan also handles two contours sharing a total of
eight edges. For a nested pair, parity always toggles the inside
state under even-odd; under nonzero a same-winding inner boundary is
redundant and a reversed one cuts a hole. The order of the recorded
contours does not affect the result. Disjoint contours contribute
only their respective areas, even if both reach the same device
pixel. Crossing or touching contours still fall back to the winding
stencil, and geometry is validated at the precision uploaded to
the shader.

In both engines the tiny fractional-hole fixture has identical
solid interior and exterior controls under both fill rules, either
inner winding and either contour order. The tested hole fringe is
alpha 63 in pinned Flutter and 64 in WGPU; there is no claim of exact
alpha parity. Ordinary and saved native captures agree when drawing
one color. The overlap control still distinguishes a filled nonzero
intersection from an even-odd hole. No extra mask texture is used,
and there is no change to the original registration count.

#### Overlapping device-aligned rectangles

Two intersecting straight contours can also stay antialiased when both
are rectangles aligned to the device axes. The shader computes the
coverage of each rectangle and subtracts the overlap once for a union,
or twice for the symmetric difference. The latter applies to even-odd
or oppositely wound nonzero contours. This is one clip-buffer record,
with no raster mask or per-pixel edge loop. Rotated overlapping pairs
and other intersecting polygons keep the winding stencil.

The overlay fixture preserves the entire solid union for nonzero
and the transparent overlap under even-odd. At the boundary of that
hole, pinned Flutter produces alpha 63 and WGPU 64; the outer edge
matches at alpha 191. Native checks also reverse the inner winding
under both rules and exercise the saved layer. No original-case
disposition changed.

#### Device-axis row quantization in overlapping rectangle pairs

The previous geometric coverage left one-channel rounding differences
and could also give fractional coverage to a row the reference snaps
out. In the overlapping rectangle branch, X is now fixed at 1/256
of a device pixel and Y snaps to the nearest quarter of a pixel, as in
the pinned [straight-edge setup][pinned-rect-edge]. Fractional rows
resolve their actual union or symmetric-difference intervals, then
[accumulate quarter/half-row contributions][pinned-rect-row] and apply
the pinned [run-mask endpoint rule][pinned-rect-snap]. Integral, fully covered pixels
retain the cheap truth-table path. There is still no additional mask
texture or layer.

The retained wgpu replay checks all 324 alpha samples in each of 20
pinned frames, under both ordinary antialiasing and a saved layer.
It includes compound corners, sub-sixteenth X phases, negative
origin and overdraw outside the capture, thin overlaps, and collapsed
rows. The axis-aligned overlap sample previously measured at native
64 is now exactly 63. This change is scoped to overlapping
device-aligned rectangles; nonintersecting contour pairs and
nonrectangular paths retain the distinct results documented above.

The fixture can be regenerated by setting
`INCULAR_RECT_SWEEP_OUTPUT` to a writable directory when running
`run-reference-linux.sh probe paired_rect_clip_phase_test.dart` with
the pinned engine. Concatenate the alpha files in the order listed
by the generated `cases.txt` manifest.

[pinned-rect-edge]: https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkAnalyticEdge.cpp#L151-L192
[pinned-rect-row]: https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkScan_AAAPath.cpp#L1354-L1484


The same exact row scan now handles validated nested, disjoint and
touching device-aligned rectangle pairs. Choosing the rectangle
path before testing for generic segment intersections saves that
validation for genuinely nonrectangular contours. An independent
compound fixture covers an enclosing contour ahead of or behind the
hole, one shared edge with different endpoints, and disjoint edges
that contribute to the same device pixel. The two separate 1/4-width
strips in that last pixel contribute 126 combined, not a rounded
half-width value of 128. The nested hole edge now matches at alpha 63.

The expanded fixture compares all 36 frames under both ordinary and
saved antialiasing. Nonrectangular and rotated compound contours do
not use this rectangle-only branch.

[pinned-rect-snap]: https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkScan_AAAPath.cpp#L309-L317

#### Fixed-point scan for a single simple concave contour

For bounded straight concave contours inside their ancestor clip
and viewport, the reference's fixed-point slopes and reciprocal
rounding now determine coverage. A nearly diagonal edge can straddle
two columns even when its analytic area is exactly half the cell.
Handling those columns separately reproduces the measured alpha 139
that the plain area integral rendered as 128. An impending change in
crossing order also splits a row, avoiding a different result at a
fractional notch or tip. The solid and empty interior fast path does
not sort partial-edge intervals.

The pinned five-phase fixture includes horizontal-only, diagonal,
asymmetric, subpixel and rotated concavities. Ordinary and saved
clip readbacks match all pinned alpha values. The two-draw reference
sample now matches [255,175,175,202] without isolation and
[255,255,255,139] after it. The compound-polygon area regression
continues to check the geometric fallback; endpoint cropping,
complex/unstable geometry and unsupported compound scans do not
silently use the fixed single-contour branch.

To regenerate the fixture, run the pinned
`concave_clip_phase_test.dart` probe with
`INCULAR_CONCAVE_PHASE_OUTPUT` set and concatenate the five
`flutter.N.clip.alpha` files in ascending N. For those cases,
the reference ordinary and saved masks are identical. No original
registration is promoted for this authored probe.

#### Fixed-point scan for two separate or nested polygons

The same bounded scan now preserves signed winding for two small
straight contours whose boundaries do not meet. Under nonzero fill,
a same-winding inner contour leaves the interior filled, but its
endpoints can still divide a fractional scan row and change alpha
on the outer contour. Even-odd fill and opposite winding create
the expected hole. A fully covered or empty cell uses winding
without sorting; only partial scan rows assemble spans. No mask
texture or additional render pass is allocated.

The pinned fixture records twelve 18 × 18 alpha masks: two nested
polygon arrangements and one disjoint pair, both rules and both
windings of the second contour. The Flutter probe independently
checks that an isolated layer yields the same mask. Native Vulkan
and GL match all 3,888 alpha bytes in each clip mode. Raw and snapped
boundaries are validated separately, so a small gap that collapses
during quantization retains the prior geometric fallback. Intersecting
nonrectangular contours still use the existing stencil path.

To regenerate, set `INCULAR_CONCAVE_PHASE_OUTPUT` to a writable
directory and run `run-reference-linux.sh probe compound_clip_phase_test.dart`;
copy the generated `phases.alpha` to `reference-probes/fixtures/compound-clip/`.
These are authored comparisons and do not change the original test ledger.

#### Small overlapping straight contours

Two small polygons that cross transversely can also retain ordinary
and saved antialiasing. The fill rule still decides whether their
overlap is solid or a hole. The bounded scan reserves at most one
compact record per device row, with a 64-row limit; it does not
allocate an alpha texture or an additional pass. The shape must fit
inside its target and any hard ancestor clip. Touching or coincident
edges, self intersections, curves, long crossing shapes and cropped
crossing shapes keep the previous stencil path.

The scan walker [advances each edge incrementally][pinned-line-advance].
Computing an edge from its initial position and the total height is
not numerically identical: advancing three quarter steps can drop
more low bits. The row record carries the cumulative quarter and half
advances, and the GPU uses those counts to reproduce the effective
crossings before evaluating the alpha. A newly inserted edge may also
look ahead to a not-yet-active edge when arrivals straddle the old
active list; this can subdivide an entire row even at a distant tip.
The pinned reference shows that omitting this step changes alpha 25
to 22 at the tip in the fourth fixture.

The four pinned overlap layouts include a triangle crossing a
quadrilateral, two crossing quadrilaterals, and two concave
crossings. At 18 × 18 with two rules and both windings of the second
contour, all 5,184 alpha bytes match in each coverage mode on Vulkan
and GL. Independent pinned readbacks confirm that drawing a single
white field through ordinary and saved clips produces the same mask.
Existing crop, rectangle, single-contour, and physical-shape checks
retain their own assertions. The original registration tally is
unchanged.

The same `compound_clip_phase_test.dart` reference probe regenerates
the original `phases.alpha` and the new `overlap.alpha` together.

[pinned-line-advance]: https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkAnalyticEdge.h#L56-L73

## Affine oval save-layer isolation

A retained oval now keeps its geometry and placement in all coverage modes
instead of degrading a rotated hard or saved clip to a generic path.
For `antiAliasWithSaveLayer`, wgpu renders the children together before applying
the oval mask once. With ordinary `antiAlias`, it applies the mask to each
draw, so red behind white can remain visible at partially covered pixels.
For an affine saved clip, the cached backing depends on the transform as well
as the layer generation: equal-size rotations can contain different pixels.

The authored `rotated_oval_saved_coverage_test.dart` probe checks both modes
against Flutter 3.50.0 at 0.63, −0.63, and 1 radian. The mounted Incular readback
compares the entire saved image to the same oval with one covered white draw
and separately requires a red fringe in the ordinary two-draw case.
The retained-widget test checks that the oval primitive reaches the renderer
and that only the saved mode owns an isolation layer. This verifies how
coverage is applied, not identical antialiased edge alpha across renderers.
The original rotated `ClipOval` golden remains a paired mismatch.

The same isolation now works when a Canvas records the oval directly rather
than through a retained widget. The direct Canvas regression initially
differed at the antialiased boundary even with no rotation. The fix gives the
clip a frame-local offscreen target, using the same lifetime as Canvas
`saveLayer`. At rest and at opposite rotations the full saved readback
matches one covered white draw, and a sibling drawn after `restore` is
unclipped. This is the Canvas equivalent of the pinned reference's explicit
clip followed by `saveLayer` and adds no registration-site credit.

## Saved rounded rectangles drawn on Canvas

The authored `canvas_rounded_saved_coverage_test.dart` probe uses
four different corner radii, a fractional translation, and uniform
scales of 1× and 1.5×. In pinned Flutter, clipping a composited red
then white subtree produces the same coverage as clipping only one
white draw. Clipping each draw separately leaves a red fringe.

The native baseline incorrectly produced a hard edge without the
retained widget's isolation identity. wgpu now allocates a frame-local
source for directly recorded rounded clips and scales each corner in the
same device space as the clip bounds. At both scales it matches its
one-draw control over every pixel on Vulkan and GL. Rotated or skewed
rounded rectangles and exact cross-renderer antialiasing alpha are
outside this comparison. No upstream registration is added.

## Saved polygons drawn on Canvas

The authored `canvas_polygon_saved_coverage_test.dart` probe checks
an irregular convex polygon under translation and under a 0.48-radian
rotation. In both pinned Flutter scenes, a clip followed by
`saveLayer` matches the coverage of one white draw, while separately
clipping red and white leaves red at antialiased pixels.

Direct Canvas paths now receive a frame-local isolation target when the
wgpu planner supports their analytic coverage. The saved target retains a
one-device-pixel source guard around the polygon. Using only its
mathematical bounds discarded a partial mask sample at (75, 55) even
after isolation was enabled. Both native backends now match the complete
one-draw control at both placements. These checks do not imply identical
cross-renderer AA alpha or cover curves that still use the stencil
fallback. No upstream registration is added.

## Hard affine ovals that cross a viewport or parent clip

Five more pinned fixtures rotate, shear, or reflect an oval across a
viewport edge or integer parent rectangle. Flutter's Path and RRect
references have the same binary spans. Before the fix, Vulkan's
stencil fallback differed by up to 11 pixels per frame. The two
reflected-parent captures matched but still tessellated the clip.

The bounded scan now splits transformed quadratic spans at vertical
then horizontal extrema before trimming, following the
[pinned edge clipper](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkEdgeClipper.cpp#L208-L225).
The winding still decides which side owns a span after reflection.
This only changes clipping at a known integer rectangle; the contained
path does not perform the extra horizontal subdivision. Soft parents
and crops within isolated targets retain the existing fallback.

The 12 added native frames match Flutter pixel for pixel on both
Vulkan and GL and do not tessellate the oval. The 11 contained affine
frames continue to match. These are authored cases, so the original
registration tally is unchanged.

For axis-aligned reflections, the canonical device rectangle also
handles integer clipping. The pinned trim probe now checks all four
axis signs at each of seven cuts, including the nested parent and
fully excluded shape. The reflected Path and RRect outputs retain
their corresponding unreflected scanlines. The native test positions
the same integer parent clip in device space and verifies the four
signs at both 1× and 2× canvas scales. The previous code fell back to
stencil for a mirrored cutoff. Removing the sign restriction adds
114 exact frames on Vulkan and GL, for 246 axis-aligned frames, with
no tessellation or stencil use. This does not add original sites.

### A hard oval inside a fractional antialiased rectangle

The pinned authored `hard_oval_soft_parent_test.dart` checks all
9,216 pixels: the hard oval's binary mask retains the exact alpha of the
fractional rectangular parent wherever it covers that pixel. The
[pinned raster clip](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkRasterClip.cpp#L171-L192)
uses the current mask bounds when forming the new hard region.

Native previously drew one extra opaque green pixel at (55, 27)
because it fell back to stencil. A single rectangular soft parent on
the quarter-device-pixel grid now supplies its actual integer mask bounds
instead of the padded shader scissor. The new hard oval remains linked
to the parent's soft coverage. The complete Path and oval frames
match the pinned alpha fixture on Vulkan and GL without new tessellation.
An off-grid rectangle still uses the old fallback. Nested soft shapes,
unknown ancestor bounds, and isolated targets are outside this check.

## Nearly pixel-aligned rectangular clips

The authored `near_integral_rect_clip_test.dart` checks the actual
Flutter pixels for `clipRect` and zero-radius `clipRRect`. With a hard
parent, offsets −0.125, −0.0625 and +0.0625 physical pixels produce the
same binary mask as an integer clip. At +0.125 the edge is fractional.
With a soft parent the +0.0625 edge is fractional too, and a thin
near-aligned rectangle may snap to an empty region.

wgpu now applies the same
[pinned half-open test](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkRasterClip.cpp#L129-L164)
before recording a binary scissor, only when all four edges qualify and
the receiving clip is known to be hard. The native baseline drew a stray
fractional column at the −0.125 case. The full binary masks, empty clip,
and soft-edge controls pass on Vulkan and GL at both 1× and 2× canvas
scales. Other rounded corners and unknown parent coverage keep their
existing behavior. No original registration is added.

The mounted `ClipRect` control then moves a custom clip edge from
4.0625 to 4.125 and back. Both engines keep the same child while the
sample switches opaque, fractional, opaque. On Vulkan and GL the
whole final frame also returns exactly to the first native frame.

## A separate backdrop filter must not harden a rectangle clip

The authored Flutter fixture mounts two panels: a fractional left
rectangle clip, and a blur over a small red swatch on the right. The
right panel really spreads some red, but adding it leaves the entire
left mask unchanged. Before the fix, Incular treated any backdrop in a
display list as an instruction to harden all rectangular AA clips.
At the left panel's top edge, alpha 96, 128 and 32 became binary.

The renderer now determines whether an ordinary rounded-rectangle clip
actually encloses a destination-reading operation. The additional pass
runs only on display lists with such operations. It marks nested
ancestors once each, rather than rescanning child ranges; surrounding
siblings keep their original anti-aliasing. The Vulkan and GL controls
compare the whole left panel byte for byte, and the unit check verifies
nesting for a destination blend. The existing fallback for effects
actually inside a clip is unchanged. This adds no original registration.

### A source-over backdrop inside the fractional clip

A second pinned widget probe fills the backdrop with white over black
using a source color filter. It compares all 256 pixels with a plain
white child painted under the same ClipRect. Both runs preserve a
fractional edge. Native previously hardened the filter's edge at (2, 2).

A supported source-over backdrop already uses the normal compositor,
which weights both the premultiplied color and alpha by the soft clip.
It no longer requests the binary fallback; blend groups not covered
by this check remain guarded. The filtered and plain native frames
match on Vulkan and GL. This is one authored comparison, not additional
upstream registration credit.

### Source and Clear inside a fractional rectangular clip

The authored reference captures two 16 × 16 RGBA frames after
restoring Source or Clear into a fractional rectangular clip. Source
interpolates between the current black background and the white group
result. Clear removes only the masked share of the destination alpha.
The native retained blend group originally treated the edge as binary.

For these modes a soft clip selects the destination-reading pipeline,
which interpolates the full result with the old destination. At
half coverage the standalone rectangle mask must first be rounded to
128/255, so Clear leaves alpha 127, not 128. With that quantization,
all 512 native pixels match the pinned captures on both Vulkan and GL.
The quantization is limited to one standalone analytic rectangle in
the destination-blend shader. Other clip chains keep their existing
weights, and this probe does not verify the other blend modes.
No original registration is added.

The independent-panel check now also uses an oval and triangular path.
Pinned Flutter keeps both masks when the right-hand blur is added.
The native oval formerly lost its fractional top row. The wgpu
oval and analytic path now use the same scope test as rectangles.
Vulkan and GL preserve every native pixel of the unrelated clipped
panel for all three shapes while the blur stays active. This does not
claim identical antialiased curve alpha between renderers.

A Canvas rectangular cutout now follows the same scope rule for
antialiased difference clipping. Adding the right-hand backdrop
formerly changed the top cutout edge from fractional alpha to a
binary gap. Pinned Flutter and both wgpu backends retain the left
panel when the blur is added. Hard cutouts keep their prior lowering
path. None of these authored controls adds an upstream registration.
