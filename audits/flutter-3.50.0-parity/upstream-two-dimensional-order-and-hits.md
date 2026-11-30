# Two-dimensional grid order and hit testing

All 19 expanded pinned runs of the originals in
`widgets/two_dimensional_viewport_test.dart` passed.

| Line | Native result |
| --- | --- |
| 1765 | The mounted 20-cell window enumerates rows first on a vertical main axis and columns first on a horizontal main axis. Every actual slot has the correct position and size. Changing the main axis back restores the original order. |
| 1963 | Partial. The native viewport materializes 20 children including the first cell at (0,0), with a live repaint isolation layer. Flutter's exact debug-tree string and hash formatting are not native public API. |
| 2150 | Real recognizers receive taps for cells (0,0) and (2,2) in both normal and fully reversed orientations. An actual retained cache-only cell at (5,5) receives no tap at its center. The native fixture explicitly widens its cache so that cell is materialized. |
| 2955 | The complete 5 × 10 grid preserves all row/column positions in both main-axis orders. The order of distinct cell colors in the real display list is identical to the expected traversal. |

The two native cases passed in `flutter350_two_dimensional_order_and_hits`
with one offline Cargo job and single-threaded tests.
