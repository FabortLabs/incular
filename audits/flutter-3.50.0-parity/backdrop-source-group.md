# A backdrop filter with Source blend mode

The authored pinned Flutter 3.50.0 `backdrop_source_layer_test.dart`
captures the complete 16 × 16 neutral widget scene under both Source
and SourceOver. A ClipRect limits the layer. Its filter produces
half-alpha red from the already painted opaque blue backdrop, and its
child paints an opaque green marker.

| Sample | SourceOver | Source |
| --- | --- | --- |
| Outside the clip | (0, 0, 255, 255) | (0, 0, 255, 255) |
| Filtered surface only | (128, 0, 127, 255) | (255, 0, 0, 128) |
| Opaque green child | (0, 255, 0, 255) | (0, 255, 0, 255) |

Changing the blend mode changes how the combined filter and child
replace the parent, not how the filter itself computes its source.
The native baseline reported `UnsupportedBackdropFilter` for Source.
The wgpu implementation now seeds an isolated receiving area with
the filtered backdrop, paints the child in it, and restores Source
once through the parent clip. With no painted child it can restore
the filtered texture directly instead of allocating a second group.

All 1,536 pixels of the six reference frames match on Vulkan and GL:
the SourceOver control, Source under a hard clip, Source with an
edge crossing an opaque child, Source with no painted child,
a nested backdrop that must sample the isolated filtered pixels,
and a singular matrix that contributes no filtered pixels.
The fractional green edge is (0, 128, 127, 255), so it does not retain
any of the filtered red. The nested filter sample is
(153, 102, 0, 160), not a sample of the original blue destination.
A singular filter still restores its child, with clear pixels where
it has no paint. Compared with the empty-child case, the 10 × 10
marker scene uses exactly 400 additional cached bytes on both backends.
Other backdrop blend modes and separate platform paths remain open.
These authored tests do not change the original registration tally.

## Multiply and Screen restore the same group

Four additional pinned frames compare Multiply and Screen under both
integer and fractional masks. Multiply restores the opaque green
child as black over blue; Screen restores it as cyan. Their
half-covered samples are respectively (0, 0, 127, 255) and
(0, 128, 255, 255). The final group restore must mix with the original
destination, not separately blend the filtered source and the child.

Vulkan and GL match all 1,024 added pixels, using the same clip-sized
group as Source. These are authored controls; other unverified blend
modes continue to report a typed unsupported effect.
