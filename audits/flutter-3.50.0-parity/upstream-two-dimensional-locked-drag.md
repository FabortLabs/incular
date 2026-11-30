# Mounted two-dimensional default touch drag

The unchanged Flutter case `widgets/two_dimensional_viewport_test.dart:1185`
passed on all six platform variants. The native paired test dispatches the
same touch vectors through a mounted grid and its real gesture arena. It
moves to the same 20 px test slop-box edges before finishing each drag.

| Finger movement | Horizontal offset | Vertical offset |
| --- | ---: | ---: |
| (0, −100) | 0 | 80 |
| (−100, 0) | 80 | 80 |
| (−10, −50) | 80 | 110 |
| (−50, −10) | 110 | 110 |
| (−20, −50) | 110 | 140 |
| (−50, −20) | 140 | 140 |

Before the fix, a mounted grid did not participate in touch scrolling;
the first drag left both controllers at zero. Both axes now participate,
and the one whose recognizer first crosses slop takes the same activity
and fling path as a single-axis scrollable. Liveness checks accept either
current axis lease on the mounted grid, not a stale or changed owner.

Native controls passed in `flutter350_two_dimensional_locked_drag`,
`flutter350_two_dimensional_wheel_signals`,
`flutter350_scroll_notifications`, and `flutter350_scroll_activity_restore`.
Weighted and free pan modes are separate from this default axis-lock case.
