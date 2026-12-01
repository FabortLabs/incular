# Layout-built OverlayPortal content

All seven originals in `widgets/overlay_layout_builder_test.dart`
passed against the pinned checkout.

- **:12 and :223:** A real Overlay host gives the builder an 800×600
  theater and reports a painted anchor at (10,20). Its 40×50 child
  paints as 80×200 after an anisotropic (2×,4×) transform, with both
  top-left and omitted alignment. The native regression verifies the
  exact matrix, no pending initial frame, and no new builder call on an
  idle frame. The :12 comparison is partial because the API exposes
  painted bounds but not the child's unchanged local size separately.
- **:87:** The same open anchor changes from 40×50 to 123×321 in the
  next frame. Its location stays (10,20).
- **:138:** A stable builder reads the new state after the portal
  rebuilds with unchanged layout info. Actual display-list paint
  changes from `0x12345678` to `0x87654321`; the old color is gone.
- **:182:** A directly returned `Positioned` now produces bounds
  (123,37,12,23), not the previous full-overlay (0,0,800,600).
  Its layout data is interpreted by the overlay's own stack rather
  than by the portal anchor's stack.
- **:277:** A shrink-sized placeholder for each absent widget yields
  a zero-size anchor at (10,20) and a full-size overlay. Native uses a
  widget value for the empty place rather than a nullable builder
  return.
- **:315:** Flutter rejects a layout portal under an unlinked
  compositor follower in layout. Incular permits that tree and
  delivers the overlay size; the no-error behavior is a paired
  difference, not a claim about linked followers.
