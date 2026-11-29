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

The last four upstream registrations also branch on `kIsWeb`. Their
native controls are supplemented by the pinned browser runs and Incular
browser adapter comparison below.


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

The DOM bridge below verifies the same behavior in the actual
browser textarea, independently of the wire compatibility adapter.


## Actual browser textarea and selection

The production Winit browser adapter now keeps the real textarea
focused when the field is read-only. It sets HTML `readOnly` and mirrors
nonsecret text and selection there. The receive path accepts only a
selection bearing the current attachment ID; it cannot change
the text or composing range. A mode toggle reconfigures the same
element, and an obscured read-only field never copies its value into
the plain DOM textarea.

The Chromium fixture runs the production DOM adapter and a mounted
Wasm runtime, without requiring a GPU presentation surface. A click
focuses the read-only textarea; selecting 0–5 in the controller
appears in the DOM, and a real DOM selection of 0–3 reaches the
controller. Chromium insert-text and an injected composition end do
not modify the value. Flipping read-only keeps the same DOM element
and focus. The native checks separately reject a stale browser event
and reject the event after the editor becomes writable, even if the
attachment ID stays the same.

All four originals passed on pinned Flutter Chrome; the native,
wire, and real textarea controls cover their independent branches.
The probe does not compare browser raster pixels or a mobile keyboard.
