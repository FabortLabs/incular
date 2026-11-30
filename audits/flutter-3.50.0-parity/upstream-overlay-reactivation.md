# Portal reactivation, simultaneous hide, and mounted tree walk

The four unchanged `widgets/overlay_portal_test.dart` registrations
at :340, :370, :500 and :536 passed. The two identical test names
were both executed, once for moving the keyed overlay ancestor and
once for moving the keyed portal within a column.

The mounted native fixtures verify the real retained behavior:
inserting a wrapper around the globally keyed overlay owner keeps
the popup identity and its hit target. Moving the portal down a
15-pixel column slot also retains the existing popup while the
ordinary anchor moves. Hiding the portal while the ancestor moves
in the same frame removes the old child and its ink; tapping where
it used to be does not reach the retired popup.

A portal inside a loosely constrained Positioned has no child to
visit while hidden. Opening it makes the same keyed target reachable
by walking actual retained children, and the live render subtree
has no remaining layout dirtiness. This compares the observable
tree and reactivation behavior, not Flutter's private OverlayEntry
theater representation. All four focused native checks passed.
