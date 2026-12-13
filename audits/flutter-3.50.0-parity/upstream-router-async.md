# Router: deferred parse and route application
Pinned Flutter source: `packages/flutter/test/widgets/router_test.dart` and
`packages/flutter/lib/src/widgets/router.dart` at
`ab2912035e160d9cad6306df307576da6128ebdb`.

| Flutter registration | Incular fixture | Compared behavior |
| --- | --- | --- |
| 87, Simple router basic functionality - asynchronized | `a_pending_parse_and_delegate_keep_the_previous_route_visible` | Initial display stays `waiting` until the initial parse and delegate both finish. During the subsequent operation the accepted `initial` stays visible; it is replaced by exactly `update` only when that route commits. |
| 129, Interrupts route parsing should not crash | `superseded_parse_never_reaches_the_delegate_even_before_the_newer_parse_finishes` | A later request invalidates the first one while both are outstanding. Completing the first parse has no visible effect, invokes no delegate, and reports no route. The second parse and delegate can still complete and render `update`. |

The tests use the actual mounted text semantics, manual UI-thread completion,
and no sleeps. The two unmodified Flutter originals passed. Additional native
checks exercise stale parse and delegate errors, back invalidation and runtime
drop, notification counts on current failure, and provider fallback after
asynchronous restoration failure. Synchronous route hooks retain their existing
typed failures and nested-commit behavior.

This pass does not claim context-dependent parsing, async pop callbacks, or
the general configuration replacement lifecycle.
