# Filter the sampled Canvas gradient

Both authored Flutter 3.50.0 probes, five focused Vulkan/wgpu tests, and
the feature-minimal Incular facade check passed. These probes do not
change the upstream framework registration count.

A black-to-white gradient is sampled before applying the color filter:
the midpoint moves from 128 to 55 under sRGB-to-linear gamma. A matrix
that doubles channels and subtracts 128 then clamps the result also
operates on the interpolated sample. Filtering only the two stops would
miss both cases. Rectangle, path, rounded rectangle, and line draws
agree with the reference to within one RGB channel level; alpha matches
exactly at the sampled interior and exterior points.

A separate transparent-gradient triangle uses a filter that creates
opaque alpha. It paints the triangle only, not the rest of its bounding
box, and the diagonal retains its half-pixel coverage. Normal path
batches are unchanged. Filtered draws reuse the color-filter math in a
separate shader and share adjacent identical filter bindings. These
checks concern source filtering; destination blend modes are separate.
