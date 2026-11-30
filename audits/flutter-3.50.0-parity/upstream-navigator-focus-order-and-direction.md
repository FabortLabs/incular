# Navigator focus order and directional route edges

## Nested directional focus

The pinned Flutter original at `widgets/navigator_test.dart:6288`
passed. It moves up and down from the first and last stops inside a
nested route. Stop leaves focus on the same stop; closed loop wraps
inside the route; parent scope crosses to the nearest outer stop; and
leave-view clears focus from all four stops. All eight transitions
match in a real Incular runtime with a nested route outlet.

Incular previously had directional policies on focus nodes but did
not carry a route-specific policy through navigation. Route, Page and
PageRouteBuilder now carry it independently of the Tab edge behavior.
Reconciliation applies it to the retained scope only when that scope
mounts, not when a widget is built speculatively. A keyed Page update
keeps the route and scope identity, replaces the directional policy,
and resets to Stop if the override is omitted. The native fixture
checks all of these properties.

## Inherited and default Tab order

Pinned originals :5180 and :5205 passed. Navigator now inserts an
actual mounted traversal group, using the nearest applicable policy
or reading order if none applies. The page's own builder queries
the mounted group through FocusTraversalGroup::of without subscribing
to future rebuilds. It sees widget order with an explicit ancestor
and reading order without one.

Both fixtures also dispatch real Tab keys to three targets in
deliberately different widget and visual orders. The tests verify the
same policy that the page sees is the one that moves focus. The group
copies custom policy and focus-request handles without creating an
alternative order for inherited policies.

Twenty-four focused focus tests and sixty-two neighboring mounted
navigation and dialog regressions passed.
