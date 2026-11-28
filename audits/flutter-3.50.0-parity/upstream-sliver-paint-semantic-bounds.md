# Box sliver paint and accessibility bounds

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`, `rendering/slivers_test.dart:713` and `:732`. Both original tests passed.

A real sliver adapter reports paint extent 150 in the mounted 800 × 600 viewport. The native probe checks the actual display-list rectangle and the installed accessibility node, not just the child's requested size. Both are exactly 800 × 150 vertically and 150 × 600 horizontally, with origin (0, 0) and the accessibility node visible. The box asks for 400 pixels cross-axis in both cases, so the result also verifies the enforced viewport cross-axis constraint.

All 11 focused sliver geometry tests passed. No production changes or full workspace tests were needed.
