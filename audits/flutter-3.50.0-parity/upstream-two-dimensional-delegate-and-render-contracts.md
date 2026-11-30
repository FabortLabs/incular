# Two-dimensional delegate rebuilds and render extension contracts

The nine remaining originals from `widgets/two_dimensional_viewport_test.dart`
passed unchanged in 49 expansions.

| Line | Native result |
| --- | --- |
| 186 | Partial. A real retained builder panic leaves the metric pair usable on retry, but raw Rust panics propagate instead of reporting one Flutter error and continuing with a framework-owned error widget. |
| 212 | The direct lazy rebuild hook returns true even for itself. Republishing the identical retained descriptor still reuses cells; publishing a different builder actually invokes it. |
| 567 | The eager rebuild hook returns false for the same immutable row list and true for a different list. A new descriptor over the shared rows keeps the mounted cell and its builder count; replacing the rows with an empty list removes the cell. |
| 1047 | Partial. Both mounted positions are independently attached, and axis validation, default clip, wheel direction, and restoration IDs have live tests. Native does not construct Flutter's two nested Scrollable widgets or provide the same per-axis decoration, increment-calculator, and semantic-exclusion configuration. |
| 1583 | Partial. The real layout publishes logical and physical offsets, visibility and vicinity. Native parent data exists only for laid-out cells, with no signed invalid sentinel or the detached Dart diagnostic string. |
| 2254 | Reference only. Native delegates use unsigned bounded indices and the retained layout owns the iteration. There is no public subclass method permitting the invalid-vicinity call in the fixture. |
| 2286 | Reference only. Native owns both metric publications; there is no custom layout subclass callback with discretion to omit them. |
| 2339 | Reference only. Native computes each layout offset internally; user code does not supply the per-child offset in a custom sequence callback. |
| 2363 | Reference only. The native layout drives its mounted children under measured constraints; there is no equivalent public hook that can return a child without giving it layout. |

Focused native evidence is in `flutter350_two_dimensional_delegate_rebuild`,
`flutter350_two_dimensional_delegate_bounds`,
`flutter350_two_dimensional_viewport_resize`,
`flutter350_two_dimensional_paint_clip`, and `scroll_scrollbar_2d`.
The scope, retained parent geometry and wheel tests support the partial
observations. Recorded does not mean matched: the separate partial and
reference-only cases remain open differences.
