# Offset box shadows and fill edges

Pinned Flutter 3.50.0 reference: `box_painter_test.dart:343,424`. The
authored `offset_box_shadow_edges_test.dart` reads Flutter RGBA instead
of relying on a test reporter's success line. At the exact 64 px black
box edge, a spread or offset does not add a black stroke. At the
shadow's moved edge, outer blur leaves the inside untouched and extends
outside, while inner blur does the reverse. Solid fills its mask;
normal softens both sides. These selected samples alone did not resolve the original golden cases.
The complete local comparisons are below.

The native retained paint comparison uses a 128 px backdrop, a 64 px
box at (32,32), spread 2, offset (4,4), and blur radius 16. The box
keeps its original fill bounds; the shadow masks paint a 68 px box at
(34,34) and use sigma 9.7376. The outer/inner blend operations are
isolated from the backdrop, the solid/normal cases use their expected
layer structure, and none emits a border or stroke command. Four
focused native tests passed.

### Actual wgpu mask pixels

The same fixture was captured through production Vulkan/wgpu and checked
against the pinned Flutter raw samples. Before the fix, a point two
pixels beyond the translated mask still showed pure backdrop for
`BlurStyle.outer`; its blur halo had disappeared at the bounds of the
unblurred mask. Isolated blend and opacity groups now include their
children's composited effect bounds, not only their input geometry.
The inner mode uses the wide blur as the source and the shape as its
destination mask, so the covered blend can explicitly clear the exterior.

The 64-pixel fill ends at the same x=96 for every style. The outer mode
has no color inside x=98 and keeps the soft exterior at x=104; the inner
mode does the opposite. Solid fills the mask, and normal preserves both
soft samples. Across these samples the measured wgpu and Flutter channels
differ by at most one. This is not whole-image equality. The check
compares a real wgpu image, not just blend commands, and adds no original
registration credit.

## A fractional rounded stroke must fade to zero

The pinned Flutter Canvas probe `rounded_border_subpixel_test.dart`
paints an inside stroke around a 32×32 box at (16.25,16.25), with
8 px corners. Its 0.03125 px stroke covers the left edge's neighboring
pixels with alpha `[2,5]`; an omitted stroke paints neither. The previous
wgpu rounded shape shader read back `[0,54]` with the same geometry.
Multiplying the outer and inverted inner AA ramps left a visible line
even as the two contours approached one another.

Incular now measures the device-space band between the two contours and
scales subpixel coverage by its width. A ring with no remaining interior
uses the ordinary outer fill coverage. The offscreen GPU test exercises
the production shader and instance packing through wgpu GL, without a
window. Straight-edge samples match within one alpha level and the
small curved coverage within three. The 2 px stroke stays hollow, a
16 px stroke fills the center, and reducing the stroke to 0.001 px
leaves no pixel above alpha 1. These authored cases add no upstream
registrations and do not claim whole-image equality.

The square variant is a separate control. Flutter distributes its
0.03125 px square stroke as `[0,8]` across the same two edge
pixels, not the rounded stroke's `[2,5]`. Reading the production
square shader through wgpu matches that ramp within one alpha level.
The rounded correction does not change the square rendering path.

### Complete original wide-radius captures

The replay script copies the unchanged pinned `box_painter_test.dart`
and locally generates the four normal, outer, solid, and inner PNGs
with `--update-goldens`. It then captures strict 128×128 wgpu frames
using the original background and shadow colors for each style.
These are local engine comparisons rather than claims about remote
Skia Gold images.

| Style | Identical pixels of 16,384 | Pixels differing by more than one channel level | Maximum channel delta |
| --- | ---: | ---: | ---: |
| Normal | 8,401 | 2,189 | 4 |
| Outer | 8,797 | 1,061 | 3 |
| Solid | 9,400 | 1,105 | 3 |
| Inner | 15,803 | 83 | 2 |

All four are partial matches. The full frames support the earlier
edge conclusions but also bound the remaining Gaussian and blending
differences; no original case earns extra verification credit.

### Complete original 50px captures

Pinned original registrations :189, :218, :247 and :276 were run
unchanged with local golden output. The narrow replay uses a white
50×50 repaint boundary, the original centered black mask (10×10
solid, 20×20 otherwise), and blur radii 3/8/4/4 for solid/outer/inner/
normal. The native frames were captured through production
wgpu/Vulkan on SwiftShader, not inferred from draw commands.

| Style | Identical pixels of 2,500 | Pixels differing by more than one channel level | Maximum channel delta |
| --- | ---: | ---: | ---: |
| Normal | 1,656 | 420 | 5 |
| Outer | 1,380 | 292 | 3 |
| Solid | 2,260 | 76 | 2 |
| Inner | 2,116 | 348 | 12 |

All four are partial. The darkest remaining mismatch is the inner
profile at (18,18), pinned gray 39 versus native gray 51. These are
full local engine comparisons, not validation against remote Gold.
The replay takes `narrow`; the default still replays the wide cases.
A headless host without its own Vulkan driver can provide one through
`VK_DRIVER_FILES`.

### Discrete coverage masks for small inner and outer shadows

