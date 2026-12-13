# Haptic requests and handles during mobile toolbar actions

* `widgets/selectable_region_test.dart:1052`: a long press sends
  `SelectionClick` when selecting “are”. Dragging to one more
  character sends it only on Android, not on Fuchsia, iOS or desktop.
  Moving repeatedly at the same grapheme sends no extra request.
* `widgets/selectable_region_test.dart:5572`: mobile Copy writes
  `are`. Android and Fuchsia remove both handles and the selection;
  iOS preserves both handles with the word but closes its toolbar.
* `widgets/selectable_region_test.dart:5630`: Select All retains
  both handle overlays on each mobile platform. Its appropriate
  button follows Share only on Android.

All 12 pinned platform variants and 49 focused native tests passed.
The first native haptic fixture found a real missing word-selection
request before the fix.
