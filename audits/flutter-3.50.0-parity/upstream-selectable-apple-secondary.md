# Apple secondary-click word selection and context menu

* `widgets/selectable_region_test.dart:3099`: iOS and macOS select the
  clicked word at each of three positions, show Copy and Select All,
  and dismiss the toolbar on a primary click that collapses selection.
* `widgets/selectable_region_test.dart:3186`: secondary-clicking the
  middle paragraph of an active selection preserves all three exact
  directed ranges and opens its toolbar. A secondary click outside
  instead selects the new word and removes the older ranges. In the
  pre-fix native run this lost the other paragraphs on iOS.
* `widgets/selectable_region_test.dart:3272`: on macOS, repeated
  secondary clicks at the same point dismiss the built toolbar without
  changing the range; a different position selects its word and opens it.

All five pinned platform variants and 25 focused Incular tests passed.
