# Retained two-dimensional viewport resize and cache reuse

Compared the original cases from `widgets/two_dimensional_viewport_test.dart`
on all six target-platform variants per registration.

| Line | Native result |
| --- | --- |
| 1987 | An 800 × 600 viewport over 200 × 200 cells with a 1.0 viewport-relative cache requests and mounts each of the 36 cells in the 6 × 6 grid exactly once. |
| 2086 | A mounted viewport resizes from 800 × 600 to 300 × 300, publishing the new dimension of each axis to its controller. A single 200 × 200 cell does not create phantom scroll extent. |
| 2110 | Changing the delegate and its sole cell's key removes the previous element and installs the new cell as the first viewport child. |
| 2307 | Paired mismatch in cache entry timing. Both start with 20 mounted children and reuse overlapping cells. Flutter's test-specific table uses an inclusive trailing ceiling and requests five more cells at 1 px. Incular requests none at 1 px and exactly five newly entering cells at its 200 px vertical boundary. |

Native verification uses `cargo test --locked --offline -j1 -p incular-widgets
--test flutter350_two_dimensional_viewport_resize -- --test-threads=1`.

The reuse fixture exposed stale mounted layout on either axis: programmatic
controller movement changed the controller, but cell positions and cache
membership stayed unchanged. The fix observes the physical offsets last
used for the mounted window, requests fresh layout for either changed
axis, and leaves stable windows alone. The regression checks a retained
cell physically moves at 1 px and only entering cells build at later
vertical and horizontal row/column boundaries. All 24 pinned variant
runs, four dedicated native tests, and the selected repaint, viewport,
advanced scrolling and scrollbar tests passed.

## Cache entry on either axis

The six exact platform variants of :2307 passed against the pinned
fixture. Its request timing comes from the sample table's
`layoutChildSequence`, not a framework requirement to eagerly rebuild
or materialize an overlapping child.

The native mounted trace exercises each axis independently through
0, 1, 199, 200, 201, 199, and 0 px. It checks every requested cell,
the other controller's unchanged offset, and the same keyed child's
identity and position at every frame. The built-in 20-cell window
requests no children until the boundary, exactly five vertically or
four horizontally when crossing it, and only the returning edge when
crossing back. All nine focused native resize and clip cases passed.
The tests preserve the current cache policy; there is no production
change.
