# Plain selectable paragraphs are not accessibility focus stops

In the pinned `widgets/selectable_region_test.dart:450` tree, "Line one"
and "Line two" remain separate LTR text nodes with no Focus action. The
native comparison showed each plain text node gained an unintended Focus
action only when mounted inside a selection region. This is now fixed
without removing the runtime's internal pointer/keyboard focus routing.

The full registration is still a partial mismatch: the test button's
inner label/action is one focusable accessibility node in Flutter.
Incular exposes a separate unnamed gesture node and label, both with and
without the region wrapper. Keep the broader FocusableActionDetector
and GestureDetector action-grouping issue open.

The pinned test passed. Three focused native targets passed 59 tests,
including the exact plain-text regression and focus and label semantics.
