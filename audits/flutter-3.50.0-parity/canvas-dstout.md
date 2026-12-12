# Canvas destination-out uses covered source alpha

Two authored Flutter 3.50.0 probes and five focused Vulkan/wgpu tests
passed. The comparison is supplemental to the framework registry.

A destination-out draw attenuates the existing pixels by one minus
the filtered source alpha times path coverage. An opaque triangle
erases the interior but leaves its bounding-box corners and distant
backdrop intact. Filtering the source alpha to zero leaves the entire
frame unchanged. Filtering a transparent source to opaque erases the
interior as usual. A translucent source leaves alpha 159 at fully
covered samples; the diagonal agrees to one alpha level. A half-alpha
filter on a gradient also uses the interpolated alpha: the midpoint
leaves approximately 191 of 255 destination alpha.

The WGPU path pipeline applies the existing source filter and geometric
coverage before a fixed-function destination-out blend. It does not
sample an offscreen rectangle or erase its corners. Backdrop caching
keys include whether the path erases prior paint. Other destination
blend modes are not established by this slice.

## Additional coverage-local destination modes

The same comparisons now cover `DstIn`, `Clear`, and `Dst`.
Destination-in retains the source alpha only on covered pixels: a
96-alpha source leaves alpha 96 inside the shape, about 176 on its
half-covered diagonal, and 255 outside. Filtering the source alpha
to zero erases the covered region; forcing it to one leaves the
backdrop. Clear ignores the source entirely and erases by coverage;
Dst leaves the frame undrawn. Both rectangle and triangular paths
preserve the separately painted background outside the draw.

Pinned Flutter and six focused Vulkan/wgpu tests passed. These modes
reuse the destination-out pipeline by selecting the appropriate
mask before applying coverage, without sampling the framebuffer.
Other source/color-combining blend modes still need separate lowering.
