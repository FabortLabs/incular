# Keep the visible carousel page when inserting before it

The pinned Flutter `widgets/scroll_activity_test.dart:128` registration
passes unchanged. The native counterpart uses a `PageView::builder`,
a retained controller, touch drags and a tap handler, and the same
two-stage post-frame index correction without changing the user's
current page. It builds each page with its original numeric key
(the last sentinel page remains unkeyed).

The test checks actual painted page identity after all 18 interactions.
Both go from pages 1–5 to the sentinel page 100, continue showing it
through two insertions, then return through pages 5, 4, 3, 2, 6, 7, 8,
and 1. An insertion on page 1 leaves it in place; the next drag shows
new page 9. No implementation change was required.
