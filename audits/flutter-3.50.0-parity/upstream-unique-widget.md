# UniqueWidget and mounted state lookup

The unchanged `widgets/unique_widget_test.dart:21` passed. Incular
now has a typed UniqueWidget declaration with a required global
key, a per-mount state factory, and a builder. For a mounted tree,
`current_state` resolves the existing global-key registry in O(1)
without running a builder or creating a subscription. The native API
takes an explicit tree because separate runtime trees can be used
on the same thread.

The mounted native counterpart inserts a parent above an already
inflated widget. The key, element, state identity and a mutated
value survive with exactly one state creation. Removing it clears
lookup even while an old state handle is held; a later mount gives
it a fresh state. A wrong state type returns no value. The
object-backed control also verifies that equal global identities
can mount independently in different trees but cannot claim two
branches of the same tree. A rejected duplicate leaves the original
state mounted. Two direct tests and ten existing global-key
regressions passed.

The neutral application prelude also passed a mounted size-and-state
check without enabling a design-system feature.
