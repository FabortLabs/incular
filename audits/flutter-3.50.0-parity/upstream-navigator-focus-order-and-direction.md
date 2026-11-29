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

Pinned originals :5180 and :5205 passed. A real Incular route with
two candidates declared in the reverse of their visual order follows
its ancestor's widget-order policy. Without the ancestor, Tab selects
the visually earlier candidate under the retained default. These are
partial matches: Flutter's originals also distinguish the mounted
group by querying it directly, and the Incular default is supplied by
the tree rather than a separately inserted Navigator traversal group.

All 33 focused route-focus, focus-edge, route-result and route-semantics
tests passed. The comparison uses the pinned Linux Flutter harness;
it does not cover the browser-specific shortcuts in the original.
