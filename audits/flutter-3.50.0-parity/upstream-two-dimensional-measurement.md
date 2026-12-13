# Two-dimensional viewport size constraints and intrinsic queries

All 18 unchanged pinned runs passed for
`widgets/two_dimensional_viewport_test.dart:2021,2058,2387`
(six target-platform variants per registration).

- **2021:** Live layout rejects a grid placed unbounded in a Row or a
  Column. It reports the offending axis before asking the delegate for a
  child or attaching either position.
- **2058:** The checked dry query rejects unbounded width, height, or
  both. Finite dry constraints return their maximum size, without
  mounting cells, changing wet geometry, or attaching either position.
- **2387:** All four checked intrinsic queries on a grid reject the
  request with the unsupported-intrinsics diagnostic instead of trying
  to infer a size from a lazy child window. Optional intrinsic queries
  continue to return no result.

The three native tests initially failed at these boundaries. They and
the checked-intrinsics, dry proxy, viewport guard, and two-dimensional
scroll/scrollbar controls now pass with one offline Cargo job and serial
tests. Rust checked APIs express the Flutter assertions as errors.
