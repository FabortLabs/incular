# Image and DecorationImage directionality

All 17 pinned registrations in `widgets/image_rtl_test.dart` passed in
four exact-name batches. The focused native `flutter350_directional_image_paint`
target applies the same arrangements to both a provider-backed Image and
a container with a provider-backed DecorationImage. It compares the
actual source crop, destination rectangles, reflection, repeat clip, and
tile order, not just the configured alignment.

- The source is always the full 16 × 9 image. Unmirrored RTL top-end
  anchor phases the seven repeating tiles at 0, 16, …, 96; LTR and
  mirrored RTL phase them at -12, 4, …, 84 before any transform.
- The repeat clip is the full 100 × 50 rectangle. Only matched RTL
  reflects the draw, around the rectangle's x=50 center. Matched LTR
  adds no reflection.
- Physical center-right alignment paints a single tile at x=84 and
  y=20.5 without matching RTL. Matched RTL first lays it out at x=0
  and reflects it onto the right edge, so only the pixels' handedness
  changes. A single tile doesn't need a repeat clip.
- The same mounted image adds and removes its inherited direction
  requirement, keeps the same element identity and provider pixels, and
  continues to draw at the right edge through the LTR transition.

The three focused native tests and the 27 existing `image_layout` tests
passed. No production image changes were needed.
