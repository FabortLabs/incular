# Focus outlines are diagnostics, not default decoration

Pinned `widgets/debug_test.dart:336,389,403,450` passed. The native
runtime matches all five Flutter debug states: green primary focus,
blue focused ancestor, cyan focusable, yellow skipped for traversal,
and red unfocusable. Each foreground outline is 3 logical pixels.
Focus and permission changes update an existing wrapper, including
retaining the green primary color when traversal is disabled.

The renderer emits no border on a regular Focus widget. Enabling
the per-runtime debug option adds a retained foreground picture,
and disabling it removes that picture even when the rest of the
scene is unchanged. A separate EditableText check still emits no
unrequested border when focused. The diagnostics are off by default
and inert in release builds. They do not change layout, focus, or
semantic annotations.

A focused release compile exposed a reference to the debug-only
focus state in the public getter. It now returns `false` in release
without compiling in or allocating that state. Verified with
`cargo check --locked --offline -j1 --release -p incular-widgets --lib`.

An authored nested FocusScope control verifies that its regular
Focus child paints the green primary outline, but the scope itself
does not paint a second blue outline over it. The pinned reference
scopes its finder to the mounted fixture, excluding the test
binding's own wrappers. The native baseline drew both outlines.
The corrected five outline tests and four scope-semantics tests
passed. This authored control does not add an original case.

The original `widgets/debug_test.dart:252` also passed on Flutter.
Incular's widget leak guard preserves the supplied reason and reports
the active native flags. A mounted two-runtime regression verifies that
a real focus outline and keyed-child lifecycle tracing are reported only
for the affected view. Disabling both removes the outline and clears
the guard. This is a paired difference: Flutter checks global Dart flags
(including deprecated-widget highlighting) and throws a FlutterError;
Incular checks live per-view focus and GlobalKey diagnostics instead.
All 12 targeted native tests passed.
