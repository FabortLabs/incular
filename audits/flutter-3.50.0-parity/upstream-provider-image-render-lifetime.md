# Decoded provider image paint and lifetime

The unchanged widget registrations at `widgets/image_test.dart:60,
952,997,2681,2721` passed on the pinned Flutter runner.

- **60:** A pending first provider completes. A later update replaces
  the source at the same time that a nested frame child is rekeyed.
  Each first frame reaches the builder with index zero, and the real
  painted resource changes from the original 10 × 10 pixels to the new
  100 × 100 pixels without submitting a stale frame.
- **952, 997:** Switching to an already-completed provider paints its
  resource on the next frame, without an empty intermediate image.
  Swapping two ready providers in unkeyed slots updates the actual
  retained raster dimensions and the resource painted in each slot.
- **2681:** A labeled, mounted 100 × 100 provider image paints in a
  50 × 50 box at DPR 3. The exact first diagnostic is `test.png`,
  decoded 100 × 100, display 150 × 150; a frame without a repaint does
  not issue another report. Provider frame labels are now propagated,
  independently of widget-level overrides, and a gapless swap does
  not relabel the old image before the replacement pixels arrive.
- **2721:** After unmount the mounted observer is released and the
  external stream keeps the decoded resource alive. Releasing that
  stream reclaims the actual native pixel allocation. This covers
  resource ownership, but Incular does not keep Dart's per-clone
  debug stack tracing or expose that diagnostic handle count.
