# SelectableRegion mouse and touch transitions

All thirteen previously open cases in the original
`widgets/selectable_region_test.dart` group passed on pinned Flutter.

- Two mouse drag movements retain the first content anchor and move
  only the selected extent (:233). A mouse activation collapses that
  range and holding the mouse does not select a word (:715/:960).
- A double mouse or touch activation selects the complete word under
  the pointer (:272/:302). A drag without a touch hold does not select
  text. A 500ms hold selects the word; dragging afterwards extends by
  whole words; pointer cancellation keeps the selection and emits no
  cleared-content notification (:385/:751/:859/:891).
- On a real mounted paragraph, both handles mount at the two outer
  selection edges (:356).
- Covering the selected region with a declarative foreground page
  leaves the retained tree valid (:329). A 90px wheel scroll in the
  enclosing view keeps the prior selected text and range (:919).
  A zero-sized region mounts and lays out as zero (:989).

The Flutter spy cases above are partial where native verifies selected
range, content notifications or handles on a real paragraph rather
than dispatching identical event objects to a user-rendered selectable.

The existing Android build-order :6768 also ran again. It found a
native toolbar constructed before the two selection handles. Both
accessories now share a retained owner and ordered sibling slots:
the handles build first and remain below the toolbar. The exact
three-callback order passes again, along with 36 neighboring native
selection, overlay, and layout checks.
