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

The exact original was rerun to generate and independently verify
four 100×100 Linux goldens. The native test mounts all four scenarios
and compares the real wgpu readback. Box and custom strip each match
all 10,000 pixels. The strip's square-cap line is represented by its
identical two-pixel filled footprint through ShapeBorder.

The stadium differs at only (97,34), (97,65), (34,97) and (65,97):
wgpu covers those radius-inside pixel centers, while the reference
leaves them transparent. The logo has 561 differing pixels inside its
decoration paint, with no child coverage difference. Its native pixels
are identical with and without the rectangular clip. The selected
regression tests enforce those boundaries, so an added border, expanded
mask, or clipping of unrelated paint fails independently of the known
logo raster difference. This is a paired difference, not a four-image
exact match. All nine selected wgpu checks passed.

Forty-nine focused native checks passed. A stale no-op Container
test checked an internal widget type; its replacement checks
separate retained identities, equal content size, and no clip or
border in the actual paint commands.
