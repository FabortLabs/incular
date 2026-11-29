# Editor toolbar and programmatic scroll visibility

The original `widgets/editable_text_test.dart:6897` passes. The
test selects the first word, makes its toolbar visible, and jumps
the editor's own ScrollController 50 pixels so both endpoints
leave its 50-pixel viewport. Flutter removes the toolbar overlay,
but keeps selection controls and focus.

Before the fix Incular left the old menu open. Closing it after
the layout alone also allowed a one-frame flash of the stale
toolbar. Mobile editor toolbars now notice a changed private
viewport offset and invalidate their portal before the first
scrolled frame builds, but only if the selection is out of view.
A no-op or a desktop scroll does not take that hide path.
Only a currently open toolbar reads the viewport; it does not
walk the mounted editors. Focus and the selected word stay intact.

An authored bare EditableText probe passed on Android, iOS and
Linux. On Android and iOS, a controller jump back to zero does
not automatically reopen the menu; a new explicit show works.
Linux keeps the menu open. Native tests verify those policies,
the actual overlay mount/dispose sequence and paint colors, and
no old toolbar paint in the first moved frame. Existing touch
drag restoration is distinct and all adjacent drag/toolbars pass.
One unchanged original registration is paired.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream \
  widgets/editable_text_test.dart 'text selection toolbar visibility'
bash audits/flutter-3.50.0-parity/run-reference-linux.sh \
  probe editor_toolbar_controller_scroll_test.dart
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_editable_toolbar_lifecycle --test flutter350_editable_scroll_overlay \
  --test text_toolbar -- --test-threads=1
```
