# Rendering: PaintingContext layer reuse

Seven unchanged registrations from Flutter's `rendering/object_test.dart`
passed. Flutter paints a custom render object twice, passes its old layer
back to the requested painting operation, and checks type and identity.

The matching Incular fixture mounts real widgets, lays out and paints the
retained scene, changes the effect and its child's color, and paints again.
It requires the new paint to replace the old paint, verifies the effect
layer's actual updated parameters and owned scene content, and compares the
two generational live layer IDs. The lower-level Flutter context supplies its
old layer explicitly; Incular's mounted render object owns that handle.

| Original line | Verified retained stage | Disposition |
| --- | --- | --- |
| 263 | Hard-edge rect clip, new bounds | Paired match |
| 280 | Antialiased rounded-rect clip, new size and radii | Paired match |
| 298 | Antialiased rounded-superellipse contour, changed size and corners, retained path-clip identity | Partial: no separate `ClipRSuperellipseLayer` runtime type |
| 316 | Antialiased path clip, changed path bounds | Paired match |
| 334 | Color filter, changed blend tint | Paired match |
| 350 | Affine transform, changed translation | Paired match |
| 367 | Opacity, changed 8-bit alpha and freshly painted child | Paired match |

All seven focused native tests passed. Six rows count as paired.

```sh
r=audits/flutter-3.50.0-parity/run-reference-linux.sh
bash "$r" upstream rendering/object_test.dart \
  'PaintingContext.pushClipRect reuses the layer' \
  'PaintingContext.pushClipRRect reuses the layer' \
  'PaintingContext.pushClipRSuperellipse reuses the layer' \
  'PaintingContext.pushClipPath reuses the layer' \
  'PaintingContext.pushColorFilter reuses the layer'
bash "$r" upstream rendering/object_test.dart \
  'PaintingContext.pushTransform reuses the layer' \
  'PaintingContext.pushOpacity reuses the layer'
cargo test --locked --offline -j1 -p incular-widgets \
  --test flutter350_painting_context_layers -- --test-threads=1
```

## Composition callback timing

`rendering/object_test.dart:480` passed unchanged. The original
registers from a paint callback and observes the exact owning layer on
scene composition, never at registration. The native test registers on
the root while the scene is being assembled, records and attaches a
real picture without invoking the callback, then publishes the scene.
The callback receives exactly that root once; the flattened scene
contains the correct painted rectangle. This is a paired match.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream rendering/object_test.dart \
  'Add composition callback works'
cargo test --locked --offline -j1 -p incular-rendering \
  --test flutter350_layer_composition_callbacks -- --test-threads=1
```
