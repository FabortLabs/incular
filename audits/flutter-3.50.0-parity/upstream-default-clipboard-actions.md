# Default clipboard intents with focus above an editor

The exact pinned Flutter 3.50.0 registrations **1123** and **1168** in
`widgets/default_text_editing_shortcuts_test.dart` pass on each of their
three platform variants: Android, Linux, and Windows.

The mounted Rust native fixture installs typed clipboard actions around
the focus node above an inactive editor. Ctrl+X/C/V and their IBM CUA
equivalents (Shift+Delete, Ctrl+Insert, Shift+Insert) dispatch exactly one
cut, copy, or paste through its real action scope. The copy/cut intents
differ by the collapse flag and both carry the keyboard cause; paste
also carries the keyboard cause. No chord moves focus or mutates the
unfocused editor. Focused editors without an override still use the
existing clipboard operations and lifetime checks. These match the
framework-level dispatch, not a system clipboard's UI.
