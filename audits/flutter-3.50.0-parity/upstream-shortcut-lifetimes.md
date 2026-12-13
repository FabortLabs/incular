# Shortcut manager and registry lifetime diagnostics

Both unchanged pinned `widgets/shortcuts_test.dart` registrations passed.
The actual runtime title for the interpolated line 858 is
`Shortcuts ShortcutManager dispatches object creation in constructor`.

| Original line | Native test | Comparison |
| --- | --- | --- |
| 858 | `a_shortcut_manager_dispatches_one_explicit_lifetime_and_stops_its_mounted_scope` | A manager emits one create and one explicit dispose for the same diagnostic identity. An existing clone and the still-mounted scope neither delay the event nor reactivate a previously working shortcut. |
| 2136 | `a_shortcut_registry_dispatches_one_explicit_lifetime_and_invalidates_retained_tokens` | Registry creation/disposal have the same identity. After explicit disposal both new registration and replacement by a retained token fail. A previously working real focus-routed binding no longer runs. |

A second dispose and dropping the retained clones produce no new event.
The dedicated native disposal target passed both tests, alongside the
five manager and thirteen registrar regressions.
