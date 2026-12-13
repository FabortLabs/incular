# Intent and Actions diagnostic properties

The three `Diagnostics` registrations in pinned `widgets/actions_test.dart`
passed unchanged.

| Original line | Native test | Comparison |
| --- | --- | --- |
| 1156 | `a_default_intent_has_no_extra_diagnostic_properties` | An ordinary typed Intent has no extra visible properties. |
| 1172 | `empty_actions_can_report_an_explicit_dispatcher_and_an_empty_map` | An explicit dispatcher is reported before the empty action map. |
| 1195 | `action_scope_reports_the_actual_typed_registration_without_invoking_it` | The actual native typed registration renders `TestIntent: TestAction` with its identity, and the dispatcher remains first. Inspecting the map does not run any action. |

Native identity hashes are normalized in the comparison. The dedicated
diagnostics target passed all three tests and all five focused
action-override guard regressions also passed. Every registration in the
pinned Actions file now has an explicit disposition.
