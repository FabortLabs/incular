# Sliver layout dimensions retain all four hash inputs

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`, `rendering/slivers_test.dart:1025`. The original passed.

The scroll API now exposes `SliverLayoutDimensions` and projects it from the live constraints supplied to layout builders. The focused Rust case records each value delivered to its hasher: scroll offset, preceding scroll extent, viewport main-axis extent and cross-axis extent, in Flutter order. It additionally checks equality and hashing agree for signed zero. The test does not require Rust and Dart hasher implementations to return the same integer.

The nine focused sliver protocol tests passed. This does not add a constraint-dependent extent callback to `SliverVariedExtentList`.
