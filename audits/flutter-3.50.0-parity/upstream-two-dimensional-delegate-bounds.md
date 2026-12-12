# Finite two-dimensional delegate bounds

Compared the unchanged pinned Flutter registrations in
`packages/flutter/test/widgets/two_dimensional_viewport_test.dart`:

- Line 81: requests past either inclusive builder maximum return no child.
  The native test additionally checks that the builder is never called for
  these requests and is called once for the last valid cell.
- Line 112: both axes accept −1 (zero children) and reject smaller maxima,
  at construction and on update. Incular uses a typed error instead of a
  Dart assertion and leaves the prior bounds intact when an update fails.
- Line 536: a list delegate returns no child outside the grid. The native
  test also checks an absent cell in a ragged row and an empty list.

All 13 expanded Flutter runs passed: six platform variants each for
lines 81 and 536, plus the non-variant line 112. The four native checks
passed with `cargo test --locked --offline -j1 -p incular-widgets --test
flutter350_two_dimensional_delegate_bounds -- --test-threads=1`. The
fourth check mounts a viewport and verifies that changing bounds grows
the retained grid, empties it on one axis, and restores it. An unbounded
(nullable) maximum is not covered by these finite-bound matches.
