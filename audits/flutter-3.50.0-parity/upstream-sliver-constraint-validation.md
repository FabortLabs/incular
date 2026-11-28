# Validate raw sliver constraints without hiding invalid fields

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`, `rendering/slivers_test.dart:948` and `:988`. Both originals passed.

The Rust raw validator returns a typed error instead of throwing. Its message matches every original line and the ordered snapshot of the offending constraints, including the repeated scroll-offset NaN diagnostic, the distinct sign for cache origin, and the final normalization check. Callers can specify the physical cross axis and user direction; otherwise the viewport's conventional perpendicular axis and idle user direction are used. A control verifies legitimate negative overlap and cache origin, and rejects two axes that are parallel.

This validates the values actually supplied. It does not alter the existing normalized constructor or revalidate every frame. Eight focused protocol tests and three existing sliver tests passed. No full workspace tests were run.
