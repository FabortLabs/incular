# Preview divider drag over browser iframes

Both exact originals in `widget_preview_scaffold/test/split_test.dart`
passed in pinned Chromium, not the non-web pointer-events stub. The
native WASM probe mounts the retained Incular preview split at the same
70/30 layout, injects primary press into the divider's actual hit path
and inspects live browser styles. During the drag the frame loses
hit testing, so the pointer reaches the underlying page. Pointer up,
cancellation, and disposal during a press restore frame hit testing.

The divider holds the browser suppression only for its accepted drag.
The native retained test also checks that rebuilding doesn't release
the resource, and clicking elsewhere doesn't acquire it. The DOM adapter
restores an existing inline value and priority rather than clearing
unrelated styling. All seven focused native layout tests passed.
This does not claim the upstream multi-pane resizing algorithm or
design-system-specific divider painting.
