# SelectableRegion handle-drag magnifier

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`, `packages/flutter/test/widgets/selectable_region_test.dart:5346`. The original magnifier test passed.

The mounted Incular probe selects “rabbits” in the original sentence and drags its first handle twice, across the far endpoint. The supplied lens mounts on drag, receives the unsnapped gesture position and the moving endpoint's zero-width caret, and disappears on release. A second run checks cancellation. As in Flutter's SelectableRegion, both reported bounds are the size of the region, not the glyph or line. The region reuses the existing renderer-independent magnifier layer and leaves the default disabled.

The focused Rust handle and text-context-menu suites passed (9 and 15 tests). No full workspace tests were run.
