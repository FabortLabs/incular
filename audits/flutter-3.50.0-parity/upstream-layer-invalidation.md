# Retained layer invalidation and follower effects

Five original Flutter rendering layer cases pass. The two propagation
tests (:47, :93) expose Flutter's exact per-layer dirty bits. Incular
instead publishes a whole display-list buffer and separately reuses
isolated sources. A nested native test mutates each of two leaves, one
at a time: both generations on its ancestry change, the sibling sources
keep both their generations and extents, and writing the same picture
again keeps the published buffer. These are paired contract differences, not a claim that Incular
implements Flutter's dirty-bit traversal.

The follower case (:156) is a paired difference: Incular resolves followers on
every flatten but does not expose Flutter's dirty bit. An authored
Flutter pixel test moves only a target ancestor, leaving the follower,
its opacity and the source extent unchanged. The initial and final
captures show the bright tile moving 50 pixels and leaving no ghost.
The first native invalidation run found that the new paint position
was correct but both generations were 2768581709341507937, because
the stationary leader object had not mutated. Effect-source keys now
include the resolved transform and dimensions for this scene's
publication. An unrelated view sharing the same LayerLink cannot
invalidate the local unlinked fallback.

The native WGPU test retained the actual offscreen-source cache across
frames and read back pixels. Both sample pixels switched as expected;
the move incurred one miss, and unchanged frames on both sides hit the
cache. This was tested on software Vulkan, not used as a hardware
performance claim. All 22 focused native compositor tests also passed.

Picture mutation (:408) is a paired difference: paint changes republish, but the
GPU raster cache hints do not have native equivalents. The exact
supported-layer list (:993) remains open after its reference run:
the native layer representation does not yet expose the same
rasterization eligibility decision, especially for platform views.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream \
  rendering/layers_test.dart \
  'updateSubtreeNeedsAddToScene propagates Layer.alwaysNeedsAddToScene up the tree' \
  'updateSubtreeNeedsAddToScene propagates Layer._needsAddToScene up the tree' \
  'follower layers are always dirty' 'mutating PictureLayer fields triggers needsAddToScene' \
  'Layer types that support rasterization'
bash audits/flutter-3.50.0-parity/run-reference-linux.sh \
  probe follower_retained_source_pixels_test.dart
cargo test --locked --offline -j1 -p incular-rendering \
  --test flutter350_layer_invalidation --test flutter350_layer_topology \
  --test flatten_reuse -- --test-threads=1
INCULAR_WGPU_REQUIRE_GPU=1 cargo test --locked --offline -j1 -p incular-wgpu \
  --features vulkan --lib follower_source_cache -- --test-threads=1
```


A fresh required Vulkan check confirmed one source-cache miss after
moving the follower and no extra miss at unchanged positions. The native
picture and ancestry tests plus eight exact pinned Layer registrations
were rechecked in the retained-layer audit. The broad raster classifier
case :993 still needs separate coverage.
