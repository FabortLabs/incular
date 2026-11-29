# Raw scrollbar attachment changes and exact scroll range

The original Flutter 3.50.0 widget tests at
`packages/flutter/test/widgets/scrollbar_test.dart:2134,3467,3506,3690`
passed in the pinned Linux runner. The mounted Incular runtime fixtures
in `flutter350_raw_scrollbar_input.rs` cover:

- Shrinking content from 700 to 600 logical pixels inside a 600 px
  viewport removes thumb ink and stops the edge from intercepting input.
  The reference drag is safe, and the content callback confirms that both
  the explicit and default thumb-visibility modes pass input through.
- The reference centered viewport has a negative minimum and zero maximum.
  The native centered fixture already drives its thumb through that range.
  A dedicated second case proves that a fractional positive range (0.125)
  also captures and moves the thumb without rounding the range to zero.
- A pointer tap assigns a new controller and enables both thumb visibility
  and interactivity in the same frame. The old attachment ends, the new
  one becomes live at zero, and a drag scrolls only the new position.
  Incular requires an explicit controller descriptor; the initial
  hidden, non-interactive branch uses a separate controller rather than
  Flutter's implicit candidate.

The distinct original at :3395 (which shares its name with the nested
desktop case at :3318) checks the live gesture policy after the content
rebuilds. In the native companion the exact-fit thumb is absent and the
edge click reaches the content. Increasing only the scrolling dimension
restores both the draggable thumb and page-tapping track, without
delivering their pointer events to the content. Both axes are exercised.

Line 1814 checks the 30 px cross-axis margin. The mounted native thumb
moves to x=764 with width 6, while the track geometry spans x=734–800.
The margin does not introduce a border or other unsolicited ink, and
the transparent but hit-testable portion of the track still pages.
