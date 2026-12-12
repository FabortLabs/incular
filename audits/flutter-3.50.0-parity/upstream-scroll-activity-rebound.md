# Rebound when the list's range grows

The two exact `widgets/scroll_activity_test.dart` originals (:21 and
:49) pass unchanged. Both start with 30 natural rows of height 100px
in an 800×600 viewport, jump out of range, then add one row while the
resting rebound is still live. Previously Incular continued moving
toward the old 2,400px limit even after layout reported 2,500px.

- **:21:** After jumping to 2,500px, the newly extended range already
  contains the offset. Both engines stop animation without moving from
  2,500px; the subsequent 100ms pump stays idle.
- **:49:** At 2,600px the position remains overscrolled. Both restart
  against 2,500px. The authored reference probe records each 100ms
  sample, and the native test checks all seven moving samples to within
  0.001px and that scrolling becomes idle on the seventh. Flutter
  requests one more frame at the same 2,500px while already idle;
  Incular requests no redundant frame and is unchanged when it is
  explicitly pumped. The original includes this scheduling assertion,
  so it is a paired mismatch despite matching the motion and endpoints.

Incular checks the final bounds after layout on the same frame as the
reference restart. Rebound retains the activity bracket and the last
velocity, but does not take over a position whose offset/revision has
changed independently. The two native comparisons, 46 nested scroll
controls, and 22 existing gesture, animation, and rebound checks pass.
