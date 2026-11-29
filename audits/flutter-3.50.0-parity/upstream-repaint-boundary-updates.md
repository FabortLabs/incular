# Nested and moved repaint boundaries

Both pinned `rendering/repaint_boundary_test.dart` cases (13 and 32)
passed. The native empty-content counterpart of case 13 mounts two
nested retained repaint boundaries alternating with three opacity
nodes. It flushes layout, paint and semantics through the three
updates at 0.9, 0.8 and 0.7. Both boundary elements and render IDs
stay stable. A separate painted control also verifies the order
and number of changing opacity scopes in the published display list.

Case 32 stays partial. The native fixture invalidates paint under a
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
passed. The fourth original, the assertion against a custom
RenderBox replacing a repaint boundary's own layer, ran on Flutter
only. The Rust inspection API does not let a painter replace that layer.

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
