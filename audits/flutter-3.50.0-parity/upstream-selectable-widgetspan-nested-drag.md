# Triple-click drag inside a WidgetSpan-only paragraph

Pinned `widgets/selectable_region_test.dart:2296` passed. The native
fixture mounts a real inline column of five selectable Text widgets.
Triple-click selects all of the third label, remains on it while
moving within the same paragraph, and extends across the fourth and
fifth labels. Both the copied content and exact directed UTF-16
offsets are verified through pointer release.

A paragraph containing only placeholders has no text of its own
to register. Its visible eligible children now supply the leaf
targets; the wrapper neither consumes the selection nor contributes
a replacement character. The existing mixed-text selection and
highlight regressions remain green. All 17 focused native tests passed.

The pinned mixed-text backwards original at line 6878 also ran, but is
not credited here. Its per-fragment paint and direction remain separate.
