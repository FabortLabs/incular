# DraggableScrollableSheet drag routing

Pinned `widgets/draggable_scrollable_sheet_test.dart` passed :77 and
all six platform variants of each of the four drag registrations.
The mounted native comparison is
`incular-runtime --test flutter350_draggable_sheet_geometry`.

- :77: changing scrollbar behavior during a live drag does not throw,
  detach the sheet, or abandon the drag; both directions of the update
  are observed by the native builder and the sheet continues shrinking.
  Flutter's mechanism swaps out a ScrollPosition, while Incular
  retains its ScrollController identity. Recorded as an observable
  position-lifecycle mismatch despite the matching user interaction.
- :172: a partial upward drag brings row 31 into view without consuming
  the background button's taps or moving the inner scroll position.
- :193: a 325 px downward drag collapses a half-height sheet to the
  25% limit, hiding row 21 without losing the leading item.
- :206: the 30-row list fits after the sheet grows, yet the next drag
  shrinks it again and hides row 29. Incular previously ignored this
  drag because the fitted list had no scroll range. The sheet position
  now adds the same always-scrollable fallback as Flutter while still
  respecting an explicit NeverScrollable choice.
- :225: the same two-move test drag expands the sheet to its parent
  bounds, covers the button, and changes row visibility. A reverse
  drag makes the background tappable again. The sample which hits the
  sheet's cap is spent on sheet extent, rather than retroactively
  applying a remainder to the inner list.
