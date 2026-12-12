# Touch long-press drag across paragraphs

`widgets/selectable_region_test.dart:4362` starts inside "are" and holds
for 500 ms. Dragging to the interior of "and" extends the first paragraph
from `4..7` to `4..12`, and the next from `0..9`, leaving the third
untouched. The retained native test reads each paragraph's real selection,
confirms the exact combined text, and checks that selection remains
changing until release. The pinned Flutter reference and all 21 tests in
the focused Incular target passed; the native case also covers Android
and iOS.
