# Animated grid mutations

Seven pinned Flutter 3.50.0 originals passed:
`packages/flutter/test/widgets/animated_grid_test.dart:55,124,157,238,295,375,426`.

[Native grid tests](../../crates/incular-runtime/tests/flutter350_sliver_animated_grid.rs)
mount the retained sliver and box viewport rather than testing only the
mutation controller in isolation.

- Initial items start at 1. Insertion starts at 0, reaches 0.5 in 50 ms,
  and reaches 1 in 100 ms. Repeated front insertions keep the old item
  fully expanded and retain its identity as the logical index shifts.
  Two items added in a batch use the same clock. Settled positions are
  the same 100 px columns as in Flutter.
- An item disappears from logical data immediately on removal, but the
  outgoing builder holds its physical column through the reverse transition.
  At 50 ms the old item delivers 0.5 while live items still deliver 1.
  Only after the animation settles do the following columns move left.
  Bulk removal switches off all live builders at once and removes the
  distinct outgoing tiles after settling.
- The box viewport dispatches both single and bulk operations to the same
  retained grid with the configured count and builder. The original's
  Dart widget-tree introspection is represented by mounted count, child
  identity and actual mutations, not by fabricating an intermediate Rust
  widget type solely for inspection.
- With two real 100 px list rows before the grid, the grid stays at
  y=200 during append and reverse animation. Its first surviving tile
  occupies x=100 halfway through removal and x=0 after settling.
