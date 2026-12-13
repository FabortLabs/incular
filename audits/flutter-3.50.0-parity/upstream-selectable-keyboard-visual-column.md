# Vertical region selection holds its original visual x

`widgets/selectable_region_test.dart:5225` starts with the second
paragraph selected at `2..6`. Shift+Down reaches offset 7 in the third
paragraph, then 16 at the document boundary. Shift+Up returns to offset
6 in the second paragraph, then 5 and 0 in the first, without moving the
original anchor. The pre-fix runtime never entered the third paragraph.

All six pinned platform variants passed. With the extracted Flutter
test face, all 32 focused Incular selection tests and seven direct
paragraph selection-event tests passed.

## A moving region retains its own column

The pinned Linux probe mouse-selects offsets 1–3, extends down to 13,
then moves the selection region 28 pixels to the right without replacing
the mounted paragraph. Another Shift+Down extends to 23. Incular held
the old world-space x and instead ended at offset 21.

The active keyboard edge now stores x in region coordinates, then maps
it into the current view on each directional command. That preserves
the selected column without changing mouse hit testing or the ordinary
retained scroll-selection route. This is a native regression and a pinned
authored comparison, not an additional upstream registration.

The unchanged Linux variant, the moving-region probe, and 78 focused
native checks passed.
