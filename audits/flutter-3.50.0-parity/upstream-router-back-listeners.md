# Router: back listener lifecycle and recursive priority
Pinned Flutter: `packages/flutter/test/widgets/router_test.dart` and
`packages/flutter/lib/src/widgets/router.dart` at
`ab2912035e160d9cad6306df307576da6128ebdb`.

Incular fixture:
`crates/incular-runtime/tests/flutter350_widgets_app_router_back_listeners.rs`.
The tests mount real router/delegate trees, dispatch from the actual root,
and assert the callback sequence and next frame's visible text.

| Flutter case | Compared behavior |
| --- | --- |
| 539, recursive priority | With four mounted routers, only the deepest dispatcher takes priority. The root dispatch reaches that delegate without manually promoting either intermediate. |
| 1109, listener before root | A listener under a router receives back through the inherited dispatcher instead of the router delegate. |
| 1158, changed callback | Updating the mounted listener runs the replacement callback, not the original or router callback. |
| 1235, removed callback | Removing a listener restores the router callback. Incular additionally confirms that keeping the original widget descriptor alive does not keep its registration alive. |
| 1299, nested listener | The deepest listener gets first refusal and consumes the back request. |
| 1352, declining nested listener | A false child runs before the outer listener; the outer listener's route wins and the router callback is not invoked. |

Before the fix, Incular skipped all mounted Router back listeners and did not
promote nested dispatchers recursively. Explicitly supplied Navigator
dispatchers are separate from the Router's dispatcher and remain supported.

Verification: six focused Incular cases, nine related Incular regressions,
and all six original pinned Flutter cases passed.
