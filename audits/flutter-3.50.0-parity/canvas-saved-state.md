# Canvas save, clip, transform, and restore

Two authored pinned Flutter fixtures exercise saved state in a 16×12
recording. A translation on the initial frame does not add a save.
Two nested frames change transforms and clips independently. Restoring
the inner frame removes its rectangular subtraction and translation,
but not the outer clip. A count above the current depth has no effect;
restoring to zero returns to the initial frame, whose translation is
still applied to the next draw.

Incular presents these counts through `Canvas::save_count`. Its
direct clip and affine-transform methods change the current frame,
while the existing `save_clip_*` and `save_transform` helpers still
save one frame themselves. Finishing the initial frame balances its
operations so a recorded picture cannot change its caller's state.
Rust's existing checked errors for an extra restore or an
unclosed explicit save are retained.

Required Vulkan readback matches every pixel of the nested transform
and subtraction fixture. The second scene restores an opacity layer
to its containing frame; its inner clip and transform disappear and
the layer composites only once. Its geometry and opaque reference
pixels agree. Flutter's pinned raster yields 126 for the reduced
green/blue channels on the red-over-white layer (and red/blue on
green-over-white); wgpu yields 127. Both exact values are asserted
on their respective renderers rather than claiming full pixel
equality for that scene. No original registration credit was added.

## What changes the one-level rounding

The pinned Flutter dispatcher distributes layer opacity to individual
draws when they can accept it, but uses an isolated layer when the
recorded draws overlap. A focused grid holds the sampled red pixel
fixed and varies a green draw elsewhere, the initial backdrop, and
whether the layer contains a clip and translation. A missing or
disjoint green draw produces the same reference bytes as wgpu.
An overlapping green draw changes the reference's sampled red pixel
even though the green paint does not reach that particular pixel.

| Backdrop | Flutter single/disjoint and wgpu | Flutter overlap |
| --- | --- | --- |
| White | 255, 127, 127, 255 | 255, 126, 126, 255 |
| Blue | 128, 0, 127, 255 | 128, 0, 126, 255 |
| Gray | 192, 64, 64, 255 | 191, 63, 63, 255 |
| Transparent | 128, 0, 0, 128 | 128, 0, 0, 128 |

The exact premultiplied RGBA values are asserted for all 48 configurations
on each backend. The change follows overlap, not leaked save state or
clip motion. Incular keeps its stable wgpu blend rather than making one
pixel depend on whether other draws overlap elsewhere in the layer.

## Local affine operations and transform inspection

Three authored pinned Flutter probes check clockwise rotation, uniform
and independent scale, skew factors (not angles), matrix order, a
singular scale, clips, a bounded save layer, and a replayed picture.
The current affine remains singular until its layer is restored; the
initial negative scale survives restore-to-count. Rust compares the
same coefficients with fold-on-query inspection, not an extra tracked
transform stack. The methods emit the existing retained transform
commands. Ten focused Rust rendering tests and eight required wgpu
Vulkan coverage tests passed. The Vulkan and Flutter captures agree on
the transformed interior, the restored green rect, and three untouched
pixels. This is affine coverage only, not a claim of 4×4 perspective
support or whole-frame antialias equality. No original registrations
were added.

## Completion and extra restore

An extra Flutter restore on the initial frame is a no-op; it does not
discard that frame's existing transform. Ending the recording with a
live clip, nested transform, and opacity layer produces exactly the
same picture as restoring explicitly. The ordinary native entry
points now behave the same. The checked native entry points
`try_restore` and `try_finish` retain their prior diagnostics; the
retained painting context still rejects malformed recordings.

Both pinned probes and ten focused Rust checks passed. All ten
required wgpu Vulkan coverage tests passed, including exact
premultiplied RGBA at every pixel in both native 12 by 12 recordings.
These authored checks do not change the original case tally.
