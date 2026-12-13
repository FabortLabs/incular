# Framework error handling versus presentation

Both unmodified pinned Flutter 3.50.0 originals passed:
`widgets/widget_inspector_structure_error_test.dart:20` and
`widgets/widget_inspector_test.dart:5789`.

Incular now keeps custom error callbacks separate from presentation.
A callback can consume a report and produce no event, or explicitly
call `FlutterError::present_error`. Closing an inner presenter scope
restores the prior presenter, without changing the callback. With no
installed presenter the normal console path remains the default.

The native structured reporter keeps the real diagnostic properties,
the rendering-library description and the empty child list. Its first
event includes the boxed rendered report and index 0; the next uses
the compact text and index 1 while retaining diagnostic properties.
Resetting the session count restores the full report and index 0.
This API is available from Incular's foundation facade without any
design-system feature.

These are paired transport differences. Incular's UI host owns where
the structured JSON goes and when its session resets, not the Dart VM
service extension or its automatic reload hook. All 42 focused native
diagnostic, formatting and filtering tests plus three facade tests
passed.
