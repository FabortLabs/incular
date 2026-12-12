# Native autocorrection prompt highlight

The pinned editable-text on-demand highlight registration pairs. An
opted-in editor paints the requested UTF-16 range in the configured
color without changing its selection. There is no highlight initially
or without a configured color. The highlight is removed when text
changes, focus is lost, or the editing controller is replaced. A stale
client or an offset inside a surrogate pair cannot alter the prompt
for the active field.

The services :1056 original also passed against a fake client. The
native generic controls counterpart registers a recording client and
dispatches the same host JSON message, delivering the exact pair
`(0, 1)` without interpreting or painting the range. A non-integer
endpoint does not call the client. All 17 focused controls tests passed,
in addition to the earlier mounted-editor prompt and toolbar checks.

## Color removal on the same retained renderer

Pinned `rendering/editable_test.dart:779`, “promptRect disappears when
promptRectColor is set to null,” passes. Incular paints the same explicit
`0x12345678` rectangle with a ten-pixel fixed viewport offset and removes
it when the live editor's color is unset. The selection and focus stay
intact. Restoring the color paints the same rectangle without sending a
new range, so the first absence is not an accidental prompt-state reset.
Four focused native tests passed.
