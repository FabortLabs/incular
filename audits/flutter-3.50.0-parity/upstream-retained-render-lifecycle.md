# Global-key counts and render-object lifetime

Four pinned originals passed in `widgets/framework_test.dart:1755,1906,
1920,1948`. Native global-key counts follow the actual retained registry:
a keyed parent counts once across a child update, a keyed descendant adds
one, and removing both returns the count to baseline.

After a real Placeholder is removed, neither its former element nor its
former render ID resolves; the render arena and the element ownership are
both gone. The checked query also rejects a temporarily parked GlobalKey
before it is adopted or disposed. A remounted widget with that same key
receives a new element identity; a hash map distinguishes the old and new
owners rather than treating the current slot as the old object.

The standalone subtype identity-hash controls remain partial. Incular
uses one generational identity type rather than public Element subclasses.
Ten focused native lifecycle and key tests passed.

## Effective render lookup after stateful disposal

The unchanged :1920 original passed again. A live native stateful
component forwards effective lookup to its actual 12 × 12 child render,
not its bookkeeping proxy. A build context and a lookup by element ID
resolve the same render. After removing the stateful component, the
former effective render is gone and the old ID returns the typed
`Unmounted` error with a mounted-state hint. Recreating the same keyed
component does not make its old ID valid. A parked GlobalKey still
returns `AwaitingReattachment`, not a render awaiting adoption.

Fifteen focused native lifecycle tests passed. This is a paired
difference: Flutter throws its Dart diagnostic including the defunct
StatefulElement description; native returns a typed tree-local error.
