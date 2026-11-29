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

## An unfinished composition must keep its client

The authored Flutter probe begins a Japanese input composition with
`ka`, disables selection controls, and sends the `か` commit to the
original client ID. Flutter retains the editor state, focus, composing
range and client. It emits no detach or reattach commands, and accepts
the original-ID commit.

The pre-fix native check proved the consequence of the structural
remount: the new render element requested a new client and keyboard
show, despite keeping the app-owned FocusNode. The original-ID
commit was rejected, leaving uncommitted `ka`. Incular now
recognizes a same-transaction reattachment only when the old
element is retired and the exact same FocusNode and editing
controller reappear as a writable field. It retargets the existing
input client, active preedit, and undo history to the new element
rather than starting another session. If a layout builder introduces
the new editor, the runtime waits until that frame's layout finishes
before deciding whether the old focus genuinely left. It suppresses a controls-only host
configuration refresh during an active composition, not regular
client changes or focus moves to another model.

The native probe checks that `ka` is still composing after the
control update, sees no new attachment, clear, hide, or show, then
accepts the Japanese commit on the original ID. A separate native
driver starts an uncommitted preedit, adds selection controls, and
verifies the same preedit remains live and commits.
All 53 focused runtime checks passed, including retiring stale clients
on real focus or editing-model changes. The underlying
render element still remounts; the stricter opt-in identity check
remains red. The authored probe does not add an original registration.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh \
  probe editor_controls_input_client_test.dart
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_editable_controls_cleanup --test flutter350_focused_text_replacement \
  --test flutter350_text_input_lifecycle --test flutter350_full_text_input_channel \
  -- --test-threads=1
```
