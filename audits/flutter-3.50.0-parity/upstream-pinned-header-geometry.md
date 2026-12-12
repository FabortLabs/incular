# PinnedHeaderSliver physical edges and stacking

The three pinned geometry registrations in
`widgets/pinned_header_sliver_test.dart` (:12, :147, :179) passed.
The mounted native tests use a real scroll position, text-sized headers,
and a lazy list, comparing geometry on both axes and in reverse.

- :147 and :179 match. Consecutive headers occupy adjacent slots.
  Two intervening rows per header scroll behind the pinned stack.
  The final three header bounds remain unchanged after further scroll.
- :12 now matches on all four axis/reverse configurations. The
  reversed horizontal fixture previously reported transformed top-right
  x = 800.0001 rather than exactly 800.0, with a live measured width
  of 130.00401 px. This was also observable through local-to-global,
  not just from adding a rounded Rect origin back to its width.

The reversed viewport previously rounded a large mirrored content
position before translating it back to the viewport edge. Reversed
pinned slots now retain the fractional placement in the existing
affine paint precision until it reaches viewport space; forward and
ordinary child placements are unchanged. The exact regression passes
without relaxing its coordinate assertion. The focused fractional
control additionally verifies that a pointer tap and semantic tap
at the last representable interior x reach the header, while x = 800
does not, at three scroll positions. This comparison does not claim
GPU rasterization or change the separate pinned semantics row.

Forty-one focused native geometry, hit, semantics, and adjacent
viewport checks passed.
