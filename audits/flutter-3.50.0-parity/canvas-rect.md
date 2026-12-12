# Canvas rectangle fill and center stroke

The pinned Flutter 3.50.0 probe and five focused WGPU Vulkan tests
passed. Both implementations verify every alpha sample in the 54×46
frame for each integer-aligned control.

- Solid fill covers only the 34×24 interior, with no stroke.
- The 4 px default miter stroke extends 2 px beyond the bounds and
  leaves the inset interior clear, including at the corners.
- A rectangle with reversed sides and a zero-radius rounded rectangle
  match the regular rectangle frame in each implementation.
- One collapsed axis has no fill but draws a flat 4 px stroke with no
  extension past either endpoint; a point-sized rectangle stays clear.

Solid fills keep the existing batched rectangle fast path. Strokes
reuse the retained path pipeline. This authored comparison does not
change framework registration counts or assert other joins, gradients,
fractional edges, or paint stages are covered by these samples.
