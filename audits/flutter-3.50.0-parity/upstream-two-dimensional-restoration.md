# Restoration of mounted two-dimensional scroll positions

The unchanged originals in `widgets/two_dimensional_viewport_test.dart`
at lines 937 and 1015 passed on all six target-platform variants.

A mounted native scroll view with an explicit restoration ID now binds its
positions under that ID with Flutter's distinct scope names:
`InnerHorizontalTwoDimensionalScrollable` and
`OuterVerticalTwoDimensionalScrollable`. A scroll view with no ID does not
save offsets. Another explicitly named grid under the same root cannot
restore the first grid's offsets.

- **937, paired:** both axis scopes use the pinned identifiers, and a
  mounted cell's builder resolves the actual grid-owned parent scope.
  Replacing the parent backend updates an already-mounted descendant to
  the new scope. A grid without an identifier resolves no restoration
  scope even when embedded inside an enabled parent.
- **1015, paired:** both axes restore through a fresh mounted view and
  through replacement of the restoration bucket on an already-mounted
  grid. The native fixture saves asymmetrical offsets (137,263) instead
  of two equal values, moves the live grid back to (0,0), and applies the
  saved checkpoint. A cell physically projects to (263,137) both after
  relaunch and after live rollback; live rollback retains the same
  element and controllers.

The three focused native cases in
`flutter350_two_dimensional_restoration` passed with one offline Cargo job
and single-threaded tests. The additional asymmetry and namespace
controls do not count as additional upstream cases.

The grid keep-alive checks and Runtime restoration bucket and regression
controls also passed after the scope change.
