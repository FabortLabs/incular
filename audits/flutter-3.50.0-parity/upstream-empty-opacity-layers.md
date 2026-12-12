# Childless retained opacity groups

The pinned Flutter 3.50.0 originals at `rendering/layers_test.dart:664`
and :711 passed. Flutter submits no opacity/offset pass without children
and clears its old engine layer when its last child is detached.

The native compositor previously emitted a `PushOpacity`/`PopOpacity`
pair even when the group had no source. Both focused native tests failed
before the fix. Empty opacity now emits no pass at alpha 0, 128/255 or 1.
Detaching the only picture stops the pass immediately while retaining the
opacity layer identity. Reattaching a different picture starts a new
source generation; an earlier published buffer remains immutable.

All 36 native cases passed across the five focused layer, flatten and
box/sliver opacity targets. The initial renderer-neutral fixture did not verify live renderer
resources. The later window-cache control below closes :711.
Flutter's distinct engine-layer object types and its synchronous
layer-field transition at alpha 255 remain separate.

## wgpu raster and isolation control

A focused headless wgpu capture now checks the real pixels, not just
recorded commands. An empty group produces fully transparent output
and no opacity pass. At alpha 128 and 200 the source is isolated and
the resulting pixel alpha is exactly 128 and 200; at 255 the same
source is painted directly without isolation. Going back to 200
isolates again. Removing the last picture produces an empty result
without stale pixels, and rebinding a different picture paints only
the new source placement. All three focused capture checks passed with
a required GPU backend, not a skip.

Capture deliberately gives each image its own short-lived layer caches;
the window source lifetime is checked separately below.

## Retained window source retirement

The exact Flutter :664 and :711 originals passed again. A published
Incular scene now withdraws the retained opacity source when its
last real child leaves, the layer is disposed, or alpha reaches one
and the source is painted directly. A stale child ID is not treated
as a drawable child. Normal changes between fractional values,
offscreen culling and a temporary fade to zero preserve the source
for reuse.

The required-backend Rust test allocates two distinct source textures
through the window renderer's actual preparation routine. At alpha
200 it reuses the earlier 128 source. At full alpha it drops only
that group's cached source before surface acquisition. Returning to
fractional opacity creates a new source entry; detaching its final
child withdraws it again. The unrelated sibling stays cached and the
byte counters drop exactly once. This pairs :711 at scene submission.
The pool can reuse the underlying allocation; we do not claim a
synchronous GPU driver memory free. The test uses a headless GPU
device and deliberately does not present a window.

:664 is a paired scene-submission difference: the pixel and isolation behavior and cache reuse
agree, but Flutter exposes a different fake engine-layer type and
clears its property synchronously in the alpha setter. Incular
retires the cache on rendering the next scene instead. The focused
rendering, partition, and required-GPU tests all passed.
