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
