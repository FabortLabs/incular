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
