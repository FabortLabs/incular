# Default RawGestureDetector accessibility gestures

Pinned `widgets/gesture_detector_test.dart:801,845,901,956,1011`
passed on Linux. Five native mounted comparisons use the originals'
20×20 target at the center of an 800×600 viewport and invoke the
actions through the retained accessibility runtime.

- Tap invokes primary down, up, and tap, at local (10, 10) and
  global (400, 300).
- Long press invokes down, start, long press, end and up; all positional
  phases use those same two coordinates.
- Horizontal ScrollRight and vertical ScrollUp invoke down, start,
  update and end. The synthesized movements are +16 x and −16 y, and
  each local and global end is its center plus that delta.
- A Pan recognizer does both directional operations independently,
  returning a complete fresh sequence each time.

All five exact native cases passed.

The adjacent 24-case editing/semantics target is green as well. Its
older mixed-bidi fixture now chooses a measured RTL caret inside its
intended Hebrew prefix instead of assuming a remote x coordinate lands
on that character. The restoration fixture checks the existing complete
selection metadata as well as verifying preedit is not persisted.
