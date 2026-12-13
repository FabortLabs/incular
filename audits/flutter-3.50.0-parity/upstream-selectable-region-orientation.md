# SelectableRegion orientation changes

Reference: pinned Flutter `ab2912035e160d9cad6306df307576da6128ebdb`, `packages/flutter/test/widgets/selectable_region_test.dart:5414`. The original test passed on Android and iOS.

Incular's mounted test begins with a long-press selection and an open toolbar. Resizing without changing orientation leaves both handles and the toolbar mounted. Crossing to portrait dismisses the toolbar on Android and iOS without changing the selected range. Android also hides both handles; iOS keeps them. Fuchsia is a control and preserves the toolbar and handles.

The focused native handle and text-context-menu suites passed (8 and 15 tests). No full workspace tests were run.
