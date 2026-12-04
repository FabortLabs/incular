# Star and polygon raster parity

## Basic geometry and parameter scenes

The original pinned `painting/star_border_test.dart:112,117,166`
registrations executed. The Flutter runner skipped their stored
Skia Gold comparisons because this environment is not configured
for goldctl, so these originals were initially tracked as partial.

The authored `star_border_raster_test.dart` renders all forty original
parameter scenes using the pinned Flutter engine. The declared 200×100
box is constrained by the same 800×600 root as the originals. Its
compressed, regenerated coverage fixture records real readback
pixels, not path names or API presence. The native test mounts the
same shapes, paints via the production Vulkan wgpu renderer, and
reads every pixel from the retained repaint boundary.

The comparison requires exact opaque red/black across stable interiors
and exact clear further than two pixels from the reference ink. A
sharp tip in the second antialias pixel may have at most half alpha.
Only the physical surface edge allows a two-unit alpha rounding
difference with identical opaque RGB. Thin red strokes have to match
in both directions within one pixel; None-style borders cannot create
red support. These limits preserve the shape's interior, continuity,
and actual color, without forcing Skia's exact antialias kernel on wgpu.

Before the fix all four drawn sharp-star stroke variants were dropped
at tessellation; the ten-pixel stroke alone had 13,377 mismatching
stable pixels. Zero-rounding corner conics had all three points
coincident. Expanding them into cubics introduced tiny loops in the
stroke path. The generator now emits just the adjacent straight
edges for those joins, without omitting actual rounded corners.
All eight visible border variants produce a mesh and all forty
raster scenes pass. The non-Vulkan outline test also guards the
straight versus genuinely rounded path structure.

## Both directions of the star morphs at original device scale

The pinned star-to-star, circle (round and eccentric), rectangle
(square and asymmetric rounded corners), and stadium registrations
use 20%, 70% and 100%, in both directions: 36 frames. The standard
runner cannot check the hosted Skia Gold files. To avoid treating
the skip as image evidence, the byte-identical original Dart file
was also copied into a clean scratch package and run with Flutter's
local golden comparator and `--update-goldens`. It generated all 36
actual `2400 × 1800` images, at the original 3× device scale.

The independent authored capture of the same pinned shapes decodes
to masks that agree with all 36 original PNGs on more than 154 million
classified pixels. The mounted native regression consumes these fixed
masks and reads the same 3× geometry through production wgpu/Vulkan.
It checks stable opaque black and transparent coverage without
demanding the same antialias kernel. It also checks each interpolated
shape emits no outline when both sides specify none. The basic 40-frame
parameter fixture still regenerates byte for byte and retains its
separate red-outline checks.
The 3× comparison permits up to 8/255 alpha difference only for
otherwise opaque pixels on the outermost physical row or column,
with identical RGB. No interior tolerance changes. All three
focused native tests passed, using the Vulkan backend on SwiftShader.
This is a comparison against locally regenerated pinned originals,
not a claim that Skia Gold's stored baselines were fetched.

## Missing endpoint stays absent

The authored pinned `star_outline_transition_boundaries_test.dart`
checks direct interpolation from and to no border. A zero-progress
arrival and a finished departure return no shape, not a zero-width
polygon. At the two present endpoints a regular polygon retains its
original value rather than becoming a star with a derived inner ratio.
At halfway its 6 px side becomes 3 px without changing the six points
or rotation. Incular's direct StarBorder hooks now match; the first
absence assertion failed before the repair. Seven focused native shape
tests passed. This authored comparison adds no original registration.

## Original star and polygon parameter frames at 3×

The unchanged pinned source was copied into a scratch Flutter package,
and the three exact registrations were selected with local
`--update-goldens`. All passed and generated forty 2,400 × 1,800 PNGs.
`pack-original-star-parameters.py` uses their source order, validates all
names and dimensions, and encodes the same stable-interior and visible-red
classification used by the authored 1× probe. This is not a comparison to
the hosted Skia Gold baselines.

Native paints the same forty scenes through a mounted repaint boundary and
wgpu/Vulkan readback at DPR 3. The two basic frames (:112) and all sixteen
polygon parameter frames (:166) satisfy the existing stable black, clear
and red criteria. Of the twenty-two star parameter frames (:117), twenty-one
satisfy them. `point_rounding_100` differs at physical pixels (1198, 0) and
(1201, 0): the Flutter sample is opaque black and wgpu has alpha 246 at
each. There were no stroke discrepancies in this comparison. The test
permits this documented nine-level clip-edge delta only at those two
locations in that frame; the original remains a paired mismatch.

## Signed insets when the stroke is thicker than the box

