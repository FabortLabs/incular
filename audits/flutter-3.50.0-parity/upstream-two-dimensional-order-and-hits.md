# Two-dimensional grid order and hit testing

All 19 expanded pinned runs of the originals in
`widgets/two_dimensional_viewport_test.dart` passed.

| Line | Native result |
| --- | --- |
| 1765 | The mounted 20-cell window enumerates rows first on a vertical main axis and columns first on a horizontal main axis. Every actual slot has the correct position and size. Changing the main axis back restores the original order. |
| 1963 | Paired mismatch. The mounted diagnostics list all 20 real children, including the first (0,0) with its actual repaint boundary and render identity. Both main-axis orders are verified, and reading diagnostics never builds a cell. Flutter prints a Dart RenderRepaintBoundary hash; native reports the exact arena render ID and native boundary name. |
| 2150 | Real recognizers receive taps for cells (0,0) and (2,2) in both normal and fully reversed orientations. An actual retained cache-only cell at (5,5) receives no tap at its center. The native fixture explicitly widens its cache so that cell is materialized. |
| 2955 | The complete 5 × 10 grid preserves all row/column positions in both main-axis orders. The order of distinct cell colors in the real display list is identical to the expected traversal. |

The three focused native cases and the exact diagnostics original passed
with one offline Cargo job and single-threaded tests.

## Partially visible cell edges

An authored Flutter probe compares real taps on a 300 × 250 viewport with
200 × 200 cells. Both axes are tested together in normal and reversed
directions, with both hard clipping and no paint clip. The top and left
are interactive, a seam belongs to the cell beginning at that seam,
and the right and bottom boundaries and painted overflow never receive
a tap.

The mounted Incular gesture path already rejected these out-of-viewport
points, but the public layout query returned a hit at (300, 20), the
exclusive right boundary of the viewport. It used the complete child's
inclusive paint rectangle. The layout query now tests only the visible
intersection with the viewport, with exclusive right and bottom edges.
The native test compares each query with actual dispatched taps. Paint
clipping and routing through the mounted widget tree are unchanged.
This is supplemental to the already-paired original :2150.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe \
  two_dimensional_hit_edge_test.dart
cargo test --locked --offline -j1 -p incular-widgets \
  --test flutter350_two_dimensional_order_and_hits \
  --test flutter350_two_dimensional_paint_clip \
  --test flutter350_two_dimensional_parent_geometry -- --test-threads=1
```
