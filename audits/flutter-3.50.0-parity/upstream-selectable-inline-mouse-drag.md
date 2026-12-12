# Mouse selection through WidgetSpan children

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`, `widgets/selectable_region_test.dart:3876`, `:3927`, and `:3983`. All 12 original Android, Fuchsia, Linux, and Windows variants passed.

The mounted native cases use shaped caret positions and a real selection area plus memory clipboard. A character drag across the embedded paragraph copies “w are you?Good, and you?Fine”. Double-click-and-drag through the same geometry keeps the whole starting word and the terminal comma, copying “How are you?Good, and you?Fine,”. In the multiline fixture the pointer crosses the line break and reaches the inline paragraph without exception; the native probe additionally checks that the inline child owns a retained selection.

The focused Incular inline-selection suite passed all 45 tests. No production changes were needed and no full workspace tests were run.
