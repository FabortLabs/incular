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

## Independent shadow mask, foreground, and ownership

The pinned :249, :279, and :319 originals also pair. The banner and
WidgetsApp's default debug wrapper paint the same rectangle and mask.
The host can still opt out. The nominal black default has alpha 127
and blur radius 6; the green override keeps radius 8. With the
embedded Flutter test face, the paragraph starts at (-40, 29).
The child's picture stays behind the mask, fill and foreground text.

Previously the retained drop shadow sampled the banner fill and
glyphs, which made the mask depend on their color and transparency.
It now blurs an independent rectangle. The shadow's offset and spread
are ignored because the pinned painter calls BoxShadow.toPaint and
draws at the unchanged banner rectangle. A zero-radius shadow has no
filter and a transparent shadow owns no mask layer.

The [paint probe](reference-probes/test/banner_shadow_mask_test.dart),
[pinned raster probe](reference-probes/test/banner_shadow_pixels_test.dart),
and [real WGPU readback](../../crates/incular/tests/flutter350_banner_shadow_pixels.rs)
check the transparent-fill control, identical raster output before and
after changing cast offset/spread within each renderer, painted pixels
on the correct side of the diagonal mask for all four blur styles, and
no tint elsewhere. These use corresponding pixel assertions rather
than claiming bit-for-bit equality across different renderers.

The :304 standalone BannerPainter memory event is a paired mismatch.
Incular does not expose a separate painter allocation object. The
mounted native comparison measures real compositor layer counts and
verifies that every mask, blur, and composition layer is released on
unmount for all four styles. It does not claim to emit Dart painter
creation/disposal events.
