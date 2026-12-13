# Keyed cells through two-dimensional delegate replacement

All 12 unchanged Flutter runs passed for
`widgets/two_dimensional_viewport_test.dart:2860,2912`.

- The first native case moves keys 1 and 2 from (1,1) and (1,2) to
  (0,0) and (1,1), then back. Both original element IDs remain distinct
  throughout, and their real painted bounds match their new grid slots.
- The second case replaces the delegate while keeping a keyed editor,
  comparing the same render, element, and native input-client identity.
  As a stronger control it moves the focused editor to the next column
  and returns it, without replacing its client or losing the draft.

Both native cases passed in `flutter350_two_dimensional_keyed_cells`
with a single offline Cargo job and serial tests.
