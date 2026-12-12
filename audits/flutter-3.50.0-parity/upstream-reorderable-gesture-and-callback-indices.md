# Reorderable gesture settings and callback indices

Seven unchanged pinned originals passed at
`widgets/reorderable_list_test.dart:19,901,956,1028,1095,1176,1239`.

- **19:** Five 100-pixel rows and an inherited eight-pixel touch
  slop exercise the actual drag arena. A ten-pixel touch move starts
  the reorder, then another 40 pixels and release moves the first
  row once. Callback and final order match (0, 1) and [1, 0, 2, 3, 4].
- **901, 956:** A real pointer moves item zero down and then back
  in both the sliver and box widgets. The two starts report live
  slots 0 and 2, with no early end. Ends report insertion boundaries
  3 and 0 before removal, while the first adjusted destination
  is slot 2. Previously the native sliver start callback used
  the descriptor's original listener index for a moved row.
- **1028, 1095, 1176, 1239:** Two 50-pixel drags move down and back
  in both widgets. Legacy callbacks report (0, 2), (1, 0); adjusted
  callbacks report (0, 1), (1, 0). Each callback fires exactly once
  per completed drop, and the mounted order returns to its original
  sequence.

The focused native reorder and pointer assertions passed. The
callback test uses the same keyed outer row structure as Flutter:
a drag listener inside a sized row, rather than a key attached to
the listener marker itself.
