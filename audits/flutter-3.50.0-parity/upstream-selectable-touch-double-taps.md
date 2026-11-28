# Native mobile touch double taps select words, not paragraphs

* `widgets/selectable_region_test.dart:1171`: a second touch selects
  its word and can drag by word or space boundaries; release ends that
  gesture. A later double tap outside the selected word has a new anchor.
* `widgets/selectable_region_test.dart:1247,1303,1371`: word dragging
  crosses the three paragraphs in either direction, retaining directed
  ranges and removing the retired fragments when returning.
* `widgets/selectable_region_test.dart:1426`: a third touch on Android
  collapses to its position, while iOS keeps the selected word. A
  physical mouse triple-click still selects and drags by paragraphs.

Before the fix Android's second touch left a caret at offset 2
instead of selecting `0..3`. All 14 pinned native platform variants
and all 42 focused Incular tests passed. The separate web variants
are checked independently.
