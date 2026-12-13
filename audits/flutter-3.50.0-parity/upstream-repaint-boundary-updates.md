# Nested and moved repaint boundaries

Both pinned `rendering/repaint_boundary_test.dart` cases (13 and 32)
passed. The native empty-content counterpart of case 13 mounts two
nested retained repaint boundaries alternating with three opacity
nodes. It flushes layout, paint and semantics through the three
updates at 0.9, 0.8 and 0.7. Both boundary elements and render IDs
stay stable. A separate painted control also verifies the order
and number of changing opacity scopes in the published display list.

Case :32 is a paired interface difference. The native fixture invalidates paint under a
boundary, moves it from a top-level Stack to a 50-pixel padding wrapper
before the next layout, and verifies the original render ID, new origin,
and new paint rather than stale content. This covers retained invalidation
and reparenting, not Flutter's explicit render-object compositing-bits
invalidation method.

## Independent compositing layers

The pinned originals :47, :54 and :61 pass. The retained diagnostics
now expose the actual independent layer of a mounted element rather
than its internal placement transform or recorded picture. An empty
repaint boundary owns an OffsetLayer counterpart (a translation layer);
an ordinary empty box under the same surrounding opacity owns no
independent layer. A non-boundary node that creates an opacity effect
owns that Opacity layer, not a translation boundary.

The native tests inspect the real published layer kinds and the
0–255 opacity quantization. All five focused native repaint tests
passed. The fourth original compares the ownership guard below.

### Boundary ownership when a painter fails

The exact :68 original and the authored pinned
`repaint_boundary_layer_ownership_test.dart` both passed: assigning
an OpacityLayer to a boundary fails, the framework OffsetLayer remains
owned, and the corrected painter succeeds on that same layer.

Incular's painter cannot assign a render object's layer; it returns a
display list. The mounted counterpart returns an invalid opacity pop,
which is reported once and removes only that painter's draw. The
child's separate alpha-50 effect still paints, the old picture does
not leak, and a valid retry draws the new color with the original
boundary and effect layer IDs. All 11 focused native checks passed.
This is a paired mismatch of the extension and error APIs, not a claim
that the Rust painter can attempt Flutter's direct assignment.

## Changing paint isolation on a live render

Pinned `rendering/proxy_box_test.dart:681,790,811,832` and
`rendering/object_test.dart:497` passed by exact name. A conditional
boundary exposes the same retained widget and child before, during, and
after isolation. Activating it paints the surrounding region and child,
then owns a real independent transform layer. Refreshing that layer
recomposes without repainting either painter or changing the layer ID.
Disabling it retires the layer and paints the same content into the
enclosing region. No transition performs another layout, changes
visual output, or adds a paint picture to the conditional wrapper.

The focused Rust fixture checks the actual paint counts (1, 2, 2, 3),
pending state, layer identity, and live layer retirement. It also queues
paint before and after removal, queues a compositor refresh before
removal, and queues both operations before removal. All orders settle
without an exception, lost content, or an old live layer. Six focused
tests passed, including unchanged static flow and layer-disposal controls.

Disabling a conditional boundary and removing its render before the next
frame invalidates both the old layer and the queued composited update,
without invoking its removed child painter. This covers
`rendering/object_test.dart:468`. The 50-pixel relocation fixture now
also carries a real pending layer refresh through reparenting. It keeps
the original layer ID and consumes the request on the next frame. That
still does not implement Flutter's distinct compositing-bits traversal.

### Moving a pending boundary into and out of opacity

A pinned authored probe dirties compositing bits and paint, moves a
12 × 13 boundary under 50px padding and half opacity, then moves it
back after invalidating compositing bits again. Both trips preserve the
render and offset layer. The new opacity parent has a real alpha-128
layer, and it detaches on the return trip.

The native counterpart queues the pending layer refresh before both
moves, checks the same render, layer and origins, and reads the actual
paint commands. Only black under alpha 128 appears at the padded
position, and only white without opacity appears after the return.
Both probes and all seven focused native repaint cases passed. The two invalidation APIs are distinct. This test also guards opacity-layers;
the exact painted-footprint comparison below completes the pairing.


## Exact pixels when a pending boundary moves

The unchanged :32 original and an authored pinned capture both passed.
Starting with a 16 × 16 blue picture, the still-live repaint boundary is
moved to (50, 50) and becomes red, then returns to (0, 0) and becomes
green. All 14,400 pixels of each frame are checked: only the intended
picture is opaque, without a border or any stale paint at its old position.
The boundary reuses its render and layer through both moves.

The actual WGPU Vulkan capture matches every pinned pixel. In Rust the
pending composited-layer refresh is consumed on both moves; this is not
a reproduction of the separate, externally settable Dart compositing bit.
Software Vulkan was used for native GPU API validation.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe boundary_reparent_pixels_test.dart
INCULAR_WGPU_REQUIRE_GPU=1 WGPU_BACKEND=vulkan cargo test --locked --offline -j1 \
  -p incular-desktop --test flutter350_boundary_reparent_pixels -- --test-threads=1
```
