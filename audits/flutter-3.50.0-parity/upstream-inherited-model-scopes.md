# InheritedModel selection and invalidation

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`,
`packages/flutter/test/widgets/inherited_model_test.dart`. The original
basics (:71), missing ancestor (:191), inner shadow (:209), and
changing supported aspects (:333) passed using the Linux reference runner.

The native tests build a real retained widget tree and record the values
and rebuild counts of individual descendant builders. A missing provider
returns no value. With nested providers, an aspect takes the nearest model
that supports it; an unconditional lookup takes the nearest model
regardless of supported aspects. If no ancestor supports an aspect, the
lookup returns the outermost available model. A provider that was skipped
is still observed, so it can take over when it starts supporting that
aspect. When it stops supporting the aspect, the retained descendant
reads the outer model again in the same layout. Updating values rebuilds
the affected descendants without rebuilding unrelated aspect consumers.

The model's retained scope is stable even when its data changes.
Invalidation is drained after the scope's child is reconciled and before
its cached child layout can be reused. This keeps a value change separate
from structural scope changes.

22 focused native tests passed (5 model fixtures, 13 inherited data and
context checks, 4 deferred global-key ordering checks).

## Unconditional dependency and complete aspect groups

The fifth original (:511) also passed. The native fixture reproduces
the build counts 1, 2, 2, 3, 4 through initial A/B reads, changing A,
changing unrelated C, upgrading to all while changing A, and changing C
again. The predicate sees exactly one set containing A and B before
the upgrade; reads after the upgrade do not change the registration,
and the predicate is bypassed. Native code uses a nonallocating enum
variant for the unconditional sentinel instead of Dart element subclass
hooks and a canonical empty set. The underlying retained source has one
subscription across rebuilds and none once the context clears.

The supplemental fixture requires both A and B in the same predicate.
The dependent that read both rebuilds while the neighbor that only read
A does not. Repeating a read does not add a second aspect or invoke
the predicate twice. The seven model fixtures and 17 neighboring widget
checks all passed after the change.

All seven focused core reactivity checks also passed.
