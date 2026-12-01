# Dry baseline measurements and retained layout share constraint work

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`, `rendering/cached_intrinsics_test.dart:169`. The original passed.

Incular's mounted fixture lays out a baseline child at 200 × 200, queries its dry baseline twice at the same loosened bounds, then probes 10 × 10 without moving the live child. Wet layout at 10 × 10 returns that predicted baseline. The expensive constraint mapper runs once for each pair of bounds, and the later wet pass reuses the dry mapping. Previously the first two same-bound dry calls caused two additional mapper calls.

Dry baseline values remain scoped to render identity and constraints, and share layout invalidation with intrinsic results. Explicit dry probes cache distinct mappings, while a path that only performs wet layout retains just its most recent mapping, so continuous resize cannot accumulate one cache entry per frame.

This is a paired debug-contract difference: Incular now shares the mapped geometry for retained boxes but does not reproduce Flutter's extra debug-only `computeDryBaseline` calls on arbitrary user-defined RenderBox subclasses. Focused suites passed: 7 box constraints, 3 retained measurements, 11 constraint transforms, 10 LayoutBuilder/baseline, and 2 proxy baselines. No full workspace tests were run.
