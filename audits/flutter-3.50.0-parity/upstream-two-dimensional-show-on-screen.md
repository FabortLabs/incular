# Implicit show-on-screen in mounted two-dimensional grids

The six unchanged originals in `widgets/two_dimensional_viewport_test.dart`
at 2499, 2555, 2607, 2659, 2721, and 2782 passed. The native tests mount
the same 200 px cells in an 800 × 600 viewport, verify the initially
visible target is unchanged, compare the cached target's rectangle
before and after disclosure, and ensure a second request is a no-op.

| Reveal | Final target origin | Horizontal, vertical offsets |
| --- | --- | --- |
| Vertical | (0,400) | (0,200) |
| Horizontal | (600,0) | (400,0) |
| Both | (600,200) | (400,600) |
| Vertical reversed | (0,0) | (0,200) |
| Horizontal reversed | (0,0) | (200,0) |
| Both reversed | (0,200) | (400,600) |

The prior native call returned zero moves for cached grid descendants.
The implicit reveal now respects which positions permit implicit scrolling.
When horizontal disclosure produces a projected rectangle, Flutter passes
it as the next vertical input; using two independent nearest-edge moves
would put the diagonal cases at different coordinates. This contract is
separate from explicit alignment through `Scrollable.ensure_visible`.

Three native show-on-screen tests, one grid query test, and the existing
Runtime viewport and wheel reveal geometry tests passed in targeted runs
with one offline Cargo job and single-threaded tests.
