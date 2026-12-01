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
