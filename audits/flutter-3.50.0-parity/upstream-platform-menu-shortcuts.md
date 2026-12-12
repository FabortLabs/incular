# Platform menu shortcut serialization

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`,
`packages/flutter/test/widgets/platform_menu_bar_test.dart`.

| Original case | Incular assertion | Result |
| --- | --- | --- |
| :218, character constructor | `?` emits `shortcutCharacter` (not `shortcutTrigger`) and modifiers `0` / `13` | Paired match |
| :236, modifier constructor | Home emits numeric logical key ID `0x100000306` (not a display label) and the full mask `0` / `15` | Paired match |

The native test also checks each individual bit: Meta = 1, Shift = 2,
Alt = 4, Control = 8. The JSON representation deliberately does not use the
native `ShortcutModifiers` bit order. Its character form preserves Flutter's
one-UTF-16-unit constraint and does not accept a separate Shift flag. A
logical modifier key cannot itself be the shortcut trigger in debug builds.

Evidence: both unchanged Flutter cases pass with `--concurrency=1`.
The Incular fixture is `flutter350_platform_menu_shortcut_wire`. These
comparisons cover the public nested shortcut value only. They do not establish
parity for the complete `Menu.setMenus` transport, event delegation, or any
OS-specific native keyboard behavior.
