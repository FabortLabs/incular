# Shortcut scope diagnostics

| Original line in widgets/shortcuts_test.dart | Native test | Comparison |
| --- | --- | --- |
| 1102 | `a_shortcuts_scope_describes_different_intent_types_and_direction` | A real typed map lists Shift + Key A for Activate and Shift + Arrow Right for directional focus, including the latter's right value. Identity hashes are normalized like Flutter's test. |
| 1130 | `a_shortcuts_debug_label_replaces_the_map_description` | The supplied label replaces the map in the one visible diagnostic. The existing mounted focus-label test confirms its full prefixed label is unchanged. |
| 1152 | `an_unmanaged_scope_reports_the_map_without_a_manager_property` | A plain scope reports the effective binding, with no manager property. |
| 1176 | `a_managed_scope_reports_its_manager_and_the_current_effective_map` | An actual native manager appears first, followed by its effective map. The native control replaces A+B with C and both properties update without replacing the scope. Unlike Dart's mock subclass, the native fixture is a ShortcutManager. |

All four unchanged Flutter registrations and the four native diagnostic
tests passed. Two focused prioritized-intent and three mounted scope
regressions also passed. Every registration in this Flutter shortcut file
now has an explicit disposition.
