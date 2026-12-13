# Canvas geometry does not reposition its shader

Pinned Flutter 3.50.0 sees the original Canvas-space shader on a
path, rectangle, and rounded rectangle. Translating the Canvas
moves the paint and the shape together. Before the fix, the native
draw-rectangle sample at the gradient midpoint was 6 instead of
128; the parallel path was already correct.

The paint-backed rectangle APIs now translate shader coordinates
into the retained primitive's box-local convention. Linear start
and end, radial center and focal point, and sweep center all move
by that offset. Gradient stops, tile policy, radius, and angles
are unchanged. The lower-level box-local brush API stays unchanged.

Pinned Flutter and actual wgpu agree exactly on the five unshifted
rectangle samples (6, 67, 128, 188, 249); the translated and other
shape variants are checked within one channel level (the pinned
midpoint can be 127). Neighboring native path controls cover
focal radial and sweep gradients with two placements. This concerns
shader coordinates only; filtering the interpolated shader color is
still open. These are supplementary cases, not registration credit.
