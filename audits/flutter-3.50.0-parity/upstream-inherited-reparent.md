# Inherited lookups across keyed reparenting
Pinned Flutter: `packages/flutter/test/widgets/inherited_test.dart`
at `ab2912035e160d9cad6306df307576da6128ebdb`.

| Upstream registration | Verified on a mounted Incular tree |
| --- | --- |
| 167, inherited state reparent | Replacing the enclosing provider keeps the globally keyed element and its dependent reads the new parent. |
| 422, previously missing lookup | A tracked missing lookup logs `None` once. Inserting a provider rebuilds the same element and supplies 3. |
| 448, no subscriptions | Reparenting a globally keyed child beneath a new provider does not run its independent builder again. |
| 471, other subscription | A retained child with an inherited dependency rebuilds once on reactivation, even when the dependency is on a stable inner provider. |
| 498, untracked notifier lookup | The non-subscribing lookup returns the exact nearest notifier. Notifying and presenting the same tree do not rerun the builder. |

The initial native :448 test showed an unwanted second build. Reactivation
now retains a builder's cached child if that builder never consumed inherited
state. Constraints, a new descriptor, actual dependencies, and render-context
changes retain their own invalidation paths.

Five unmodified Flutter originals and 37 focused native cases passed.
