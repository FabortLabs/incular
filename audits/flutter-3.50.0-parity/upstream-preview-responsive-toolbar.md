# Responsive toolbar without any previews

All six pinned `responsive_layout_test.dart:41` cases passed, from
250 to 560 logical pixels wide. The neutral counterpart mounts an actual
empty preview gallery with the layout selector, selected-file filter,
search controls, inspector toggle and full restart control. At all six
widths, these retained boxes are nonempty, fit the window and never overlap.
The search field stays at least 80 logical pixels wide; the prefix, clear
action and search-fields popup trigger use disjoint boxes.

The same mounted native editor is focused before resizing and then types,
filters, and clears again afterward. Returning to the original width and
disconnecting the Editor service also preserve editor identity and focus.
Separate pointer interactions exercise layout selection, the inspector
visibility value, persistence through the selected-file control and the
host restart callback. No graphical toolkit-specific skin, DevTools
embedding, or actual process restart is claimed by this layout comparison.

All ten focused native search and selected-file tests passed.
