# Non-Apple secondary click and region toolbar

* `widgets/selectable_region_test.dart:3380`: Android, Fuchsia and
  Windows place a collapsed selection at each clicked position and
  show a toolbar anchored there. They preserve a dragged range on an
  inside click and collapse it on an outside click.
* `widgets/selectable_region_test.dart:3508`: on Linux, a click
  when the menu is open dismisses it without relocating the selection.
  A subsequent click outside the range collapses it and shows the menu.

The native test also verifies that a primary click dismisses the
toolbar and moves the caret, and that a secondary mouse click at a
collapsed range offers only Select All. All four pinned Flutter
platform variants and all 26 focused Incular tests passed.
