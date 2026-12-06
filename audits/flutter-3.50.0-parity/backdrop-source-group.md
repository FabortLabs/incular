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

## Parent opacity fades the restore, not the destination

The pinned `backdrop_parent_opacity_test.dart` wraps the filter and its
child in `Opacity(0.5)`, with the opaque blue background outside it.
Flutter applies opacity to the already assembled group before restoring
with the requested blend mode. In Source mode the green child stays
green with alpha 128; it is not mixed into the old opaque blue by a
second SourceOver operation. Multiply instead uses the old blue as
its destination and yields (0, 0, 127, 255) at that child pixel.

The baseline Incular frame left a blue strip where the half-alpha
Source result should replace it. A single isolated backdrop group
now accepts the inherited opacity on restoration, and paints its
filter and child at their original opacity internally. The ordinary
opacity-isolation path remains in place for additional sibling draws.
Both complete 16 × 16 frames match Flutter on Vulkan and GL.

### Overlapping sibling under parent opacity

A separate control places an opaque yellow sibling above the filter's
green marker inside the same half-opacity group. In pinned Flutter,
both Source and Multiply keep the clip-wide filter visible at (4, 4),
with (64, 0, 191, 255). The sibling covers the green marker and the
outer group fades it once, producing (128, 128, 126, 255) at (8, 7).
The Vulkan and GL Source baselines first differ at (3, 3):
(0, 0, 255, 255) instead of (64, 0, 191, 255). The opacity target was
cropped to the small painted marker and sibling, omitting the rest of
the receiving clip. Isolated source bounds now include an active
backdrop's receiving clip. Disabling the filter restores ordinary
picture-derived bounds.

The pinned color-matrix sampling control independently varies the
ancestor background (opaque blue, half-transparent blue, transparent)
and compares Source, SourceOver, and Multiply. The filter samples the
earlier sibling inside the isolated group, not the outside background.
Expanding the backing does not seed it with ancestor pixels.

The [byte-opacity restore](opacity-restore-rounding.md) also fixes
the separate rounding difference confined to the opaque yellow marker
(previously blue 127 on wgpu instead of Flutter's 126). The backdrop
test now checks the two complete overlap frames without exclusions.
These are supplemental probes. No extra original registration receives
credit.

## Unclipped backdrop under isolated opacity

With no explicit finite clip, the receiving bounds are the viewport,
not the filter child's or sibling's picture bounds. Flutter's two
16 × 16 controls produce (64, 0, 191, 255) at (0, 0); the previous
directly flattened Vulkan scene left that pixel opaque blue. A layer
snapshot already supplied a cull rect and could hide this regression.

The wgpu opacity group now expands to include its active receiving
extent. The transparent-window composition path also preserves the
full target for an unclipped backdrop instead of shrinking the frame
to unrelated paint bounds. A difference clip subtracts pixels but
does not make the remaining area finite. Bounded and disabled stages
do not trigger this full-target rule. These are supplemental probes.

Both full frames match the pinned captures on Vulkan and GL. Growing
the target from 16 × 16 to 24 × 20 with the same retained scene also
paints the newly reachable area, replacing the now-too-small opacity
backing without remounting its layers.

## A bounded backdrop on a transparent surface

In the pinned `backdrop_transparent_surface_clip_test.dart` fixture,
both SourceOver and Source paint the full 10 × 10 receiving clip on
an otherwise transparent 16 × 16 surface. The 3 × 4 green child is
not the output boundary. Previously the native composition chose just
that child's rectangle; the first missing pixel, (3, 3), was clear
instead of Flutter's (255, 0, 0, 128).

Transparent-surface promotion now includes the active receiving clip
in addition to the ordinary scene draw bounds. It tracks nested
transformed clip intersections; a difference clip leaves the conservative
extent unchanged. The production path still uses a tight 10 × 10
target, not the whole 16 × 16 surface. Including its transparent
exterior, all 512 pixels match on Vulkan and GL. The separate scope
controls also verify restoring an open target after both clips pop.

With the same retained clip, child, and filter, the 10 × 10 clip
moves from (3, 3) to (1, 4) above the unmoved marker. The old-only
edges clear and newly covered edges appear. Disabling the filter
leaves just the marker; reenabling restores the moved clip without
resurrecting pixels at its former location. Across both modes and
four successive states, all 2,048 pixels agree on Vulkan and GL.
