# Rounded-superellipse Canvas drawing and clipping

The typed Canvas and Path APIs now use the same normalized contour as
Incular's retained rounded-superellipse clip, including independent x/y
radii per corner. A fill or stroke uses the paint's ordinary path
rules. Clip coverage defaults to antialiasing, with an explicit
hard-edge option, and a later canvas transform does not move the clip.

The pinned Flutter Linux tester exposes a renderer split. The display
list builder sends strokes through the superellipse path; typed stroke
and explicit path stroke match for every pixel. For fill and clips,
its Skia dispatcher uses a rounded rectangle with the supplied corner
radii instead. The typed results equal that rounded-rectangle fallback
pixel for pixel. Compared with the explicit superellipse path, alpha
differs at 74 pixels for fill, 68 for the default antialiased clip,
and six for the hard clip in the 48×38 fixture.

Incular keeps the actual superellipse contour on wgpu. Required
Vulkan readbacks compare every typed pixel to the explicit native path,
and verify the shared interior, exterior, stroke, and square-corner
control samples. The native path is not a pixel replica of Flutter's
rounded-rectangle fallback. Four authored pinned tests and four
focused native tests passed; no original registration credit was added.

## Rectangle and oval fast paths

The pinned display list normalizes a flat corner to zero before
fitting all radii, and recognizes a normalized oval using a 0.001
radius tolerance. The Canvas path now keeps the corresponding
rectangle or oval primitive instead of generating a superellipse path
when rounded corners vanish or fill both axes uniformly.

Two additional pinned fixtures use large flat corner axes or four
oversized but proportional corners. In each, fill, stroke, the default
soft clip, and an explicit hard clip match the ordinary rectangle or
oval raster. Required Vulkan tests compare the same eight pairs and
retain the true contour in the distinct asymmetric case.

## A clip shares the existing saved frame

The added Flutter fixture nests the typed clip under a hard rectangle,
uses only the caller's save, and draws a green square after its single
restore. It compares default and explicit antialiasing, a hard-edge
control, bounds, and visible/clear pixels. The native direct method
uses the same shape path as the existing save-and-clip API and does
not add a save level.

That test exposed an existing native coverage loss: the asymmetric
superellipse expands to 59 path operations and exceeded both limits
of the bounded convex-clip planner. A validated single curved contour
can now use up to 64 operations and 96 flattened edges, retaining
the existing flatness threshold. Short clips keep the old 64-edge
budget; large straight contours, nonconvex or multi-contour inputs,
and shapes beyond the new budget keep the existing fallbacks. The
native default equals explicit soft coverage, with fractional alpha
along the edge, while the hard fixture has only alpha 0 and 255. The
rectangle and oval fast paths and the restored green pixel are intact.
This authored case does not change original registration coverage or
assert whole-frame equivalence with Flutter's Skia fallback.

Seven pinned probes, five focused rendering tests, and 23 required wgpu
Vulkan tests passed, including the adjacent convex, elliptical, and
difference clip cases.

The grouped clip also keeps its antialiased edge at 1.5×, 2× and 3×,
with and without a 0.18-radian rotation. In the pinned and native
captures, the hard-edge version has no fractional alpha in the
clipped region, the soft version does, the enclosing hard rectangle
stays fixed, and the green rectangle after restore is fully visible.
The fixture ignores the green rectangle's own antialiasing when
counting clip fringe pixels. This does not claim that Flutter's
rounded-rect fallback and the native contour have identical fringes.
