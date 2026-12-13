# macOS secondary word selection around inline widgets

* `widgets/selectable_region_test.dart:4037`: right-clicking the
  center of the inline text selects its `and` range (`6..9`), not the
  surrounding rich paragraph.
* `widgets/selectable_region_test.dart:4080`: right-clicking the center
  of a non-selectable 32-by-32 placeholder does not fail; a later
  click still selects the next literal word.
* `widgets/selectable_region_test.dart:4125,4171`: a selectable
  child enclosed by the outer paragraph and a zero-sized inert child
  each leave the following literal `Hello` independently selectable
  at the UTF-16 range `124..129` (UTF-8 `126..131`).

All four pinned Flutter macOS variants and all 23 tests in the
focused Incular target passed.
