# A backdrop filter with Source blend mode

The authored pinned Flutter 3.50.0 `backdrop_source_layer_test.dart`
captures the complete 16 × 16 neutral widget scene under both Source
and SourceOver. A hard ClipRect limits the layer. Its filter produces
half-alpha red from the already painted opaque blue backdrop, and its
child paints an opaque green marker.

| Sample | SourceOver | Source |
| --- | --- | --- |
| Outside the clip | (0, 0, 255, 255) | (0, 0, 255, 255) |
| Filtered surface only | (128, 0, 127, 255) | (255, 0, 0, 128) |
| Opaque green child | (0, 255, 0, 255) | (0, 255, 0, 255) |

Changing the blend mode changes how the combined filter and child
replace the parent, not how the filter itself computes its source.
SourceOver matches all 256 pinned pixels on Vulkan and GL.
Explicitly running the ignored Source regression fails in the native
backend with `UnsupportedBackdropFilter` before readback. The
reference output and the full native assertion are checked in;
no change to the upstream registration tally is implied.

The implementation must keep the captured destination, apply the
filter to it, paint the child over that filtered source in isolation,
then restore the complete group using Source and the active clip.
Applying Source only to the blur quad, or first painting the child into
the old destination, is not equivalent. Also check empty children,
fractional clips, and a surrounding opacity group before extending
the same path to other destination blend modes.
