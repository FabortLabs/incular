# Diagnostic banner corner geometry

All 14 pinned originals in `packages/flutter/test/widgets/banner_test.dart`
ran unchanged. The first eight placement cases and both zero-area
cases are paired in this batch.

The [native test](../../crates/incular-runtime/tests/flutter350_banner.rs)
mounts each of the four locations in both layout directions, then
repeats them with both message directions. It checks the real retained
translation immediately before the fill, the signed 45-degree
rotation, and the exact local rectangle from (-40, 28) to (40, 40).
The top placements anchor at the viewport edge; bottom placements
include the pinned inset of 40 plus 12 divided by square root of two.
The message direction never changes that geometry. Both the bare
banner and the checked-mode wrapper stay zero-sized under zero-area
constraints without a layout or paint error.

The default and custom shadow cases are independent from this geometry
batch. No claim about a separate BannerPainter lifecycle is made.
