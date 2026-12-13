# Reorderable proxy bounds, variable extents, and retained layout

The last three previously unaccounted originals in the pinned
`widgets/reorderable_list_test.dart` passed. Native validation ran all
38 reorderable and 6 drag-boundary tests.

- **:1915, varied extents (match):** The six item extents are 20, 50, 30,
  80, 100 and 30. Each of the five source/target pairs uses a timed
  one-second drag on both axes, with and without reversal. The proxy is
  at the expected midpoint at 125 ms and exactly at its target at
  250 ms in all 20 mounted combinations.
- **:2043, constraints (callback difference):** The 20-pixel drag does
  not change any row's layout constraints or remount the active label.
  Flutter's overlay reruns the row builders with the original
  constraints. Incular's retained proxy moves without rerunning
  unchanged layout builders. The focused test checks the initial
  five recorded constraints, stable mounted element and size,
  exact visible movement, and no subsequent builder calls.
- **:2082, drag boundary (match):** A viewport sub-tree begins at y=100
  and is 300 pixels tall. Dragging 400 pixels above and 800 below clamps
  the real proxy to a top edge of y=100 and a bottom edge of y=400.
  Drag coordinates use the nearest live boundary and viewport transform
  while retaining unclamped pointer movement for subsequent changes.
