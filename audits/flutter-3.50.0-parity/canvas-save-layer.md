# Flutter 3.50.0 Canvas saveLayer

This is a pinned reference probe, not native parity evidence or an original
upstream registration. Eight complete 16 × 16 straight-RGBA frames are stored
in order in `reference-probes/fixtures/canvas-save-layer/save-layer.rgba`.
The probe independently asserts decisive pixels before writing the fixture.

| Frame | Observed Flutter behavior |
| --- | --- |
| 0 | Red and green overlap inside the group. The outer alpha 128 applies once, including at the green overlap. |
| 1 | A 4 × 4 bounds hint constrains the translucent source-over group. A later white draw outside the hint remains visible after restore. |
| 2 | The same bounds also constrain an otherwise default, opaque source-over group. |
| 3 | Source blend replaces the full existing destination; red stays opaque and everything else becomes transparent. |
| 4 | With a previous hard clip, restoring an empty Source layer clears only that clip. |
| 5 | Source blend ignores the narrower bounds hint; red extends outside it and the rest of the existing clip clears. |
| 6 | Two nested alpha-128 layers apply once each. Red over blue becomes RGBA (64, 0, 191, 255). |
| 7 | A half-alpha green SourceIn color filter applies to the isolated group, not to the outer blue paint. |

## Native source-over opacity subset

`Canvas::save_opacity_layer` implements the source-over, unfiltered
subset. Native wgpu Vulkan and GL matched complete frames 0, 1, 2, and 6.
The same recorded list was replayed twice in one capture, once reflected,
with separate source textures. Plain rect-only groups with no bounds
allocate only around their painted extent; other unbounded groups use the
prior target clip. Allocations may be recycled after submission, but
Canvas source pixels are not reused across occurrences or frames.

## Layer-wide color filters

Native `Canvas::save_layer` also accepts a layer-wide color filter in
source-over mode. Frame 7 and five additional frames in
`reference-probes/fixtures/canvas-save-layer-filters/filtered-layers.rgba`
check the distinction between SourceIn, which preserves input alpha,
and Source, which replaces input with opaque green even at layer opacity
zero. The layer opacity is applied **before** the filter. A filter that
changes transparent black ignores the supplied hint and can color the full
previous clip, even when the group recorded no draws. The renderer clears
the empty isolated target when such a filter needs transparent input.

## Destination replacement and blend coverage

Native captures now match frames 3–5 and five additional Source frames.
The additional checks cover clearing an empty prior clip, source paint over
an antialiased intersection and subtraction, and a filtered translucent
source. Fractional clip coverage interpolates the result of the blend
against the old destination. Scaling only the source would incorrectly
discard destination pixels in a partially covered row.

The twelve `canvas_save_layer_blend_modes_test.dart` frames check the same
narrow layer hint with different restore modes. Clear, SourceIn, DestinationIn,
SourceOut, DestinationAtop, and Modulate affect the whole prior clip, since
a transparent source can change the destination. Multiply, DestinationOut,
Plus, SourceAtop, and Screen keep the narrow hint. Destination changes
nothing. The full native captures match the pinned frames on Vulkan and GL;
these probes do not cover every mode, filter, platform, or transform.

```sh
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
INCULAR_CANVAS_SAVE_LAYER_OUTPUT=/existing/output/directory \
  bash "$r" probe canvas_save_layer_test.dart
```
