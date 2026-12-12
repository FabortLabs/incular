# Raw image sampling on WGPU

The pinned Flutter engine's quality mapping is nearest, linear,
mipmap-linear, then cubic (engine `lib/ui/painting/image_filter.cc`).
Incular's raw-image path previously mapped High to linear just like
Low, so a mounted placeholder's High setting had no raster effect.

High now runs Mitchell-Netravali cubic reconstruction (B = C = 1/3)
directly on the texture in WGPU. It shares the kernel with the retained
matrix-image resampler. It reconstructs premultiplied colors and
returns straight-alpha output for the ordinary image blend pipeline,
so colors in fully transparent texels cannot leak into visible edges.

The matched 4×1 to 12×3 fixture gives High's red row as
`[0, 4, 17, 38, 70, 123, 184, 231, 251, 254, 254, 255]` on pinned
Flutter and in WGPU readback, with exact remaining RGBA bytes. The
existing native Low hardware sampler differs from Flutter's Low by one
byte in two pixels of the same fixture; the audit keeps that difference
visible rather than treating the Low outputs as identical. Nine focused
WGPU tests passed, including retained image capture controls.

## Medium minification and mounted FadeInImage

On WGPU, Medium now builds a retained premultiplied UNorm mip chain
on the GPU only when the image-to-device transform needs it. The
mip level uses the largest pixel footprint and Flutter's half-level
sharpness bias. Below that threshold, including magnification, Medium
uses the original texture and a single linear sample. The retained
image cache reuses the chain and reports its nominal GPU bytes.

The pinned Flutter probe and WGPU readback agree on the 8×1 red source:
8→2 Low [255, 0], 8→2 Medium [191, 63], and 8→3 Medium
[154, 128, 100]. A separate 32×32 fixture gives red 0 at every
pixel under Low and 63 under Medium, whether 4:1 minification comes
from the destination rectangle or a parent transform. A native
trilinear sampler produced 64 where the reference gave 63;
interpolating the two GPU mip levels in float avoids that intermediate
rounding. The native test also checks the allocation count and bytes
on repetitive draws and the absence of a retained chain under Low.

Mounted provider-backed FadeInImage emits Medium for both images
by default, changes only the placeholder to cubic when given High,
and still draws the decoded target with Medium after the fade.
This directly verifies :716 and :731 of widgets/fade_in_image_test.dart
in addition to the raw GPU pixel probes. Explicit Low override and
inherited High remain covered by the mounted paint test.

Native D3D11's separate compatibility backend still falls back to Low
for Medium raw draws. The pixel evidence is native WGPU on Linux GL;
it does not claim equivalent pixel measurements on other backends.
