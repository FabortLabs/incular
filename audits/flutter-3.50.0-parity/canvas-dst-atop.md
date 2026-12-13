# Canvas DstAtop preserves the covered contribution from the destination

An authored pinned Flutter probe and a focused wgpu test compare the same
triangle and fractional antialiased clip. This adds no Flutter framework
registrations.

For a destination with premultiplied RGBA `[24, 48, 72, 128]` and a
source with straight RGBA `[240, 32, 128, 96]`, covered pixels are
`[54, 24, 51, 96]` in the interior and `[39, 36, 62, 112]` at the
half-covered edge. A color filter that zeroes source alpha instead gives
`[0, 0, 0, 0]` and `[12, 24, 36, 64]`. Uncovered pixels retain the
original destination exactly. Covered channels allow one level of
rounding difference.

The RGB pass uses the original destination alpha, while weighting the
source and destination contributions by geometric coverage and the source
alpha after filtering. Alpha is updated separately: preserve the
uncovered destination alpha, then add the covered source alpha. All
three passes reuse the same path mesh, placement and clip.
