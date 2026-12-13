# Programmatic clearing removes mounted selection

`widgets/selectable_region_test.dart:5819` expands a double-click
selection from one word across three paragraphs, then clears the region
state. Incular now removes all mounted fragment ranges and publishes
an empty selection while keeping all three children registered. The
pre-fix native tree rejected the mounted region as a target and left
its ranges in place.

The native regression also clears during an in-flight drag and verifies
that later pointer events do not recreate the range. The pinned Flutter
reference and all 35 focused Incular tests passed.
