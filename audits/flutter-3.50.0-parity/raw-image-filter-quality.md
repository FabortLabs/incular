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

A mounted FadeInImage placeholder now emits the cubic GPU draw for
either inherited High or an explicit High override, and still honors
an explicit Low override. Medium's raw mipmap minification remains
open. This makes the high-override registration (:731) partial, not a
new paired registration. The default Medium registration (:716) is
still open until the raw mip chain is implemented and measured.
