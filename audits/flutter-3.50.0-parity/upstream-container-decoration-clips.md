# Container decoration clips

The pinned `widgets/container_test.dart:635` golden registration
passed for a box, custom 2px indicator, stadium, and Flutter logo.
The native control uses the same 100×100 RTL child and 50% yellow
fill. It inspects the retained display list after layout:

- Plain box and logo clips cover (0,0,100,100).
- The stadium includes the center and excludes the corner using its
  actual path, not its bounding box.
- A custom filled ShapeBorder mask uses (0,98,100,2). Resizing to
  70×60 recomputes it to (0,58,70,2).
- Clip surrounds child paint, not decoration paint. No border or
  clipping command is introduced for a default unstroked shape, and
  explicitly foreground shapes paint after the child.
- AnimatedContainer and the ordinary/generated builders accept
  these same decorations without losing the selected clipping path.

The native case is partial: it verifies layout, path containment,
and display-list paint ordering rather than an independent WGPU
pixel golden. The custom strip is expressed as a ShapeBorder, not
through Flutter's arbitrary Decoration/BoxPainter interface.

Forty-nine focused native checks passed. A stale no-op Container
test checked an internal widget type; its replacement checks
separate retained identities, equal content size, and no clip or
border in the actual paint commands.
