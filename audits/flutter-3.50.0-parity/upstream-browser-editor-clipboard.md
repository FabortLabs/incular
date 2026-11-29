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
