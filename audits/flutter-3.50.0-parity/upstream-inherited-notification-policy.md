# Inherited scope notification policy
Pinned Flutter: `packages/flutter/test/widgets/inherited_test.dart:141`
at `ab2912035e160d9cad6306df307576da6128ebdb`.

A stable mounted dependent sees the first provider and the third, but it
does not rebuild when the replacement provider returns false from its
notification policy. The same exact sequence passes in Incular. The
predicate also observes that the third provider follows the second
rather than the first. A fourth quiet replacement is readable after an
independent rebuild, confirming that suppression does not leave a stale
inherited value.

The typed policy controls invalidation, not value storage. Existing
unconditional scopes retain their previous behavior. The original
Flutter registration and 17 focused Incular checks passed.