An authored pinned control draws a four-point star with a 20 px inside
stroke in 10 × 10 and 30 × 10 boxes. Flutter's inner paint rectangle
has signed dimensions. The inner paths respectively have bounds
(-10, -10)–(20, 20) and (10, -10)–(20, 20). The actual stroke center
paths have bounds (0, 0)–(10, 10) and (10, 0)–(20, 10), and the
recorded stroke is 20 px on both. Center containment and an
outside point are also verified.

Native panicked before generating the path because it treated the
deflated paint bounds as a layout Size. The star generator now
passes signed extents into its existing radius and transform
calculation and retains the finite guard at collapsed dimensions.
The authored reference and 11 focused native checks passed. This
is a command/geometry comparison and adds no upstream registration.

### Tight-border pixels on WGPU

An authored Flutter picture and Vulkan WGPU readback use identical
64 × 64 transparent frames and translation. They agree at all 17
sampled RGBA locations: LTR and RTL LinearBorder paint their signed
start contours outside the short box, preserve the requested top
and bottom ink, and do not paint the opposite edge. The thick
StarBorder paints the sampled stroke and leaves the two outer
controls transparent. These are exact sampled pixels, not a
byte-for-byte frame claim. The four existing StarBorder raster and
mesh checks also passed with the Vulkan renderer required.

### An oversized outer layer around a star

The authored pinned compound uses a 12 px outer rounded rectangle and
a 4 px inner star. In a 30 × 10 box, the red stroke center path spans
(14, -4) to (16, 14), and the inner path spans (14, -6) to (16, 16).
Native previously clamped the intermediate height to zero, shifting
the red stroke center path to y=10…14. It now retains the signed
paint bounds for the inner StarBorder. Both engines also agree
on a 30 × 40 control where the outer deflation is nonnegative.

Public layout sizes remain nonnegative. Untested custom inner
borders still receive an ordinary nonnegative Rect. This follows
Flutter's signed path positions for the built-in star; it is not
an assertion that every compound shape handles inverted paint
bounds the same. The authored Flutter case and 14 focused native
tests passed. No upstream registration was added.

## Curve detail at the rounded tip

An authored 3× pinned replay captures the first physical row with the
rounded tip at y=0, y=0.25, y=0.5, and y=2 physical pixels. The two
problem samples at x1198 and x1201 previously had alpha 246 in wgpu,
versus 255 in the unshifted Flutter frame. Shifting by a quarter pixel
exposes the coverage ramp without the clipped tip: at x1198 Flutter
gives 187 and the old wgpu mesh 182. The old mesh's alpha changed by
six levels per column across the central row rather than resolving
the curvature.

The renderer now selects a second approximation tier for painted
path fills when their longest transformed axis exceeds two physical
pixels per path unit. The 3× fill uses a 0.0125-unit tessellation
tolerance rather than 0.05. The cache has two tiers, not one entry
per scale or translation. Ordinary-scale fills, hard-edge stencil
clips, strokes, and the analytic convex path are unchanged.

In the real Vulkan readback both formerly exceptional pixels rise to
251, and the centered tip rises from 252 to 254. At the quarter- and
half-pixel offsets all twelve sampled columns are within two channel
levels of pinned Flutter. The case-specific exemption is no longer
needed in the forty-scene 3× regression. This improves the edge but
does not make the original goldens byte-identical.

The pinned four-offset probe and 21 focused native raster, clip and
mesh checks passed.

### Surface-edge versus interior clipping

At 3×, the Flutter reference samples the same rounded contour on the
first surface row and six or thirty integer pixels farther down. With
no clip at the interior row, the samples corresponding to x1198 and
x1201 have alpha 247. Adding a hard clip at the translated row raises
both to 255 and reproduces the entire 22-sample surface-edge profile.
The adjacent sample changes from 244 to 245, so this is not just a
coordinate-independent threshold. The
[pinned CPU scanner](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkScan_AAAPath.cpp#L1495-L1505)
passes clipping bounds to its edge builder when the path is not fully
contained, and its
[run blitter](https://github.com/google/skia/blob/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkScan_AAAPath.cpp#L309-L320)
then snaps coverage above 247 to opaque. The measured profile is
consistent with both steps contributing.

WGPU Vulkan keeps identical coverage across all five native
placements (251 at the two corresponding samples). Both backends
leave the preceding row transparent where the explicit clip applies.
The focused native regression checks symmetric coverage and keeps the
22 samples within seven alpha levels of the appropriate pinned row.
The original remains a paired mismatch. Snapping all WGPU path
coverage would incorrectly make the unclipped 247 references opaque.
