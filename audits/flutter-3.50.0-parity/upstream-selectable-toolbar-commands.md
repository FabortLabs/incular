# Selection toolbar actions affect the actual mounted region

* `widgets/selectable_region_test.dart:4636`: long-pressing "thank"
  selects `6..11`. Tapping a real Select All control then selects
  exactly `0..12`, `0..14`, and `0..16` in the three paragraphs.
  The native modern toolbar stays present on mobile and hides on desktop.
* `widgets/selectable_region_test.dart:4680`: tapping Copy writes exactly
  `thank` into the clipboard and clears all registered ranges in the
  tested mobile behavior. Android and Fuchsia now clear the range for
  toolbar Copy; iOS and desktop retain it for the modern context menu.
  Keyboard Copy does not clear. The pre-fix native tap wrote the word but
  left the Android paragraph selected.
* `widgets/selectable_region_test.dart:5468`: Escape dismisses the live
  toolbar without changing the selected word.

All three pinned Flutter registrations passed. The actual native
pointer and toolbar targets passed 37 and 15 focused tests respectively.
