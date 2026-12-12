# Browser editor toolbar paste

Pinned Flutter 3.50.0 web routes `Clipboard.getData('text/plain')`
through the browser's asynchronous `navigator.clipboard.readText()`.
The framework waits for that result, rechecks edit eligibility and
pastes at the current selection. A denied read carries `paste_fail`.
A browser-owned Ctrl/Cmd+V remains a separate input path.

The Chromium regression uses an isolated temporary profile and synthetic
strings. It copies `page-old` from the real Incular editor (filling the
page buffer), copies `system-new` from a separate HTML button, opens
the mounted editor toolbar, and invokes its actual retained Paste item.
Before the repair that inserted `page-old` while the trusted Ctrl+V
ingress inserted `system-new`. Now both insert the current system value.
With that stale page buffer still populated, the browser control clears
the system clipboard and then denies a later read. Neither pastes buffer
text; the denied operation reports `paste_fail`.

A user-initiated toolbar paste now optionally uses the async host read.
Native sync and rich clipboard behavior, and the browser's trusted paste
event, keep their existing paths. The runtime accepts at most the newest
outstanding toolbar paste, and drops it on a focus handoff (including
leaving and returning to the same field) or controller replacement. It
neither moves focus nor redirects clipboard data to a different editor.
All 24 focused native tests and the Chromium probe passed. This is an
authored scenario, not a new original registration. Presence of the Paste
item with an initially empty page buffer is a separate comparison.

Run the Chromium probe with
`native-probes/browser-editor-clipboard/run.sh CHROME` (wasm32 target,
matching wasm-bindgen CLI, and Node with built-in WebSocket).

## Paste availability for a system-only clipboard

A second Chromium regression starts with a fresh page buffer and copies
text using only the separate HTML control. The mounted editor's toolbar
used to omit Paste. Async clipboard hosts now start an editable toolbar
with no assumption about Paste and query actual system text presence.
A nonempty response updates the current menu in place; a closed or
replaced presentation cannot be reopened by a stale response. Read-only
editors and explicit options that exclude Paste do not query.

The responsible callback does not cache the system text; choosing Paste
reads it again. Native synchronous menus continue to inspect their
normal clipboard directly. The new native control holds multiple
replies and verifies the same mounted menu and focused editor survive.
The Chromium reproduction and all 25 focused native tests pass.

## Programmatic toolbar after disabling the browser menu

Pinned `widgets/editable_text_test.dart:2656` ran in Chrome. The old
native programmatic entry point returned false unconditionally on
WASM, even after the real browser context-menu toggle was disabled.
The toolbar now reads ownership from the canvas's DOM selection
adapter. With the browser menu enabled it leaves that menu alone;
with it disabled, only the focused editor can open a framework
toolbar. The mounted Chromium test sees Paste in the empty editor
and again after adding text, and verifies explicit hide between the
two. The Chromium probe and 20 adjacent native tests passed.
This does not change other input routes or certify native browser
menu contents.
