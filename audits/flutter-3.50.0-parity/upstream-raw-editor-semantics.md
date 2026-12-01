# Raw editable semantics

Pinned `widgets/editable_text_test.dart` :4729, :4779 and :4844 passed.
The mounted native editor starts as a focusable, unfocused text field.
Tapping it sets focused on the same semantic node. Updating maxLines from
1 to 3 keeps that node and reports multiline. The native TextArea role
maps to Flutter's isTextField flag as well as its separate isMultiline
flag. Independently, changing the controller's plain text while the field
is unfocused replaces the published value without changing identity or
focus. All eight focused native tests passed, including neighboring
obscuring and cursor-action controls.

## Set text on the focused empty editor

Pinned `widgets/editable_text_test.dart:5968` passed. Its Material app
only hosts this control; the native case uses a raw mounted editor.
After a real tap the same editor surface exposes focused, focusable,
LTR text-input semantics, a collapsed selection at zero, and the
set-selection and set-text editing actions. Dispatching SetText on that
node changes the live controller from empty to `how are you`. The
three focused native regressions passed, including formatting,
selection-cause and onChanged checks. The platform-specific shell
node IDs are not part of the Flutter editing-state comparison.

## Semantic copy with no visible toolbar

Pinned `widgets/editable_text_test.dart:5869` exercises the semantic
owner with both bundled selection controls while the toolbar is hidden.
The native test uses renderer-neutral controls and the same path through
the editor node and retained semantic owner. Selecting `ABCDEFG` and
dispatching Copy puts exactly that string on the clipboard without
showing a toolbar or changing the text. The paired authored probe also
checks Linux retains the range, Android collapses it to the trailing
edge, read-only allows Copy but not Cut, and an unfocused, obscured, or
selection-disabled control does not advertise either action. Cut at a
valid selection writes the same selected substring and removes only
that range. The explicit semantic callback and SetText neighbor suites
also pass. This verifies the retained owner and clipboard transfer;
AccessKit has no dedicated desktop clipboard action and no OS screen
reader invocation is claimed. Paste has separate status gating.

## Semantic Paste checks availability without reading before the action

The pinned authored Linux probe verifies a neutral selection control
advertises Paste only while the editor is focused, writable, and the
clipboard status permits it. A password editor may receive a paste
without exposing its text. A real semantic action replaces only the
selected range and collapses the caret after the insertion. On native
Incular the focused editor's capability is refreshed after clipboard
writes, activation and an explicit toolbar opening. Clean frames do not
recheck it. The browser's semantic capability is optimistic and never
requests clipboard permission; explicit Paste uses the real asynchronous
editor paste path. The clipboard spy confirms that an optimistic host
does not read or check text during semantics, even on activation, and
that dispatch reads exactly once. All 13 focused native clipboard/menu
tests passed.

Pinned originals :5697 and :5794 passed. Their legacy selection
controls override the three clipboard capabilities and handlers, including
for a collapsed selection. The
[native paired test](../../crates/incular-runtime/tests/flutter350_editor_clipboard_action_bindings.rs)
uses public semantic callback bindings on a real raw editor to cover
the same five inventories: none, Copy only, Paste only, Cut only,
and all three. It retains focus, verifies the full action list each
time, dispatches all three enabled handlers exactly once, and rejects
the same requests when the bindings are removed. These overrides own
the clipboard operations, so the editor text is unchanged. The one
action-inventory difference is Incular's portable Focus action.
This does not claim the Dart subclass API or OS screen-reader support;
the separate cases above check actual clipboard transfers.

## Browser toolbar does not preflight clipboard permission

Pinned `widgets/editable_text_test.dart:18110` passed in Chromium:
mounting the editor and showing its toolbar do not call `Clipboard.hasStrings`.
The Incular Chromium probe runs the production WebAssembly runtime,
textarea adapter, and page clipboard. It instruments the isolated
browser `navigator.clipboard.readText` entry point with fixture data.
Previously opening a custom editor toolbar invoked that entry point
before the user chose Paste. The browser toolbar and semantic owner now
both offer Paste optimistically and neither reads on presentation.
The explicit semantic action invokes one asynchronous browser read
and replaces the selected range. A read-only editor does not advertise
Paste. Twenty neighboring native toolbar tests passed, including a
nonbrowser asynchronous host's deferred availability response.
