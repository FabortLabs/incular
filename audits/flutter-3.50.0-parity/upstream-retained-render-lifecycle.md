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

The detailed Dart inactive-element exception and its standalone subtype
identity-hash controls are partial. Incular returns a typed inactive or
unmounted error and uses one generational identity type rather than
public Element subclasses. Ten focused native lifecycle and key tests passed.
