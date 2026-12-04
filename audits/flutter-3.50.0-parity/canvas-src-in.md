# Canvas SrcIn uses the destination alpha before the draw

This supplemental comparison pairs an authored Flutter 3.50.0 pixel probe
with a focused native wgpu/Vulkan test. It adds no framework registrations.

Over a destination with premultiplied RGBA `[24, 48, 72, 128]`, a source
with straight RGBA `[240, 32, 128, 96]` gives `[45, 6, 24, 48]` at full
coverage and `[35, 27, 48, 88]` at half coverage. The half-coverage sample
is tested on both the triangle diagonal and a fractional antialiased
clip. When a source filter zeroes alpha, the same samples are transparent
and `[12, 24, 36, 64]`. Both the triangle's bounding-box corner and the
area outside the clip retain the original destination exactly. Covered
samples allow one channel level for rounding.

The renderer applies the source filter first. The RGB pass mixes the
covered source with the framebuffer using its original alpha; a second,
alpha-only pass updates that alpha without altering the new RGB. Both
passes use the same path and clip. Separate channel write masks preserve
the original destination alpha until the RGB pass has used it, without
requiring framebuffer readback.
