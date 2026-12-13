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

## Moving the child between the anchor and the overlay

The unchanged :2205, :2262 and :2837 originals passed. The native
swap uses 50 tight ancestors and two global keys. Exchanging
the regular child with the popup keeps both mounted IDs and
exchanges their exact occupying geometry. The old state setter
still updates the mounted counter, primary focus is not lost,
and the original coordinates now deliver clicks to the swapped
widgets. The authored pinned Focus and counter probe independently
checks both identities, the focus notification sequence and the
hit order.

The second native case hides one portal and shows another in
the same frame. Both keyed children transfer; the old popup
region has no hit target and exactly one overlay remains. The
third replaces the whole keyed overlay host. The original host
leaves the tree, the new host provides its 25-pixel inset instead
of 10, and the popup remains the same mounted element and paints
once. All seven focused native cases passed.
