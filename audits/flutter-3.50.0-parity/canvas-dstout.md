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
