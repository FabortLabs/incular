# Pop result and route presentation completion

The pinned `widgets/page_transitions_test.dart:221` original passed.
Its MaterialApp supplies the test host only; the compared behavior is
the neutral PageRouteBuilder lifecycle, not a Material transition style.

On the native mounted `RouteOutlet`, both waits are pending through
push and after the entering route settles. Popping delivers the logical
result without waiting for the animation. At the first reverse frame,
and 100 and 200 ms later, the keyed route still exists and its visual
completion remains pending. Once the exit finishes and the retained
element is gone, the disposal callback fires once and both independent
waiters complete. A late waiter can also observe the completed state.
Pushing a copy of an installed route produces a new completion signal,
never carrying the old installation's signal.

The additive `Navigator::push_with_result_and_completion` method
returns the usual typed, single-consumer pop result and a separate
unit-valued presentation completion. The latter is tied to actual
release of the presented widget, not a separate duration or clock.
Thirty-nine focused route results, disposal, and transition tests passed.
