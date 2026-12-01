# Retaining state across widget and lazy-list reparenting

The pinned `widgets/reparent_state_test.dart` cases :52, :123, :182,
:215 and :258 all passed. Each mounted Incular counterpart allocates
its marker state during mount, mutates it before moving the widget,
and checks both the actual state instance and the marker afterward.
Reusing the input descriptor alone could not pass these checks.

- Two keyed siblings swap positions while their unkeyed descendant
  retains its own state. Both the colored-wrapper fixture and the
  direct multichild fixture then move the surviving keyed child
  into a centered wrapper and verify the other key is removed.
- One keyed widget moves into the materialized row of a fixed-extent
  ListView and out again, without losing its marker.
- A keyed sibling moves behind and back ahead of an unkeyed box,
  then separate fixtures move the keyed child under either parent
  and back to its original sibling slot.

All five native tests also check retained-tree invariants after each
layout. No implementation change was needed for these scenarios.
