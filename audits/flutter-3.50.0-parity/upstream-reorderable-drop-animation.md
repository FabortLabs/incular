# Reorderable sliver landing and edge animation

The six unchanged pinned `widgets/reorderable_list_test.dart` cases at :618,
:671, :717, :751, :786, and :821 passed. The focused Incular `reorderable`
suite passed all 30 tests, including mounted pointer and frame-clock checks.

- **:618 and :671, reverse axis:** In an 800×600 viewport with eight
  100-pixel rows, row zero starts at y=500. A 50-pixel upward drag
  releases at y=450, moves monotonically toward y=400 at 10, 135, and
  235 ms, and ends exactly there. The adjacent row moves to y=500 and
  the third stays at y=300. A 50-pixel downward drag releases at y=550
  and returns continuously to y=500 without reordering. Native also
  verifies that the final data order agrees with the visible landing.
- **:717, :751, :786, and :821, return near origin:** A real 100-pixel
  drag followed by a -110 or -90 pixel movement checks both overshoot
  and undershoot in both directions of the viewport. The native test
  matches the reference's exact proxy and neighbor positions just
  before release, and its four distinct conditions at 200 ms. It does
  not assume that a reversed viewport behaves like a forward one.
