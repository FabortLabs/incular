# RotatedBox layout, hit testing, and dry dimensions

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`, `widgets/rotated_box_test.dart:9` and `:53`, plus `rendering/rotated_box.dart:44–74`. Both original tests and the separately authored reference fixture `reference-probes/test/rotated_box_intrinsic_edges_test.dart` passed.

The mounted Incular cases reproduce the original 65 × 175 rotated row, both exact click coordinates (420, 280 and 380, 320), and the zero-area frame with a genuinely absent child. An absent child also reports zero for all four intrinsic queries and respects both imposed minimum dimensions in dry and real layout.

The authored pair tests all four distinct query types through even, odd, and negative turns. It tests a retained turn change after priming the cache, cross-extent forwarding to a wrapping paragraph, distinct min/max queries, and a neighboring flex child's combined width. Before the fix the native direct and parent queries returned `None`. The authored probe is separate from the tally of original registrations.

Focused native suites passed: 6 mounted transform pivots, 9 Wrap intrinsic cases, 4 RotatedBox intrinsic cases, and 18 retained transform geometry cases. No full workspace tests were run.
