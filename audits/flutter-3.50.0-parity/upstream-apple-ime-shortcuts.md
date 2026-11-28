# Apple keyboard ownership with a focused editor

Reference: pinned Flutter 3.50.0, `widgets/default_text_editing_shortcuts_test.dart`,
iOS registrations **60, 84, 108** and macOS registrations **139, 164, 189,
214, 239, 285**. All nine exact registrations passed.

The mounted counterpart `flutter350_apple_ime_shortcuts` installs the real
Flutter text-input handler. On iOS it drives Backspace and Delete with
neither modifier, Option, Shift, and Option+Shift. Each lets the host
handle the edit without touching the focused controller. Adding Command
instead still invokes the framework's line deletion in both directions,
with or without Shift. On macOS both Option+Arrow and Command+Arrow,
including alternating and repeated keys, leave the focused editor's
selection alone. The corresponding incoming platform selector then
moves the real caret through the same messenger, exactly once.

The bridge hands off the Apple editor's platform-owned shortcuts only
while its handler is installed, retaining native Incular fallback for
a shell without a Flutter text host. The tests also retire the live
messenger and verify the fallback returns. This checks framework
routing on mounted editors, not a physical Apple keyboard or IME.
The distinct cases with focus above an editor are not counted here.
