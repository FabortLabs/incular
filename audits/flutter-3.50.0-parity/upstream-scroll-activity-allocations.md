# Debug allocation events for scrolling lifetimes

The pinned Flutter registrations at `widgets/scroll_activity_test.dart`
lines 341 and 351 both pass. They construct and dispose one scroll
activity and one drag controller, expecting one create and one dispose
event per object.

The native counterparts exercise `OwnedActivity` and a live physical
drag contact. Observers receive the respective `ScrollActivity` or
`ScrollDragController` class name in the `widgets` library, with
exactly one Created event and one Disposed event sharing the same
identity. The contact's disposal is separate from the owning activity:
the activity can continue ballistically after the contact ends.
An interruption or teardown does not dispose the contact twice or
cancel a newer driver. Observers can inspect the controller without
borrowing conflicts. No diagnostic lifetime is allocated without an
observer, and release builds omit the instrumentation.

These tests compare the individual create/dispose contract, not total
object counts across a full gesture pipeline. The three targeted
allocation checks and nine adjacent ownership and notification checks pass.
