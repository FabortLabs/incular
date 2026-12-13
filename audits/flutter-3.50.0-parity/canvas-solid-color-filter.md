# Source filtering of solid Canvas paint

The authored Flutter 3.50.0 probe and four focused wgpu Vulkan tests
passed. This is supplemental Canvas behavior, not framework
registration credit.

Paint-backed paths, lines, point stamps, rectangles, rounded
rectangles, and ovals now resolve a solid color's filter before
applying geometric coverage. The RGBA channel swap produces
(144, 96, 48, 255) inside all tested draw types, with clear pixels
well outside. The transparent red input made opaque by a matrix
produces black, not hidden red: alpha is 255 inside, 128 at the
half-covered edge, and zero outside. SrcIn and sRGB-to-linear
gamma match the original straight-RGBA samples exactly.

Constant paints can be resolved once per draw and retain the regular
batching path. Source color filters over gradients and destination
paint blending still need separate lowering; filtering an entire
rectangle around a nonrectangular path would affect pixels the path
never covered.
