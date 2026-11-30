# Explicitly aligning a two-dimensional scroll view

All six unchanged `TwoDimensionalViewport ensureVisible` originals in
`widgets/ensure_visible_test.dart` passed. Their native mounted copies
initially returned zero moves once asked to align a cached cell.

The explicit operation now aligns horizontal and vertical against the
same target rectangle, not the rectangle returned by the preceding axis.
It counts one affected grid even when both positions move. A render-only
viewport remains available to the render-level reveal query and implicit
show-on-screen; explicit `Scrollable.ensure_visible` requires the
two-dimensional scroll view to be in the ancestor chain.

| Line | Native result |
| --- | --- |
| 1094 | Default vertical alignment puts row 3 at y=0; repeated requests are inert. |
| 1116 | First aligns column 1 at x=0; then keep-visible-at-end puts column 5 at x=600 without overshooting. |
| 1150 | Leading alignment places (1,1) at (0,0); alignment 1 puts (5,4) at (600,400), at positions (400,400). |
| 1187 | Reversed vertical leading alignment puts row 3 at y=400. |
| 1228 | Reversed horizontal leading alignment clamps column 4 to x=200. |
| 1268 | Reversed leading alignment puts (1,1) at (600,400); alignment 1 puts (5,4) at (0,0). |

Three dedicated native tests, the previous native implicit reveal and
query tests, and the Runtime ensure-visible and reveal geometry suites
passed with one offline Cargo job and single-threaded tests.
