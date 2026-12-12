# Retained baselines after parent and child relayout

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`, `rendering/cached_intrinsics_test.dart:123`. The original passed.

Incular uses a mounted, instrumented constraint-transform box containing a centered shaped paragraph rather than a synthetic RenderBox subclass. The measured child's paint offset is the negative of its actual retained baseline. Increasing the same root from 200 to 300 high moves that baseline by exactly 50; one fresh child layout occurs. A child-only configuration invalidation marks the existing baseline parent dirty and causes exactly one more measurement. Finally, changing only the parent's target baseline moves the child by 7 while reusing its unchanged measurement. The observed child layout counts are 1, 2, 3, 3, with no replacement of the measured widget.

Both focused cache/geometry tests passed. This is test coverage of existing wet-layout behavior, not a claim that dry and actual baseline measurements share a cache. No full workspace tests were run.
