# SelectableRegion keyboard selection keeps the physical edge

* `widgets/selectable_region_test.dart:4728`: Shift+Right advances the
  same directed end one character at a time, from offset 6 through 12;
  successive Shift+Left strokes return it to 7 without moving offset 2.
  Native tests also observe Changing then Finalized for each action.
* `widgets/selectable_region_test.dart:5047`: with an initial third
  paragraph range `2..6`, the platform's Shift+line-start shortcut
  expands it to `0..6`. The next Shift+Left selects `13..14` in the
  preceding paragraph, leaving the third paragraph's original far edge
  unchanged. The pre-fix Android run instead reversed the local range
  to `2..0` before it ever reached the preceding paragraph.

Both pinned registrations passed on all six target platforms. All 29
tests in the focused Incular pointer and keyboard target passed.
The four read-only `SelectableText` shortcut tests also passed,
including plain arrows collapsing selection there rather than in a region.
