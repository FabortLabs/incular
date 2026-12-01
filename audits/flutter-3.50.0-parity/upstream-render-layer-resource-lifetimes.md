# Rendering: layer resources and capture

Seven pinned `rendering/layers_test.dart` registrations passed
unchanged. Two native resource-lifetime tests and seven actual WGPU
readback tests passed. The readbacks used software Vulkan, with no
window surface or physical GPU required.

| Original line | Native result |
| --- | --- |
| 383 | Paired difference. Live picture layers expose their actual retained display list. The native tests read and paint those commands, but there is no Dart picture identity string or Flutter raster cache hint pair. |
| 398 | Paired difference. Native diagnostics show the actual command count and generation; there is no mutable Dart EngineLayer field in Incular's renderer-neutral layer descriptor. |
| 429 | Paired difference. Incular's performance diagnostics don't use a Flutter PerformanceOverlayLayer with a mutable overlayRect invalidation flag. |
| 593, 603 | Paired difference. Replacement releases the layer's reference to the previous picture; another reader can keep it alive until drop. Removing the layer releases the new picture. A previously published frame remains usable and still has the original color. Incular doesn't call dispose on a separate Flutter EngineLayer. |
| 630 | Paired difference. Explicit removal retires a native generational layer ID, and stale updates can't alter its replacement. A copied LayerId is not a Flutter handle that decrements a layer refcount on reassignment. |
| 993 | Paired interface difference. Actual WGPU readback tests cover the rasterized families and exclude a placed host-owned surface; Incular has no Dart layer classifier or external TextureLayer type. |

The rasterization comparison is rechecked below.

```sh
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
bash "$r" upstream rendering/layers_test.dart \
  'PictureLayer prints picture, raster cache hints in debug info' \
  'Layer prints engineLayer if it is not null in debug info' \
  'Layer.dispose disposes the engineLayer' 'Layer.engineLayer (set) disposes the engineLayer' \
  'LayerHandle disposes the layer'
bash "$r" upstream rendering/layers_test.dart \
  'mutating PerformanceOverlayLayer fields triggers needsAddToScene' 'Layer types that support rasterization'
cargo test --locked --offline -j1 -p incular-rendering \
  --test flutter350_layer_resource_lifetimes -- --test-threads=1
cargo test --locked --offline -j1 -p incular-wgpu \
  --test flutter350_layer_image_capture --test convex_clip_coverage -- --test-threads=1
```

## Rechecked retained diagnostics and actual performance overlay

A live picture's debug row now shows command count and local generation.
Replacing a picture changes both as appropriate; submitting an identical
replacement changes neither. Removing the picture removes the row, and
no renderer-specific EngineLayer object is fabricated. This pairs the
native inspection surface with the two Dart evidence cases as a difference,
not as exact debug text or Flutter's raster hint policy.

The native performance overlay fixture installs the real runtime overlay,
feeds it presented renderer metrics and moves it by (11,9). Actual
compositor commands place the same panel at the new location, without
changing its size, running layout or repainting its content. Flutter
marks its dedicated PerformanceOverlayLayer for scene submission instead.

Eight exact Flutter registrations and 23 focused native checks passed,
including parent edges, picture identity, live overlay paint, and unwanted
stale paint. The additional detach ownership observations are in
[Retained layer traversal and topology](upstream-layer-topology.md).

## Rasterization and native host surfaces

The exact Flutter :993 registration passed. Incular captures actual Vulkan
pixels for retained offset and opacity, rect/rrect/superellipse clips,
foreground Gaussian blur, backdrop blur, color filtering, shader masking,
and a two-texel uploaded RGBA image. The checks verify expected coverage,
transparent neighbors, the backdrop transition, filter colors, and exact
texture samples rather than a list of declared class names.

A real mounted Runtime separately creates and places an acknowledged
host-owned platform view, with actual WGPU readback of its frame. The
blue framework sibling is present in the capture; the platform view's
region is transparent and remains the host's responsibility. This
validates the separation from WGPU, not a physical native view host.

Flutter exposes a per-layer classifier, including an external texture
type. Incular uses a different capture interface and tested uploaded
image textures, not a Flutter external TextureLayer. The comparison
therefore records an interface difference, with seven required-backend
native captures passing.
