# Router: inherited parsing dependencies and route update ordering
Pinned Flutter: `packages/flutter/test/widgets/router_test.dart` at
`ab2912035e160d9cad6306df307576da6128ebdb`.

| Flutter registration | Compared behavior |
| --- | --- |
| 47, respects update order | A delegate route update and a tracked inherited change in the same frame preserve the newer delegate route. The mounted label and accepted route both stay `update`; the parser is not fed the stale startup URI. |
| 1500, tracked dependencies reparse | A context parser actually reads the nearest DefaultTextStyle paragraph settings. Changing the maximum line count from one to two reparses and renders `2`. |
| 1553, untracked dependencies do not reparse | A non-subscribing DefaultTextStyle lookup reads the initial setting but is not invalidated when it changes. The displayed route remains `1`. |
| 1608, delegate dependencies do not reparse | A delegate builder sees the new ambient line count and changes its label from `1` to `2`, while the separate parsing builder logs only the original request. |

Context-aware parsers get an actual mounted BuildContext, not a copied global
style or an observation from the delegate. Platform updates for them are
coalesced at that context; a regression verifies that the latest URI sees the
latest dependency without applying the superseded route. The synchronous and
context-free deferred hooks retain their existing timing.

Verification: all four original Flutter registrations, five focused native
context tests, and twelve deferred/reporting route regressions passed.
