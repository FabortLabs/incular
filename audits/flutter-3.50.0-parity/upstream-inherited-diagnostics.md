# Inherited provider diagnostics

Pinned widgets/inherited_dependencies_test.dart:10 passed. The mounted
Directionality node reports ltr, then rtl, while Builder keeps the same
element and lists the same keyed provider in its dependencies. Reading
the diagnostic does not rebuild the widget or register any subscription.
When two ancestors publish equal values, only the actual nearest
provider is listed; a nontracking lookup reports no dependency.

The paired difference is the whole-tree debug string: Incular reports
native render measurements rather than Flutter's RenderConstrainedBox
string and formats its own element identities. Both focused new cases
and all seven selected native checks passed.

## Alphabetical dependencies and inherited focus order

Pinned widgets/framework_test.dart:1711 passed. After registering
FocusTraversalOrder, Directionality and MediaQuery dependencies out of
order, native diagnostics return exactly [Directionality,
FocusTraversalOrder, MediaQuery]. Native uses a real mounted consumer
instead of constructing an unbound test element.

A focus order now reaches eligible descendants below ordinary wrappers.
The public lookup is nontracking, so changing 5 to 1 does not rebuild
the child, but its next independent rebuild sees 1. Reading the order
does not falsely add a diagnostic subscription. The separate authored
pinned controls in focus_order_inheritance_reference_test.dart verify
both the live lookup and the actual 1-then-2 traversal. The authored
controls add no upstream registration credit. Thirty-seven selected
native tests passed.
