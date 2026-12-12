# Linux keypad navigation delegated to the browser

Pinned Flutter's unchanged `widgets/default_text_editing_shortcuts_test.dart:864`
Linux variant passed in headless Chromium. With NumLock off and the caret at
the end of "Flutter", synthetic numpad 4 does not move it: the browser would
perform the edit, not the framework's shortcut dispatcher.

The native mounted editor gets the same no-lock physical Numpad4 and a
browser ArrowLeft payload. Both its raw-only and combined typed/raw
compatibility routes leave the focused caret at 7 in browser mode. With
browser ownership disabled the same inputs move the retained caret to 6
without changing the text. This checks the framework boundary; actual browser
caret movement is not part of the original synthetic-input assertion.
All 11 adjacent native character-action and keypad checks passed.
