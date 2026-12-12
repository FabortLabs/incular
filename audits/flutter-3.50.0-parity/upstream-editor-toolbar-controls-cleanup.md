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

This registration is paired at the behavior level. The original strict
native check failed in both directions: replacing the optional overlay
wrappers created a different mounted editor even though focus and the
input connection could already survive. Toolbars, handles and magnifiers
now mount in a separate zero-sized child of the existing editor, rather
than replacing or reparenting the editor. A bare editor still has no
overlay subtree. The native tests assert the same element and render IDs
when controls disappear and when they are added; those assertions are
always enabled.

An additional fixture gives two keyed editors the same controller and an
inline widget span each. Their menu states are independent. Removing the
focused editor's open toolbar keeps both editors and the inline widget at
their existing identities and bounds, preserves focus, and retains both
inline paint commands. The separate overlay is outside the editable's
inline scroll transform and clip.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream \
  widgets/editable_text_test.dart \
  'the toolbar is disposed when selection changes and there is no selectionControls'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_editable_controls_cleanup --test flutter350_editable_scroll_overlay \
  --test text_toolbar -- --test-threads=1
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
The reattachment fallback still applies to real structural replacements,
but no reattachment is needed when only controls change. The original
Flutter registration and authored IME probe passed again. The latter
does not add an original registration.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh \
  probe editor_controls_input_client_test.dart
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_editable_controls_cleanup --test flutter350_focused_text_replacement \
  --test flutter350_text_input_lifecycle --test flutter350_full_text_input_channel \
  -- --test-threads=1
```


The focused regression pass covers toolbar lifecycle, inline text spans,
scroll overlays, magnifiers, real editor replacement and the typed input
channel, in addition to the editor identity tests above.

The final serial run passed 100 native tests across those 12 focused targets.
