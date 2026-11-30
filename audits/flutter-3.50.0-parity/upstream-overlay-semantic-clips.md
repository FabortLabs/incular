# Overlay anchor and popup accessibility bounds use separate clips

The unchanged `widgets/overlay_portal_test.dart:3149` passed.
The original clips the 10-pixel anchor row at the bottom of the
outer list, leaving 5 pixels. Its popup has a separate 10-pixel
list viewport and a 3-pixel spacer, leaving a 7-pixel label.
Flutter reports local rectangles and a translate-by-3 transform
for the popup label.

The mounted native counterparts initially reported both labels at
their full 800 × 10 size. Their world origins were already
correct: (0, 595) for the anchor and (0, 3) for the popup. The
retained semantics pass now intersects a partly visible label
with its own viewport's painted area. The exact heights are
5 and 7, with the original world origins and one visible node
per label. The fixed-height labels avoid depending on host font
discovery for the ten-pixel row geometry.

An edge touch is not a positive-area intersection. Cache-only
offscreen semantics therefore retain their original nonzero
geometry and existing visibility policy instead of collapsing
to zero height. The separate offscreen anchor/popup, keep-alive,
scroll and clip controls all still pass. Sixty focused native
cases passed; the renderer and pointer clips were not changed.
