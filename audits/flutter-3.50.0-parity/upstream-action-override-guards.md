# Action override guards and typed overrides

| Original line in widgets/actions_test.dart | Native test | Comparison |
| --- | --- | --- |
| 1651 | `a_mounted_recursive_override_reports_enablement_and_unwinds_without_sticking` | A real nested action scope encounters an enablement cycle on the resolved mounted override. It reports the recursive assert before any callback. A subsequent valid lookup runs the outer override once, proving the guard is reset during unwinding. |
| 1720 | `an_override_cannot_delegate_a_foreign_intent_through_the_resolved_action_chain` | Delegating another command through a resolved chain reports a typed incompatibility and does not invoke either the default or the otherwise-valid foreign action. The original infallible native method still reports Ignored for the invalid delegation. |
| 1759 | `a_broad_do_nothing_behavior_can_override_a_more_specific_default` | The reusable broad DoNothing behavior in an enclosing mounted scope suppresses the inner command's callback. |
| 1800 | `a_specific_ancestor_can_override_a_broad_do_nothing_default` | The inverse nesting runs the enclosing specific action exactly once over the inner overridable no-op. |
| 1846 | `an_incompatible_typed_action_lookup_does_not_attempt_a_cast_or_call_a_callback` (partial) | Optional lookup returns none and strict lookup names the unmatched type. Rust's typed registries do not support the Dart generic cast that this original diagnoses; the Dart-specific limitation wording is not claimed. |

All five original registrations passed unchanged in the pinned reference.
The five native comparisons, nine existing override tests, and the explicit
replacement-payload regression passed. The native guard is for debug
override diagnostics and does not run against ordinary actions.
