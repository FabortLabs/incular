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

## Empty expanding boxes inside constrained flex

The follow-up replaces the empty expanding box's layout-builder
fallback with ordinary retained box constraints. Under loose bounds
of 180 by 90 it now fills both axes in live and dry layout, while
its intrinsic sizes in both axes are zero. Updating the same box to
40 pixels with an expanding height keeps its render object and
measures 40 by 90. The pinned authored control
`empty_expanding_sized_box_test.dart` and real native layout agree.

The previously failing focused flex control now passes: the fixed
child can overflow and the later Flexible still receives zero
main-axis budget. Finite expansion no longer rebuilds a layout
descriptor, and the focused preview diagnostics still identify
unbounded expanding axes. This does not compare the separate
Flutter debug failure for an unbounded expanding box outside a preview.

## Missing geometry versus a real zero-size result

The unchanged :349 original passed again. Before layout, pinned Flutter
reports missing constraints and missing size on the empty decoration,
not a zero-size result. Incular's inspector previously reported its
arena's initial zero placeholder as measured geometry. The read-only
inspector now omits size, offsets, bounds, and layout details until
the first successful layout, while preserving genuine measured zero
under loose constraints.

The same mounted decoration then reports the tight 780 × 580 size
at (10, 10), its padding parent, zero border width, and no fill. It
keeps its render ID, no child, and no paint commands. Incular uses
typed mounted diagnostics rather than Flutter's detached text dump and
does not expose its ImageConfiguration diagnostic leaf. This is a
paired diagnostic difference. All 42 focused native checks passed.
