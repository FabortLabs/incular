# DraggableScrollableSheet fling and disposal behavior

The pinned `widgets/draggable_scrollable_sheet_test.dart` originals
and the mounted native target
`incular-runtime --test flutter350_draggable_sheet_geometry` compare
the actual motion through the public input path. The test feeds the
same fifty-move touch trace and pumps at the same 16 ms cadence.
Rows use the pinned harness's 14 px text line geometry; motion uses
the view's real DPR of 3.

- :258: with an upward 200 px fling at 350 px/s the sheet stays below
  full height, row 36 becomes visible but row 70 does not, and the
  background receives both taps.
- :281: a 2,000 px/s fling covers the background, then moves the
  actual child scroll position. At rest row 70 is visible except
  on the macOS policy, where the pinned case observes row 40.
- :306: a downward fling reaches the minimum sheet extent and leaves
  only the expected leading rows visible.
- :319: after a strong fling expands the sheet and moves its child,
  the first reverse fling scrolls the child back without exposing
  the background. The second shrinks the sheet and restores the
  background button. The native fixture runs all six platform
  policies for each of the four registrations.
- :396: the 50 px, 10,000 px/s downward fling uses 100 px rows
  and bouncing physics; after twenty-two 10 ms frames, unmount
  detaches both controllers. Two follow-up frames leave no further
  frame demand, the native counterpart to the Flutter ticker leak check.
