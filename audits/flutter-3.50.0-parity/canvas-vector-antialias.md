# Canvas vector antialiasing

Flutter 3.50.0's vector `Paint` antialiases by default. Disabling it
makes the same draw cover whole pixels without changing the stroke
width, fill rule, or source blend. The pinned
`canvas_vector_antialias_test.dart` verifies complete 16 × 16 masks for
a fractional filled rectangle, a path with an even-odd hole, and a
butt-capped line two logical pixels wide. It also checks that Src on
a transparent destination keeps the same hard-edge masks.

Incular previously had no antialias control on vector Paint (the separate
image control did not apply). `Paint::anti_alias(false)` now passes the
coverage choice through ordinary and filtered Canvas draws. Solid hard
rectangles retain the cheap rectangle route. General affine paths reuse
their existing tessellation: the vertex stage collapses the AA fringe
and leaves the full-coverage interior at its original position. This
does not add a mesh-cache dimension for antialiasing or change the
default Canvas route. An AA clip still applies its own coverage.

The native `flutter350_canvas_vector_antialias` test compares every
hard-edge RGBA pixel, including the open hole and empty background. It
updates the same mounted paint with default, false, and explicit true
settings and verifies that fractional coverage returns, both for
SrcOver and the separate Src path. These authored probes are not
additional original Flutter test registrations.

All three pinned Dart probes passed. The new mounted test and sixteen
adjacent Canvas/image cases passed on each of Vulkan and GL. The new
hard-edge masks exercise quarter-pixel placement; exact half-pixel ties
and arbitrary transformed curves are separate from this comparison.

## Exact half-device-pixel boundaries

A second pinned probe checks both 1× and 2× device scale, each with
quarter-, half-, and three-quarter-pixel placement. For the rectangle,
an even-odd path with a hole, and a flat line stroke, the pinned hard
raster selects the higher-coordinate pixel at an exact half. The
previous WGPU readback selected the lower one in all six tie cases
(two device scales × three shapes). The quarter-pixel controls passed.

Axis-preserving hard rectangle draws now snap in physical pixels before
batching. Rectilinear hard path fills and single flat or square-capped
axis-aligned strokes apply the same rule to their unextruded vertices.
Path geometry classifies explicit and implicitly closed fill edges
lazily; the renderer reuses the same mesh cache. Neither the source
gradient's sampling coordinates nor the geometry of a tilted or curved
path is snapped. This comparison does not establish the tie rule for
those other shapes.

The follow-up passes all 18 full-frame masks (three shapes × three
placements × two device scales) on both Vulkan and GL.
The sixteen adjacent Canvas/image cases were rerun on each backend and
still pass. These are authored comparisons, not original ledger credit.

## Rotated and sheared opaque quads

The pinned Canvas renders the same hard mask for a solid image,
a rectangle, and an equivalent four-verb path. Vulkan's ordinary
triangle fill differed at 26 pixels across the vector draws at 1×:
three pixels per draw at 17° and five each per draw at +1° and −1°.
The 45° and sheared controls already matched. The image route matched
in every case.

Contained, nondegenerate opaque hard quads now reuse the image scan's
26.6 edge anchors and 16.16 row crossings. A conservative cover quad
preserves painter order and avoids tessellating the outline. The
optimization does not apply to curves, strokes, filtered/gradient
paint, or polygons that overlap a clip edge. Excessive device bounds
or cover overdraw also retain the previous mesh route.

To regenerate the two fixtures, run
`rotated_image_vs_quad_coverage_test.dart` with
`INCULAR_IMAGE_QUAD_CROP_DIR` set. Crop rows and columns [20, 140)
in each 160 × 160 `*-hard.alpha8` mask. Concatenate diagonal,
shifted, sheared, shallow, and negative in that order. For the 2×
fixture, crop [96, 224) from the 320 × 320 `*-hard-2x.alpha8`
diagonal, shifted, and sheared masks in that order.

All 24 full-frame hard-mask comparisons (five shapes at 1×, three
at 2×, each as image, rectangle, and path) passed on Vulkan and GL.
The path checks also require no extra fill tessellations. The combined
focused native targets passed all 20 tests on each backend. These
authored checks add no original registration credit.

## Opaque hard oval fills

The pinned Canvas paints identical binary masks for `drawOval` and
an equivalent oval path. Ordinary native hard tessellation differed
at 26 pixels across the axis-aligned fractional oval, circle, rotate,
shear, and rotated 2× draws, counting both constructors.

An unfiltered opaque hard oval now reuses the existing exact oval
clip scan as its fill coverage. A padded solid rectangle supplies the
color under that binary coverage, without allocating an offscreen
mask or tessellating the outline. A hard parent clip is still applied.
The analytic branch recognizes only the exact closed quarter-conic
oval; other curves, strokes, and gradient/filtered paints retain
their current route.

Vulkan and GL matched all pixels of twelve mounted captures, including
a rotated oval that crosses a hard parent clip. To regenerate
`flutter_canvas_hard_ovals.alpha8`, run `canvas_hard_oval_test.dart`
with `INCULAR_HARD_OVAL_CROP_DIR`. Concatenate the complete masks in
this order: axis, circle, rotation, shear, rotation-2x, clipped.
These are authored comparisons, not additional original registrations.

## Opaque hard rounded-rectangle fills

Flutter's direct rounded rectangle and exact conic path agree for
uniform and asymmetric corners, including one square corner,
nonuniform scale, and 2× device scale. Native mesh rasterization
differed at 194 pixels across the eight draws, especially where
an outer edge landed directly on a pixel center.

The opaque hard fill now retains exact quarter conics, then builds
a binary span from the two straight sides and the four rounded
corners. The directly painted rounded rectangle and the explicit
conic path use the same coverage. The existing binary shader scan
draws the result with no intermediate target or path tessellation.
This first check covers a contained shape with positive axis-aligned
placement. The next comparison checks other affine placements.

To regenerate `flutter_canvas_hard_rounded_rects.alpha8`, run
`canvas_hard_rounded_rect_test.dart` with `INCULAR_HARD_RRECT_DIR`
and concatenate the four complete authored masks: uniform,
asymmetric, nonuniform-scale, asymmetric-2x.

All eight mounted captures matched on Vulkan and GL; the scan
also passed the no-tessellation counter. All 22 tests across the
four focused Canvas targets passed on each backend. No original
registration is credited for the authored comparison.

### Rotated, sheared, and reflected hard corners

The expanded pinned run adds 17° rotation, shear, horizontal
reflection, and −17° at 2×. The ordinary native stroke-free mesh
missed or added 36 pixels across these eight additional opaque draws.
The fixed scan now maps the exact quarter-conic controls into device
space before subdivision. The straight edges connect the transformed
corners, and the orientation determines which side owns each row
crossing. This keeps the asymmetric radii attached to the right
corners under reflection.

Append rotation, shear, reflection, and rotation-2x in that order
when regenerating the expanded fixture. The fixed branch still
requires a contained contour with two continuous scan sides.
Clipping through a rounded corner and other paint styles continue
to use the generic path.

All sixteen rounded-rectangle captures now match exactly without path
tessellations. The reused oval path and all other targeted Canvas
checks still pass, for 22 tests on Vulkan and 22 on GL.
