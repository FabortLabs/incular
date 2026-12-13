# SelectableRegion content changes from gestures

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`, `widgets/selectable_region_test.dart:6180`. The original gesture test passed.

The mounted Incular regression checks forward and backward mouse drags, a mouse double click, single-click collapse, touch long-press and word extension, then both kept-visible touch handle drags. It checks the reported strings and suppresses a repeat notification on an unchanged release. A collapsed range reports `Some("")`; clearing the region instead reports `None`. Before the fix the first collapsed range reported `None`. The controller's clipboard-oriented `selected_content()` stays unchanged and omits empty text.

The focused Incular suites passed: 10 mounted handle and gesture tests, 7 long-press tests, and 42 inline selection and keyboard tests. No full workspace tests were run.
