# Sliver prefix extents and real scroll positions

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`, `rendering/slivers_test.dart:752`, `:767`, and `:789`. The three original tests passed.

The mounted sliver builders receive 0 preceding extent on the first 150-pixel sliver and 0, 150, 300 across three slivers. On an actual controller jump to 100, the first builder now receives local scroll offset 100 rather than stale 0. The next sliver still has local offset 0, and the last keeps preceding extent 300 while it paints at global y=200. The mounted test uses a 300-pixel-high viewport to make offset 100 reachable; Flutter's fixed-offset render fixture does not need the shorter viewport.

A SliverLayoutBuilder now declares scroll-offset dependency because its closure can read the whole SliverConstraints. A covered cache still avoids relayout for delegates that do not depend on the offset. Focused Rust tests passed: 9 SliverLayoutBuilder and 10 viewport reveal cases. No full workspace tests were run.
