# Reversed shape-border interpolation

The pinned `painting/shape_border_test.dart:61` case passed. It checks the
Dart runtime classes chosen by both of Flutter's interpolation entry points.
Incular's now-separate outlined API and general shapes share the same
dispatcher, but use different internal representation classes from Dart;
this remains a paired difference.

The focused native comparison runs all 25 pairs of rounded rectangle,
stadium, circle, oval, and star. At 0.25 forward and 0.75 in reverse the
same category of intermediate geometry is used. The outlined and general
entry points return the same forward path, and the outlined side agrees
with the reversed result. Their public containment
results agree on a grid in both a landscape rectangle and an offset
portrait rectangle. This compares outline geometry, not rendered pixels.
All eight native shape-border interpolation cases passed, along with five
adjacent tests for default sides and intermediate geometry. The additional
typed directional control holds the 3-pixel interpolated side constant
while resolving the rounded start corner independently in LTR and RTL.

The pinned authored `outline_interpolation_raster_test.dart` and native
`flutter350_outline_interpolation_raster` paint all 25 pairs on white, in
landscape and portrait, at 1× and 2×. Each backend compares 896,000 pixels
against its own reverse interpolation byte for byte. Both preserve every
pixel, every solid red center, and every untouched white tile corner. No
black default border or other non-fill color appears, including at the
antialiased edges. The native capture uses mounted decorations and real
wgpu/Vulkan readback. This verifies reciprocal painting within each backend,
not full cross-renderer agreement on contour coverage.