The [pinned blur dispatch](https://raw.githubusercontent.com/google/skia/0e5d8d1be81b22f5529a41cf4810dd89b63527ba/src/core/SkBlurMaskFilterImpl.cpp)
excludes inner and outer masks from the fast rectangle path. At the
tested sigmas the [discrete mask plan](https://skia.googlesource.com/skia/%2B/2f538e329a7d/src/core/SkMaskBlurFilter.cpp)
corresponds to the convolution of three centered rectangular windows,
with an extra tap in the third window when the first two have even
width. The actual original outputs distinguish horizontal-first
8-bit intermediate rounding from either a single final round or
vertical-first ordering.

Incular keeps that mask profile distinct from ordinary image Gaussian
blurs. wgpu executes it with the existing horizontal/vertical paired
tap passes and caches the weights by the integer window, rather than
repainting the source or making three extra GPU passes. In the covered
full-resolution range at physical sigma ≥ 2, inner and outer now each
match all 2,500 original pixels, including untouched exterior and
excluded interior respectively. Their two pinned RGBA frames are
also embedded in the targeted wgpu regression. Changing the profile
retains the source texture generation and invalidates a containing
effect's composite.

All four wide comparisons retain the prior exact-pixel counts and
maximum channel deltas. Sub-2-pixel masks and wide downsampled passes keep
the prior Gaussian filter. Narrow normal and solid still have their
previous differences; neither is counted here. Both renderers were
compared at device pixel ratio 1; no system Skia renderer was added
to Incular.

### Sharp normal and solid rectangles

The two remaining small originals (:276 normal and :189 solid) now
match all 2,500 pixels each. Both full pinned captures are embedded
in the same production Vulkan regression. For the normal 20×20
mask the fast rectangle path uses quantized axial coverage from
the [continuous three-box integral](https://skia.googlesource.com/skia/%2B/d2b9e48baf1697760afc1dc8ea3ad40110b8cacc/src/core/SkBlurMask.cpp);
for the smaller solid 10×10 mask it uses a discrete prefix of the
three-box kernel and exact fixed-point horizontal/vertical rounding.
The solid mask still unions its opaque original before shadow tinting.
Both supported rectangles now need only one filtering pass.

The optimization requires a uniform square-corner mask filling its
pixel-aligned source and no nontranslation transform. In the first
trial, trusting the allocation for offset/spread shadows also counted
unpainted layout space as mask coverage. Those shapes now explicitly
keep the established path until the painted mask is carried separately.
The four wide comparisons retain their prior exact counts and maximum
channel deltas. The focused wgpu regressions check all four small
frames, the earlier offset mask measurements, and wide readback.

### Shifted and spread rectangles retain their painted footprint

Framework-generated sharp normal and solid shadow pictures now
carry tight paint bounds independent of their layout box. For the
64×64 offset/spread fixture the source really is the 68×68 mask
at (34,34), not the union with the unshifted layout rectangle.
The sibling box fill and hit geometry remain unchanged. This lets
the analytic wgpu rectangle path handle the original wide normal
and solid cases without a shifted halo.

| Style | Identical pixels of 16,384 | Pixels differing by more than one channel level | Maximum channel delta |
| --- | ---: | ---: | ---: |
| Normal | 12,136 | 0 | 1 |
| Solid | 11,353 | 0 | 1 |

The four small cases still match every pixel and all original body
and mask geometry checks remain in force. Wide normal and solid
improve but remain partial: the colored composite differs on some
pixels by one channel level. Wide inner and outer are unchanged
in this pass. The exact-bounds path is restricted to static
framework masks; ordinary CustomPaint retains its existing bounds.

### One-pass discrete inner and outer rectangles

The opposite profiles keep their discrete three-box response, but
a qualified rect uses cumulative mask sums instead of discarding
physical resolution to downsample a wide kernel. The shader
reconstructs both rounded byte axes and uses the same tight shifted
footprint as normal and solid. Nonrectangular, transformed, and
unsupported extents still use their existing fallback.

| Style | Identical pixels of 16,384 | Pixels differing by more than one channel level | Maximum channel delta |
| --- | ---: | ---: | ---: |
| Outer | 12,563 | 0 | 1 |
| Inner | 16,028 | 0 | 1 |

All four wide cases now have a full-frame wgpu regression requiring
every channel to be within one level of the locally generated pinned
PNG. They are not credited as exact. The four small cases remain
byte-exact. A scalar control reproduces every wide normal/solid
Flutter pixel when both color terms are added before rounding, and
every corresponding wgpu pixel when the source and destination
terms are rounded separately. Do not substitute a framebuffer read
just to hide this measured colored-composite quantization.

### Direct comparison of the wide originals

The unchanged 128 × 128 originals :303, :343, :384 and :424 were
regenerated again and compared to fresh WGPU frames. Every channel is
within one level, with the same exact-pixel counts reported above:
12,136 normal, 12,563 outer, 11,353 solid and 16,028 inner. The
strengthened native regression requires all four untouched corners
and the solid black body to match exactly in every mode. Those
geometry controls do not use the one-level color tolerance.

The four originals are now recorded as paired differences, not
byte-exact matches. For example, at (41, 10) the normal original is
(254,193,8,255), while the native readback is (254,192,8,255).
The colored composite quantization is unchanged; the tests do not
permit a visible new border or a channel difference greater than one.
