# Canvas rounded rectangles and cutouts

Two pinned Flutter 3.50.0 probes and eight focused wgpu Vulkan tests
passed. These cover authored engine API cases, without advancing the
framework registration denominator.

- A rounded rectangle fills or strokes according to its paint.
- The double-rectangle fill leaves the inner region clear; stroking
  draws both boundaries. A hole touching the outer edge leaves no
  thin filled border there. When the strokes coincide, alpha 96 is
  applied once, not twice.
- Identical rectangles cancel the fill but retain one stroke.
  An empty inner rectangle simply paints the outer one.
- If the inner bounds extend outside the outer bounds, neither fill
  nor stroke paints any pixel. The narrower bounds check does not test
  the rounded corner itself: an inner rectangle within the outer box
  can toggle pixels in that corner by the even-odd rule.

Native drawing reuses the analytic single fill and retained path
commands for the compound outlines. The transparent-frame and
translucent-overlap checks are exact. Other pixel comparisons use
specified interior/clear samples and do not claim identical fringe
alpha across rasterizers.
