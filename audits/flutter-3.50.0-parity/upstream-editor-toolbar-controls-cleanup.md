# Selection controls and toolbar disposal

The original pinned `widgets/editable_text_test.dart:13238` passes.
It opens a toolbar in an empty but focused editable with clipboard
data, removes the selection controls, types `abc`, and observes
that the toolbar's fade controller was disposed.

The native neutral counterpart verifies that no menu opens before
focus, an empty focused editor can show one, the menu emits real
paint and a mount notification, and removing controls clears it.
The application-owned focus node still has primary focus and `abc`
is accepted by the editable. Before the fix, holding a reference to
the detached toolbar state kept an active menu after the portal
unmounted. Explicit mount disposal now clears that menu, releases
its registration, and disallows reopening from the stale handle.
Live updates that keep a menu's configuration present still reuse
its retained builder and state. All 26 focused native cases passed.

This registration is partial. Removing the optional overlay wrappers
currently remounts Incular's underlying editor when the same Flutter
EditableTextState remains mounted. The application FocusNode is
reattached, but that is not retained editor identity. The stricter
native check is opt-in and reproduces the remaining gap without
marking the ordinary toolbar cleanup test as failing.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream \
  widgets/editable_text_test.dart \
  'the toolbar is disposed when selection changes and there is no selectionControls'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_editable_controls_cleanup --test flutter350_editable_scroll_overlay \
  --test text_toolbar -- --test-threads=1
INCULAR_TEST_REQUIRE_RETAINED_EDITABLE_CONTROLS=1 cargo test --locked --offline -j1 \
  -p incular-runtime --test flutter350_editable_controls_cleanup -- --test-threads=1
```
