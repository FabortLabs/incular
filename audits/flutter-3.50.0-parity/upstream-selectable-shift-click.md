# Desktop Shift-click and selection reset

The pinned `widgets/selectable_region_test.dart:2650,2721,2761` cases
passed, including Linux, macOS and Windows variants for both Shift
cases. The native fixture sends physical Shift-down and Shift-up input
and uses actual shaped text positions from the same three paragraphs.

Incular now preserves the selection's original anchor when a desktop
Shift-click occurs outside the captured multi-click series. It extends
forward through the second and third labels, then backward on the first
label while clearing the other selected ranges. When no anchor exists,
the first Shift-click establishes a collapsed caret instead. Ordinary
clicks move the collapsed caret to the new paragraph and leave no
other range selected. Ten focused native selection checks passed.
