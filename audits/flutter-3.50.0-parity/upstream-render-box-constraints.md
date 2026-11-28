# RenderBox constraints and transformed dry geometry

The pinned `rendering/box_test.dart` tests passed. Exact sites **85,
316, 433, 450** are paired:

- The root with a gradient and three shadows occupies all 800 by 600
  logical pixels.
- A stretching vertical flex gives its padded child full width, then
  the 50-pixel insets leave a 700 by 100 decorated child at (50, 50).
- A 200-pixel overflowing child reports its full intrinsic size in
  the overflowing axis and zero in the other, for both minimum and
  maximum queries.

The two overflow cases originally returned no intrinsic result in
Incular. The maintained constraint mapper now transforms the query's
cross-axis maximum without capping the intrinsic result itself. It
also drives dry size and baseline placement without replacing cached
live geometry. A neutral pinned probe and native test verify the
changed wrap width and the center-aligned baseline formula.

Site **349** remains partial: the empty decoration lays out at (10, 10)
with size 780 by 580 and paints no fill; the materialized Dart debug
tree text is not reproduced. The six focused box cases and eleven
adjacent transform checks passed. A wider targeted flex test exposed
a separate empty SizedBox.expand intrinsic gap in its layout builder.
