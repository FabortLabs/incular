# Showing and hiding an overlay preserves its anchor's paint

The unchanged Flutter 3.50.0 originals at `overlay_portal_test.dart:1354`
and `:1372` both passed. The tests stop after layout, before paint, and
verify that toggling the portal invalidates the overlay rather than its
ordinary child.

The native tests check the same phase separately for opening and
dismissing a retained full-view portal. The overlay's repaint boundary is
initially clean, becomes dirty after layout, then clears after painting.
Its anchored CustomPaint stays clean and retains the same element. Its
painter runs exactly once, even after the second frame, and the real
display list gains or loses exactly one uniquely colored popup rectangle.
