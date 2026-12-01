# PinnedHeaderSliver physical edges and stacking

The three pinned geometry registrations in
`widgets/pinned_header_sliver_test.dart` (:12, :147, :179) passed.
The mounted native tests use a real scroll position, text-sized headers,
and a lazy list, comparing geometry on both axes and in reverse.

- :147 and :179 match. Consecutive headers occupy adjacent slots.
  Two intervening rows per header scroll behind the pinned stack.
  The final three header bounds remain unchanged after further scroll.
- :12 is a paired mismatch on the horizontal reversed fixture. Its
  transformed top-right x is 800.0001 rather than the viewport edge
  800.0. The live width is 130.00401 px; testing the actual local-to-global
  corner independently confirms this is not an artifact of adding a
  rounded Rect origin to its width. The other three axis/reverse paths
  complete their scroll and reveal checks. The exact assertion is left
  failing in `flutter350_pinned_header_geometry`.

The reversed layout mirrors against a large full content extent before
the viewport applies its translation. That is a precision-risk path,
not yet a verified fix. The separate pinned semantics case is unchanged.
