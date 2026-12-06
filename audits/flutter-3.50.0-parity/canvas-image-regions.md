# Canvas image regions and nine-slices

The pinned Flutter 3.50.0 `canvas_image_regions_test.dart` rasterizes
raw RGBA pixels into 20 × 16 canvases. The Incular replay executes the
same operations through the real retained WGPU renderer. The 15 frames
exercise 4,800 pixels per backend. These are authored cases, not new
upstream registration credit.

- A direct image uses decoded pixels as its Canvas dimensions even if an
  Incular asset handle carries a 2× logical density. The default uses
  nearest sampling and an antialiased geometric edge.
- A source region outside the decoded image crops the corresponding
  destination area. It does not repeat an outer texel into the excluded
  part. A wholly outside source produces no pixels. A general linear
  image draw still samples across interior source-rectangle boundaries
  where the pinned sampling does; it is not a nine-patch clamp. The
  direct Canvas linear path uses explicit premultiplied bilinear
  interpolation. Mesa GL's built-in sampler rounded 18 of the crop
  samples one channel level differently; the precise route avoids
  depending on per-backend sampler weight precision.
- Nine-slicing keeps the borders at decoded size and stretches the
  center and edges. When opposing borders do not fit, they shrink
  proportionally and share one seam. The rounded center with a zero
  dimension or lying outside the image uses one whole-image draw,
  not an empty band. Patches use confined samples and do not apply
  independent edge antialiasing. The density-aware variant is shared
  by the existing widget decoration and raw-image paint paths.
- Both half-alpha unfiltered draws and a green source-in color filter
  on nine-slices preserve the expected source alpha without a seam.
  `CanvasImagePaint` explicitly models source-over drawing, independent
  texture sampling, opacity, edge coverage, and an optional color
  filter; it does not claim arbitrary Flutter Paint blend modes.
- Axis-aligned antialiasing uses the physical bounds and rounded
  per-axis coverage bytes. For a 3/4 edge, it produces alpha 192 instead
  of 191. For the checked oblong case, combining the two edge weights
  before quantizing would incorrectly produce 161 and 90 instead of
  160 and 89 at opposite corners. Hard coverage and the rotated/sheared
  analytic branch are unchanged. No additional texture or pass is used.

Set `INCULAR_CANVAS_REGIONS_OUTPUT` to a writable directory and run
`run-reference-linux.sh probe canvas_image_regions_test.dart` to regenerate
`reference-probes/fixtures/canvas-image-regions/regions.rgba`.

The Windows Vulkan and DX12 rechecks reproduce a baseline difference in case 11,
the fractional nearest-neighbor destination. At pixel (10, 7) Vulkan
and DX12 return `[95, 160, 32, 89]` and the fixture has `[97, 160, 32, 89]`.
The same pixel differs with the branch's original shaders. Coverage
alpha matches at this pixel. The related atlas Overlay check differs
by one red level at two fully opaque pixels.

The fractional nearest-neighbor case now matches. WGPU computes the
ordinary image's premultiplied color and rounds fractional coverage
before source-over blending. The clip shader applies coverage to the
premultiplied channels together. All 4,800 pixels match the fresh
Flutter 3.50.0 capture on Windows Vulkan and DX12. Vulkan also passed
the three focused image-edge and clipping checks.
