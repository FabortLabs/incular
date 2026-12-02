# LayoutBuilder parent data and same-frame state handoff

Both pinned Flutter originals passed:
- `layout_builder_and_parent_data_test.dart:36`: changing the inner box
  height from 100 to 50 reruns the same LayoutBuilder and reapplies the
  change from flex 1 to flex 2. The native direct case also verifies two
  actual constraints, correct heights, and retained child/render identity.
- `layout_builder_and_state_test.dart:47`: three same-frame updates flip a
  globally keyed stateful child from inside to outside the LayoutBuilder
  and back. Each change reaches the retained callback. The native runtime
  additionally verifies the updated value, original setter's lifetime,
  same element and render, and invariant checks on every frame.

The authored Flutter and native companion makes the flex change observable
even though the original has only one child. With an unchanged flex-1
sibling, the first child's height goes from 50 to 100/3 as the available
height halves and the fraction rises from one-half to two-thirds. Both
keep the same mounted child and render object. This adds no upstream
registration. No production changes were needed.
