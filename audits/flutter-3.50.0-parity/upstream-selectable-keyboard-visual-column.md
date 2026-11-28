# Vertical region selection holds its original visual x

`widgets/selectable_region_test.dart:5225` starts with the second
paragraph selected at `2..6`. Shift+Down reaches offset 7 in the third
paragraph, then 16 at the document boundary. Shift+Up returns to offset
6 in the second paragraph, then 5 and 0 in the first, without moving the
original anchor. The pre-fix runtime never entered the third paragraph.

All six pinned platform variants passed. With the extracted Flutter
test face, all 32 focused Incular selection tests and seven direct
paragraph selection-event tests passed.
