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
scrolled frame builds. The original fix handled offscreen selections;
the visible-selection comparison below extends it. A no-op or a
desktop scroll does not take that hide path.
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

## Small jumps with both endpoints still visible

The pinned authored probe scrolls just 4 logical pixels over a
selected word in a real editor, with and without a 90-degree transform.
Both selection endpoints remain in the editor's viewport, the same
range remains selected, and keyboard focus stays. Nevertheless, the
mobile toolbar closes on Android and iOS. On Linux it stays open.
All nine pinned platform/geometry variants passed.

Incular incorrectly kept the unrotated mobile toolbar visible once
this small jump had moved the editor. Private controller jumps now
close the old mobile toolbar before the first moved frame, regardless
of the visible endpoints. The separate touch-scroll lease still
controls restoring a toolbar after a real drag; desktop behavior and
no-op jumps are unchanged. All 19 focused native lifecycle, scroll,
orientation and live-toolbar tests passed. This authored extension
does not add upstream registration credit.
