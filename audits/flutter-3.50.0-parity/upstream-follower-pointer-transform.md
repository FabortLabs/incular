# Follower hit testing delegates to a nested transform

Pinned Flutter 3.50.0, `ab2912035e160d9cad6306df307576da6128ebdb`.

The authored reference starts with a linked CompositedTransformFollower
whose 20 × 20 child is translated 24 px beyond the follower's layout
bounds. Real pointer events on that painted child reach the child's
listener at local positions (0, 11) and (1, 11). A point inside the
follower's ordinary box but outside the translated child instead reaches
the listener behind it. The trailing edge is excluded. Removing the
leader and allowing unlinked display moves the pointer target to the
normal layout position; disabling that display removes the hit entirely.

Incular previously filtered the inverse-mapped point against the direct
child's untransformed layout size before that child could apply its
own transform. The follower now delegates to its child without that
extra rectangle, retaining the existing link visibility check. Both
native hit paths and the actual raw pointer deliveries agree with the
Flutter observations. One pinned fixture and 26 focused native tests
passed, including the existing linked-layer and fitted-box cases.
The native test helpers now also recognize the current Canvas commands
without treating fills of a clip as separate geometry. This authored
evidence does not change the original registration count.
