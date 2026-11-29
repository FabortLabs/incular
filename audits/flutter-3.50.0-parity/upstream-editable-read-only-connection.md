# Read-only editor focus and input connections

Reference: Flutter 3.50.0 (`ab2912035e160d9cad6306df307576da6128ebdb`),
`packages/flutter/test/widgets/editable_text_test.dart`. Incular equivalent:
`cargo test -p incular-runtime --test flutter350_editable_read_only_connection`.
These cases observe the mounted focus node, the controller, and the real
runtime's outgoing host commands.

## Read-only fields remain in native tab order

- **3679**: Tab moves from the autofocus editor to the read-only editor and
  the next Tab wraps to the first editor. The upstream reference passed all
  six target platform variants. Incular tests each corresponding native
  shortcut profile; Fuchsia intentionally shares the Android table.

## Native input connection closes independently of focus

- **3557**: A real pointer click focuses a read-only editor. Selecting the
  first five characters still works without an IME client or show request on
  native targets other than macOS.
- **3596 / 3639**: A native editing-state event cannot change read-only text,
  alter the current selection, open composition, or invoke its formatter.
- **3735**: Removing read-only from the focused editor opens a client with the
  current text, selection, and writable configuration. Restoring the flag
  clears that client without moving focus or losing selection. Previously,
  the runtime issued a native attach/show command even where read-only fields
  should be detached.

The last four upstream registrations branch on `kIsWeb`. Their native
behavior was run and compared; the Flutter browser-specific connection,
selection-only editing and configuration paths were not verified and are
not counted as paired here. This fix does not change the WASM branch.


## macOS keeps its connection for selectors

Flutter's `EditableTextState._shouldCreateInputConnection` explicitly exempts
macOS so the host can deliver selection and focus selectors. The authored
Flutter probe and matching native runtime test send move, delete and Tab
selectors to a read-only client: the caret moves, deletion is ignored and
Tab focuses the next editor. Incular rejects a later selector from the old
connection ID. The read-only client does not get editing privileges.

## Browser-profile wire contract

The exact four originals passed in pinned headless Chromium. The
native runtime now also runs their browser-profile text-input
contract over the actual Flutter method codec: read-only editors
keep a client, local selection 0–5 publishes with the original
text, and an incoming proposal with different text or a composing
range changes only selection. This reports a keyboard selection
cause and never calls the text formatter. A stale client cannot
change either selection or contents. Flipping the flag sends one
`updateConfig` on the same client without losing focus.

The supplemental Unicode test projects the received offsets
against the original text, not the untrusted replacement. A reversed
selection keeps its original UTF-16 endpoints even when one splits
a surrogate pair. All focused read-only and full channel controls
passed, including the independent macOS native behavior.

These are mounted runtime and wire tests. The default Incular
browser's hidden textarea still needs its read-only attachment
and DOM-selection checks, so these registrations remain partial.
