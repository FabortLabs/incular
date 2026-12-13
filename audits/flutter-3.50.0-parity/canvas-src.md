# Canvas Src replacement respects geometric coverage

The authored Flutter 3.50.0 probe and four focused Vulkan/wgpu tests
passed. This supplemental comparison adds no framework registrations.

A transparent Src draw removes the existing pixels inside its triangle;
it is not source-over. It leaves the bounding-box corners and outer
background unchanged. A translucent source replaces the covered
interior, and a source made transparent by its filter clears that
same interior. At the diagonal, the existing destination and
replacement source each contribute according to the measured coverage.
The pinned premultiplied interior channels agree; the edge comparison
allows one channel level.

WGPU first attenuates the destination by one minus path coverage, then
adds the premultiplied filtered source weighted by that same coverage.
Both passes share the mesh, placement, and clip, with identical coverage
interpolation even if the source is transparent. Only Src uses these
two draws. Other replacement modes that depend on prior destination
alpha need separate handling.
